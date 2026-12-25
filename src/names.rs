//! Which calls make an element: Rune's builders by name, and the tree's own functions by their return type.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};

use syn::visit::{self, Visit};

use crate::tree::Returns;
use crate::types::{Around, Types};

/// The names that say what an element is. The default is Rune's.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct Names {
    /// The crate the builders come from. A builder's name imported from another crate isn't one.
    pub library: String,
    /// The element's type.
    pub element: String,
    /// Functions of the library that return an element.
    pub builders: BTreeSet<String>,
    /// Methods of an element that little else has: a call to one shows a chain where its start can't be seen.
    pub methods: BTreeSet<String>,
    /// Methods of an element that other types have too, such as `label`. A call to one with an argument is listed
    /// where its start can't be seen, but what it is called on isn't taken for an element.
    pub shared: BTreeSet<String>,
    /// How the names of more such methods begin: `on_` lists `.on_drag(..)` and `.on_visibility(..)` as if each were in
    /// [`Names::shared`]. Empty by default.
    pub shared_prefixes: BTreeSet<String>,
    /// The app's own names for the library's methods, each with the one it stands for: `named` for `label`. A call to
    /// `.named(..)` is then read as `.label(..)`, also where the tree has a method `named` itself.
    pub renamed: BTreeMap<String, String>,
}

const BUILDERS: &[&str] = &[
    "auto_grow",
    "canvas",
    "canvas_live",
    "canvas_vector",
    "canvas_vector_fit",
    "canvas_with",
    "col",
    "col_reverse",
    "el",
    "grid",
    "hairline",
    "icon",
    "lottie",
    "lottie_fit",
    "lottie_static",
    "memo",
    "memo_unverified",
    "memo_with_hash",
    "positioned_text",
    "region",
    "region_with",
    "rich",
    "rich_shared",
    "row",
    "row_reverse",
    "rule",
    "secret_input",
    "spacer",
    "text",
    "text_fmt",
    "text_input",
    "text_static",
];

const METHODS: &[&str] = &[
    "a11y_hidden",
    "center_y",
    "child",
    "children",
    "flex_wrap",
    "focusable",
    "h_full",
    "items_start",
    "on_press",
    "test_id",
    "virtual_rows",
    "w_full",
];

const SHARED: &[&str] = &["description", "description_static", "help", "key", "label", "label_static", "placeholder", "role"];

impl Default for Names {
    fn default() -> Self {
        let set = |names: &[&str]| names.iter().map(|n| (*n).to_string()).collect();
        Names {
            library: "rune".into(),
            element: "El".into(),
            builders: set(BUILDERS),
            methods: set(METHODS),
            shared: set(SHARED),
            shared_prefixes: BTreeSet::new(),
            renamed: BTreeMap::new(),
        }
    }
}

impl Names {
    /// What `ty`, written `around` there, says about elements.
    pub(crate) fn returns(&self, around: Around<'_>, ty: &syn::ReturnType) -> Returns {
        if let syn::ReturnType::Type(_, ty) = ty { self.says(around, ty) } else { Returns::Other }
    }

    /// Whether `method` is one that other types have too.
    pub(crate) fn is_shared(&self, method: &str) -> bool {
        self.shared.contains(method) || self.shared_prefixes.iter().any(|p| method.starts_with(p.as_str()))
    }

    /// The library's name for the method written as `written`.
    pub(crate) fn method(&self, written: &syn::Ident) -> String {
        let written = written.to_string();
        self.renamed.get(&written).cloned().unwrap_or(written)
    }

    /// What `ty` says about elements.
    pub(crate) fn says(&self, around: Around<'_>, ty: &syn::Type) -> Returns {
        if self.is_element(around, ty) {
            return Returns::Element;
        }
        let mut holds = Holds { element: &self.element, around: Some(around), found: false };
        holds.visit_type(ty);
        if holds.found { Returns::Holds } else { Returns::Other }
    }

    /// Whether the method `sig` of `owner` may be called on an element, going by its types. `element` says that `owner` is
    /// the element's type, and `open` that it is in a trait, or in an `impl` for any type. There a method that takes
    /// `self` by value counts whatever it returns: that may be another name of the element's type, or a struct that holds
    /// the element.
    pub(crate) fn on_element(&self, around: Around<'_>, owner: Option<&str>, element: bool, open: bool, sig: &syn::Signature) -> bool {
        let Some(this) = sig.receiver() else { return false };
        let gives = |name: &str| {
            let mut holds = Holds { element: name, around: None, found: false };
            holds.visit_return_type(&sig.output);
            holds.found
        };
        let takes = matches!(this.kind, syn::ReceiverKind::Value);
        let changes = this.mutability.is_some();
        element
            || owner == Some(self.element.as_str())
            || self.returns(around, &sig.output) == Returns::Element
            || (open && (takes || changes || gives("Self") || owner.is_some_and(gives)))
    }

    /// Whether `ty` is the element's type, by its own name or another that the tree gives it, or a reference to it.
    pub(crate) fn is_element(&self, around: Around<'_>, ty: &syn::Type) -> bool {
        match ty {
            syn::Type::Path(p) => {
                p.path.segments.last().is_some_and(|s| s.ident == self.element.as_str())
                    || around.means(&written(&p.path)) == Returns::Element
            }
            syn::Type::Reference(r) => self.is_element(around, &r.elem),
            syn::Type::Paren(p) => self.is_element(around, &p.elem),
            _ => false,
        }
    }
}

/// The names of `path`, without what they are given: `Option` of `Option<El>`.
pub(crate) fn written(path: &syn::Path) -> Vec<String> {
    path.segments.iter().map(|s| s.ident.to_string()).collect()
}

struct Holds<'a> {
    element: &'a str,
    /// Where it is written, if other names of the element's type count too.
    around: Option<Around<'a>>,
    found: bool,
}

impl<'ast> Visit<'ast> for Holds<'_> {
    fn visit_ident(&mut self, i: &'ast proc_macro2::Ident) {
        self.found |= i == self.element;
    }

    fn visit_path(&mut self, p: &'ast syn::Path) {
        self.found |= self.around.is_some_and(|a| a.means(&written(p)) != Returns::Other);
        visit::visit_path(self, p);
    }
}

/// Where a file's code is: the directory of its crate's root, and its module path in it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) struct Module {
    pub(crate) root: PathBuf,
    pub(crate) path: Vec<String>,
}

impl Module {
    /// Of the file at `path`, by its name: `app/src/ui/list.rs` is `ui::list` in `app/src`.
    pub(crate) fn of(path: &Path) -> Module {
        let parts: Vec<String> = path.with_extension("").iter().map(|p| p.to_string_lossy().into_owned()).collect();
        let src = parts.iter().rposition(|p| p == "src").map_or(0, |i| i + 1);
        let (root, inside) = parts.split_at(src.min(parts.len()));
        let mut inside = inside.to_vec();
        if inside.last().is_some_and(|l| matches!(l.as_str(), "mod" | "lib" | "main")) {
            inside.pop();
        }
        Module { root: root.iter().collect(), path: inside }
    }

    /// The path in its crate of the module that `written` names here. None where `super` leads out of the crate.
    fn reach(&self, written: &[String]) -> Option<Vec<String>> {
        let mut path = self.path.clone();
        for (i, name) in written.iter().enumerate() {
            match name.as_str() {
                "crate" if i == 0 => path.clear(),
                "self" if i == 0 => {}
                "super" => {
                    path.pop()?;
                }
                _ => path.push(name.clone()),
            }
        }
        Some(path)
    }
}

/// Whether a path that begins with `name` is in this crate, whatever is imported.
fn from_here(name: &str) -> bool {
    matches!(name, "crate" | "self" | "super")
}

/// The names a file imports.
#[derive(Debug, Default)]
pub(crate) struct Imports {
    /// The name used here, and the path it stands for.
    pub(crate) names: HashMap<String, Vec<String>>,
    /// The modules it imports everything of.
    pub(crate) globs: Vec<Vec<String>>,
}

impl Imports {
    pub(crate) fn of(file: &syn::File) -> Imports {
        let mut imports = Imports::default();
        imports.visit_file(file);
        imports
    }

    pub(crate) fn add(&mut self, tree: &syn::UseTree, path: &mut Vec<String>) {
        match tree {
            syn::UseTree::Path(p) => {
                path.push(p.ident.to_string());
                self.add(&p.tree, path);
                path.pop();
            }
            syn::UseTree::Name(n) => self.name(&n.ident.to_string(), &n.ident.to_string(), path),
            syn::UseTree::Rename(r) => self.name(&r.ident.to_string(), &r.rename.to_string(), path),
            syn::UseTree::Glob(_) => self.globs.push(path.clone()),
            syn::UseTree::Group(g) => g.items.iter().for_each(|t| self.add(t, path)),
        }
    }

    fn name(&mut self, name: &str, here: &str, path: &[String]) {
        let mut full = path.to_vec();
        if name != "self" {
            full.push(name.to_string());
        }
        let here = if here == "self" { full.last().cloned().unwrap_or_default() } else { here.to_string() };
        self.names.insert(here, full);
    }
}

impl<'ast> Visit<'ast> for Imports {
    fn visit_item_use(&mut self, i: &'ast syn::ItemUse) {
        self.add(&i.tree, &mut Vec::new());
    }
}

/// One function or constant, as much as a use of its name needs to find it.
#[derive(Debug)]
pub(crate) struct Known {
    pub(crate) id: usize,
    pub(crate) file: usize,
    pub(crate) module: Module,
    pub(crate) owner: Option<String>,
    pub(crate) element: bool,
    pub(crate) on_element: bool,
}

/// What a constant is given.
#[derive(Debug)]
pub(crate) enum Given {
    /// A string literal, an index into the walk's texts.
    Text(usize),
    /// Another constant, by the path written there.
    Name(Vec<String>),
    Other,
}

/// What a call by some name is.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Called {
    Builder(String),
    /// A function of the tree that returns an element.
    Function(String, Option<usize>),
    Other,
}

/// Every function and constant of the tree by its name.
#[derive(Debug, Default)]
pub(crate) struct Table {
    pub(crate) free: HashMap<String, Vec<Known>>,
    pub(crate) methods: HashMap<String, Vec<Known>>,
    /// Each `const` and `static` outside a function's body.
    pub(crate) constants: HashMap<String, Vec<Known>>,
    /// What each is given, by its [`Known::id`].
    pub(crate) given: Vec<Given>,
    pub(crate) types: Types,
}

/// Constants that name one another are followed this far, so a circle ends.
pub(crate) const MOST_NAMES: usize = 8;

/// Where a call is written.
pub(crate) struct Here<'a> {
    pub(crate) file: usize,
    pub(crate) module: &'a Module,
    pub(crate) owner: Option<&'a str>,
    pub(crate) imports: &'a Imports,
}

/// What a call to one of `known`, the functions called `name`, is: a function only if each returns an element.
fn agreed(name: &str, known: &[&Known]) -> Called {
    if known.is_empty() || known.iter().any(|k| !k.element) {
        return Called::Other;
    }
    Called::Function(name.to_string(), if let [one] = known { Some(one.id) } else { None })
}

impl Table {
    /// What the path `written` calls.
    pub(crate) fn call(&self, names: &Names, here: &Here<'_>, written: &[String]) -> Called {
        let full = Self::full(here, written);
        let Some((last, before)) = full.split_last() else { return Called::Other };
        let of_type = written.split_last().map_or_default(|(_, before)| before);
        let around = Around { types: &self.types, file: here.file, module: here.module };
        if before.last() == Some(&names.element) || around.means(of_type) == Returns::Element {
            return Called::Builder(format!("{}::{last}", names.element));
        }
        let found = Self::free(&self.free, here, last, before, names.builders.contains(last));
        if !found.is_empty() {
            return agreed(last, &found);
        }
        let ours = before.first().is_none_or(|f| *f == names.library || from_here(f));
        if ours && names.builders.contains(last) { Called::Builder(last.clone()) } else { Called::Other }
    }

    /// `written` with what its first name was imported as.
    fn full(here: &Here<'_>, written: &[String]) -> Vec<String> {
        match written.split_first().and_then(|(first, rest)| Some((here.imports.names.get(first)?, rest))) {
            Some((path, rest)) => path.iter().chain(rest).cloned().collect(),
            None => written.to_vec(),
        }
    }

    /// The one function of the tree that the path `written` names, whatever it returns.
    pub(crate) fn function(&self, here: &Here<'_>, written: &[String]) -> Option<usize> {
        let full = Self::full(here, written);
        let (last, before) = full.split_last()?;
        if let [one] = Self::free(&self.free, here, last, before, false).as_slice() { Some(one.id) } else { None }
    }

    /// [`Table::function`], or the one method that `written` names by its type: `State::save`, which takes `self`.
    pub(crate) fn function_or_method(&self, here: &Here<'_>, written: &[String]) -> Option<usize> {
        let full = Self::full(here, written);
        let (last, before) = full.split_last()?;
        let Some(of) = before.last() else { return self.function(here, written) };
        let mut found = Self::free(&self.free, here, last, before, true);
        found.extend(Self::free(&self.methods, here, last, before, true));
        match found.as_slice() {
            [one] => Some(one.id),
            // A module may re-export a function of another one. A type doesn't.
            [] if !of.starts_with(char::is_uppercase) => self.function(here, written),
            _ => None,
        }
    }

    /// The string literal of the one constant that the path `written` names. `imports` are those of each file.
    pub(crate) fn text(&self, here: Here<'_>, written: &[String], imports: &[Imports]) -> Option<usize> {
        let (mut here, mut written) = (here, written);
        for _ in 0..MOST_NAMES {
            let one = self.constant(&here, written)?;
            match self.given.get(one.id)? {
                Given::Text(text) => return Some(*text),
                Given::Name(next) => written = next,
                Given::Other => return None,
            }
            here = Here { file: one.file, module: &one.module, owner: one.owner.as_deref(), imports: imports.get(one.file)? };
        }
        None
    }

    /// The one constant that the path `written` names. Only one where the whole path says: another of the same name says
    /// nothing about it, so one that is named by the path of its re-export, or is in another crate, isn't found.
    fn constant(&self, here: &Here<'_>, written: &[String]) -> Option<&Known> {
        // One of this module goes first: the imports are the file's, and may be those of another module in it.
        let mut found = self.at(here, written);
        if found.is_empty() {
            let full = Self::followed(here, written);
            if full != written {
                found = self.at(here, &full);
            } else if !written.first().is_some_and(|f| from_here(f)) {
                let globs = here.imports.globs.iter().map(|g| Self::followed(here, g));
                found = globs.flat_map(|g| self.at(here, &[g.as_slice(), written].concat())).collect();
                found.sort_by_key(|k| k.id);
                found.dedup_by_key(|k| k.id);
            }
        }
        if let [one] = found.as_slice() { Some(one) } else { None }
    }

    /// `written` with what its first name was imported as, and the first name of that: `use crate::ui; use ui::list;`.
    fn followed(here: &Here<'_>, written: &[String]) -> Vec<String> {
        let mut path = written.to_vec();
        for _ in 0..MOST_NAMES {
            let next = Self::full(here, &path);
            // `use list::{self, TITLE}` says no more of `list`.
            if next.first() == path.first() {
                return next;
            }
            path = next;
        }
        path
    }

    /// The constants at `path`, read from the module `here` and with no import.
    fn at(&self, here: &Here<'_>, path: &[String]) -> Vec<&Known> {
        let Some((name, before)) = path.split_last() else { return Vec::new() };
        let is = |k: &Known, owner: Option<&str>, module: Option<&[String]>| {
            // A module's own constants are in its file: `main.rs` and `lib.rs` are both the root of a crate.
            let near = k.file == here.file || k.module != *here.module;
            k.owner.as_deref() == owner && k.module.root == here.module.root && Some(k.module.path.as_slice()) == module && near
        };
        let all = self.constants.get(name).map_or_default(Vec::as_slice).iter();
        if before == ["Self"] {
            return all.filter(|k| here.owner.is_some() && is(k, here.owner, Some(&here.module.path))).collect();
        }
        let module = here.module.reach(before);
        // The last name may be a type's: `list::Row::NAME`.
        let of_type = before.split_last().map(|(owner, before)| (owner.as_str(), here.module.reach(before)));
        all.filter(|k| is(k, None, module.as_deref()) || of_type.as_ref().is_some_and(|(o, m)| is(k, Some(o), m.as_deref()))).collect()
    }

    /// Whether a method of the tree called `name` may be called on an element.
    pub(crate) fn on_element(&self, name: &str) -> bool {
        self.methods.get(name).is_some_and(|m| m.iter().any(|k| k.on_element))
    }

    /// What a call to the method `name` is, by every method of the tree with this name.
    pub(crate) fn method(&self, name: &str) -> Called {
        agreed(name, &self.methods.get(name).map_or_default(|m| m.iter().collect::<Vec<_>>()))
    }

    /// Those of `table` that `name` after the path `before` may be. With `strict`, only one where the path says: for
    /// a builder's name, another of the same name somewhere else says nothing about it.
    fn free<'t>(table: &'t HashMap<String, Vec<Known>>, here: &Here<'_>, name: &str, before: &[String], strict: bool) -> Vec<&'t Known> {
        let all = table.get(name).map_or_default(Vec::as_slice);
        let pick = |keep: &dyn Fn(&Known) -> bool| -> Vec<&'t Known> {
            let kept: Vec<&'t Known> = all.iter().filter(|k| keep(k)).collect();
            let near: Vec<&'t Known> = kept.iter().copied().filter(|k| k.module.root == here.module.root).collect();
            if near.is_empty() { kept } else { near }
        };
        let plain = |k: &Known| k.owner.is_none();
        let Some(last) = before.last() else {
            let same = pick(&|k| plain(k) && k.file == here.file && k.module == *here.module);
            let of_globs = || here.imports.globs.iter().map(|g| Self::free(table, here, name, g, strict)).find(|f| !f.is_empty());
            return if same.is_empty() { of_globs().unwrap_or_default() } else { same };
        };
        let exact = match last.as_str() {
            "Self" => return pick(&|k| k.owner.as_deref() == here.owner),
            "crate" => pick(&|k| plain(k) && k.module.path.is_empty()),
            "self" => pick(&|k| plain(k) && k.module == *here.module),
            "super" => {
                let parent = here.module.path.split_last().map_or_default(|(_, p)| p);
                pick(&|k| plain(k) && k.module.path == parent)
            }
            module => pick(&|k| k.owner.as_deref() == Some(module) || (plain(k) && k.module.path.last().is_some_and(|m| m == module))),
        };
        // A re-export: the name is the crate's own, but its function is in another module.
        let own = before.first().is_some_and(|f| from_here(f));
        if exact.is_empty() && own && !strict { pick(&plain) } else { exact }
    }
}

/// Whether `attrs` keep an item for tests only.
pub(crate) fn test_only(attrs: &[syn::Attribute]) -> bool {
    attrs.iter().any(|a| match &a.meta {
        syn::Meta::Path(p) => p.segments.last().is_some_and(|s| s.ident == "test"),
        syn::Meta::List(l) if l.path.is_ident("cfg") => {
            let text = l.tokens.to_string();
            let mut words = text.split(|c: char| !c.is_alphanumeric() && c != '_' && c != '"');
            !text.contains("not") && words.any(|w| w == "test")
        }
        _ => false,
    })
}

/// The files that `#[cfg(test)] mod name;` declares, as module paths.
pub(crate) struct TestModules {
    pub(crate) at: Vec<String>,
    pub(crate) found: Vec<Vec<String>>,
}

impl<'ast> Visit<'ast> for TestModules {
    fn visit_item_mod(&mut self, m: &'ast syn::ItemMod) {
        self.at.push(m.ident.to_string());
        if m.content.is_none() && test_only(&m.attrs) {
            self.found.push(self.at.clone());
        }
        visit::visit_item_mod(self, m);
        self.at.pop();
    }
}
