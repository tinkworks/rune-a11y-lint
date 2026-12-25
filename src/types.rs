//! Which names of a tree stand for the element's type, or for one with an element in it: `type Ui = El;`,
//! `use rune::El as Ui;`.
//!
//! A name is looked up where Rust would: in its module, through what that module imports, re-exports included, and in
//! modules of the same crate. One given inside a function's body, or by another crate of the tree, isn't known.

use std::collections::{HashMap, HashSet};

use crate::names::{Imports, MOST_NAMES, Module, Names};
use crate::tree::Returns;

/// A look-up follows this many imports, so that modules which import one another end.
const MOST_IMPORTS: usize = 64;

/// What each module calls its types.
#[derive(Debug, Default)]
pub(crate) struct Types {
    scopes: HashMap<Module, Scope>,
    /// Every name that says something about elements somewhere. No other one needs a look-up.
    said: HashSet<String>,
}

#[derive(Debug, Default)]
struct Scope {
    names: HashMap<String, Vec<Named>>,
    /// The modules it imports everything of, each with the file that does.
    globs: Vec<(usize, Vec<String>)>,
}

/// A type that a module declares, or anything it imports.
#[derive(Debug)]
struct Named {
    file: usize,
    /// The path it is imported by.
    path: Option<Vec<String>>,
    means: Returns,
}

/// A name whose meaning depends on others.
struct Open<'a> {
    file: usize,
    module: Module,
    name: String,
    /// Its place among those of its name in its module.
    index: usize,
    stands_for: StandsFor<'a>,
}

enum StandsFor<'a> {
    Type(&'a syn::Type),
    Path(Vec<String>),
}

/// What one look-up has done so far.
struct Looking {
    /// How many imports it may still follow.
    left: usize,
    /// The names whose globs it has followed, each with its module and the file it is seen from. Going there again finds
    /// nothing new, and would use up `left` in a circle.
    seen: HashSet<(Option<usize>, Module, String)>,
}

/// Where a type is written.
#[derive(Clone, Copy)]
pub(crate) struct Around<'a> {
    pub(crate) types: &'a Types,
    pub(crate) file: usize,
    pub(crate) module: &'a Module,
}

impl Around<'_> {
    /// What the type at the path `written` here says about elements, by the names the tree gives.
    pub(crate) fn means(&self, written: &[String]) -> Returns {
        if !written.last().is_some_and(|l| self.types.said.contains(l)) {
            return Returns::Other;
        }
        let mut looking = Looking { left: MOST_IMPORTS, seen: HashSet::new() };
        self.types.look(Some(self.file), self.module, written, &mut looking).unwrap_or(Returns::Other)
    }
}

impl Types {
    pub(crate) fn of(parsed: &[syn::File], modules: &[Module], names: &Names) -> Types {
        let mut types = Types::default();
        let mut open = Vec::new();
        for (file, (parsed, module)) in parsed.iter().zip(modules).enumerate() {
            types.add_all(&parsed.items, file, module, &mut open);
        }
        // One may stand for another that comes later. Each round knows more, and a circle never says anything.
        for _ in 0..MOST_NAMES {
            let mut changed = false;
            for o in &open {
                let around = Around { types: &types, file: o.file, module: &o.module };
                let means = match &o.stands_for {
                    StandsFor::Type(ty) => names.says(around, ty),
                    StandsFor::Path(p) if p.last() == Some(&names.element) => Returns::Element,
                    StandsFor::Path(p) => around.means(p),
                };
                let known = types.scopes.get_mut(&o.module).and_then(|s| s.names.get_mut(&o.name)?.get_mut(o.index));
                if let Some(known) = known.filter(|k| k.means != means) {
                    known.means = means;
                    types.said.insert(o.name.clone());
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
        types
    }

    fn add_all<'a>(&mut self, items: &'a [syn::Item], file: usize, module: &Module, open: &mut Vec<Open<'a>>) {
        for item in items {
            match item {
                syn::Item::Type(t) => self.add(&t.ident, file, module, Some(StandsFor::Type(&t.ty)), open),
                // These say nothing, but hide what a glob brings.
                syn::Item::Struct(syn::ItemStruct { ident, .. })
                | syn::Item::Enum(syn::ItemEnum { ident, .. })
                | syn::Item::Union(syn::ItemUnion { ident, .. })
                | syn::Item::Trait(syn::ItemTrait { ident, .. }) => self.add(ident, file, module, None, open),
                syn::Item::Use(u) => {
                    let mut imports = Imports::default();
                    imports.add(&u.tree, &mut Vec::new());
                    for (name, path) in imports.names {
                        self.add(&name, file, module, Some(StandsFor::Path(path)), open);
                    }
                    let globs = imports.globs.into_iter().map(|g| (file, g));
                    self.scopes.entry(module.clone()).or_default().globs.extend(globs);
                }
                syn::Item::Mod(syn::ItemMod { ident, content: Some((_, items)), .. }) => {
                    let mut inside = module.clone();
                    inside.path.push(ident.to_string());
                    self.add_all(items, file, &inside, open);
                }
                _ => {}
            }
        }
    }

    fn add<'a>(&mut self, name: &impl ToString, file: usize, module: &Module, stands_for: Option<StandsFor<'a>>, open: &mut Vec<Open<'a>>) {
        let name = name.to_string();
        let all = self.scopes.entry(module.clone()).or_default().names.entry(name.clone()).or_default();
        let path = if let Some(StandsFor::Path(p)) = &stands_for { Some(p.clone()) } else { None };
        let index = all.len();
        all.push(Named { file, path, means: Returns::Other });
        open.extend(stands_for.map(|stands_for| Open { file, module: module.clone(), name, index, stands_for }));
    }

    /// Those called `name` in `module`. Seen from a `file` of it, only that one's: `main.rs` and `lib.rs` are both the
    /// root of a crate.
    fn own<'t>(&'t self, file: Option<usize>, module: &Module, name: &str) -> impl Iterator<Item = &'t Named> + use<'t> {
        let all = self.scopes.get(module).and_then(|s| s.names.get(name)).map_or_default(Vec::as_slice);
        all.iter().filter(move |n| file.is_none_or(|f| f == n.file))
    }

    /// What the path `written` in `module` means, if it is found.
    fn look(&self, file: Option<usize>, module: &Module, written: &[String], looking: &mut Looking) -> Option<Returns> {
        let (name, before) = written.split_last()?;
        let to = self.reach(file, module, before, looking)?;
        let file = file.filter(|_| to == *module);
        let own: Vec<&Named> = self.own(file, &to, name).collect();
        // `use app::Ui;` in `main.rs` says nothing here, and doesn't hide what `lib.rs` says.
        let hidden =
            |n: &Named| n.path.is_some() && n.means == Returns::Other && own.iter().any(|o| o.file != n.file && o.means != Returns::Other);
        let mut means = own.iter().filter(|n| !hidden(n)).map(|n| n.means);
        if let Some(first) = means.next() {
            // Two of one name, each under its own `cfg`: known only if they agree.
            return Some(if means.all(|m| m == first) { first } else { Returns::Other });
        }
        let globs = &self.scopes.get(&to)?.globs;
        if !looking.seen.insert((file, to.clone(), name.clone())) {
            return None;
        }
        globs.iter().filter(|(f, _)| file.is_none_or(|file| file == *f)).find_map(|(_, glob)| {
            looking.left = looking.left.checked_sub(1)?;
            let path: Vec<String> = glob.iter().chain([name]).cloned().collect();
            self.look(file, &to, &path, looking)
        })
    }

    /// The module that the path `written` in `module` names, through what each module on the way imports.
    fn reach(&self, file: Option<usize>, module: &Module, written: &[String], looking: &mut Looking) -> Option<Module> {
        let mut at = module.clone();
        for (i, name) in written.iter().enumerate() {
            match name.as_str() {
                "crate" if i == 0 => {
                    at.path.clear();
                    continue;
                }
                "self" if i == 0 => continue,
                "super" => {
                    at.path.pop()?;
                    continue;
                }
                _ => {}
            }
            let file = file.filter(|_| at == *module);
            // `use list::{self, Row}` says no more of `list`.
            let import = self.own(file, &at, name).filter_map(|n| n.path.as_ref()).find(|p| p.first() != Some(name));
            if let Some(path) = import {
                looking.left = looking.left.checked_sub(1)?;
                at = self.reach(file, &at, path, looking)?;
            } else {
                at.path.push(name.clone());
            }
        }
        Some(at)
    }
}
