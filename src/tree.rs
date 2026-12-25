//! What a tree of Rust files holds, and the questions a rule asks of it.

use std::collections::HashSet;
use std::ops::Range;
use std::path::PathBuf;

/// Where something is: a file, the place it begins and its bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Place {
    /// An index into [`Tree::files`].
    pub file: usize,
    /// 1-based.
    pub line: usize,
    /// 1-based, in characters.
    pub column: usize,
    /// Its bytes in [`File::text`].
    pub bytes: Range<usize>,
}

/// One file that was read.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct File {
    /// As it was named: the root that was given, and the path under it.
    pub path: PathBuf,
    pub text: String,
}

/// A function, a method, or a closure held by a variable (`let line = |key| row().key(key);`), whether or not it
/// makes an element.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct Function {
    pub kind: Kind,
    pub name: String,
    /// The type of the `impl`, or the trait, that it is in.
    pub owner: Option<String>,
    /// From `fn` to the end of its body; the whole closure.
    pub place: Place,
    pub params: Vec<Param>,
    pub returns: Returns,
    /// Whether it is only compiled for tests.
    pub test: bool,
    /// The chains it returns, when it returns an element.
    pub origins: Origins,
    /// How many chains start with a call to it.
    pub callers: usize,
    /// Whether it is a method that may be called on an element: `El`'s own, one that returns an element, or a trait's
    /// that changes what it is called on or gives it back. `Tone::color(&self) -> Color` isn't.
    pub on_element: bool,
    /// Whether it is also given to something by name (`.map(line)`), so not every caller is known.
    pub passed: bool,
    /// The parameter that every way out gives back, with nothing done to it but calls: an index into
    /// [`Function::params`]. 0 for `fn ring(e: El) -> El { e.focus_ring(2.0) }`. A call to it goes on with the element
    /// that it is given: [`Chain::given`].
    pub gives_back: Option<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Kind {
    Function,
    /// It takes `self`.
    Method,
    /// A closure held by a variable. It returns what its body gives, and never [`Returns::Holds`].
    Closure,
}

#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Param {
    /// Its name; for a pattern, the pattern.
    pub name: String,
    /// As written: empty for a closure's parameter without one.
    pub ty: String,
}

/// What a function's return type says about elements. Another name that the tree gives a type counts as that type:
/// `type Ui = El;`, `use rune::El as Ui;`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Returns {
    /// An element.
    Element,
    /// A type with an element in it: `Option<El>`, `Vec<El>`, `impl Fn() -> El`.
    Holds,
    Other,
}

/// The chains an element may have come from: more than one after an `if` or a `match`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Origins {
    /// Indexes into [`Tree::chains`].
    pub chains: Vec<usize>,
    /// Whether these are all. A parameter, for one, comes from out of sight.
    pub complete: bool,
}

/// How a chain begins.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Start {
    /// One of Rune's builders: `row()`, `text("Save")`.
    Builder { name: String, args: Vec<Arg> },
    /// A function or method of this tree that returns an element: `button(id, p)`. `function` is its index in
    /// [`Tree::functions`], or `None` when several have the name and can't be told apart. A method is known by its
    /// name alone.
    Function { name: String, function: Option<usize>, args: Vec<Arg> },
    /// An element made before: a variable (`name`), or an `if`, `match` or block in parentheses.
    Element { name: Option<String>, from: Origins },
    /// Something whose type can't be seen, listed for a call from [`crate::Names::methods`] or
    /// [`crate::Names::shared`]: an element, a widget's own builder (`IconButton::new(..).label("Add")`), or
    /// something else that has a method of the same name. `name` and `args` are there when a function made it.
    Unknown { name: Option<String>, args: Vec<Arg> },
}

/// A builder and the calls on it.
#[expect(clippy::struct_excessive_bools, reason = "each is a fact of its own")]
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct Chain {
    pub place: Place,
    pub start: Start,
    /// In the order they run.
    pub calls: Vec<Call>,
    /// For a call to a function that gives back the element it is given ([`Function::gives_back`]), where that element
    /// comes from. The function's own calls on it run before [`Chain::calls`]: [`Tree::calls`] has both.
    pub given: Option<Origins>,
    /// The function around it, an index into [`Tree::functions`]. `None` in a constant, say.
    pub function: Option<usize>,
    /// What it stands in inside that function, the outermost first.
    pub within: Vec<Within>,
    /// The nearest chain it is written inside an argument of. For an element put into a list in a variable first, the
    /// chain that is given the list.
    pub parent: Option<Parent>,
    /// Whether this element goes into another one as it is: nothing is called on it any more. An element that is
    /// only the start of another chain, or only returned, doesn't.
    pub used: bool,
    /// Whether it is given to something that isn't followed, where more may be called on it: a function, a tuple,
    /// a struct, a list in a variable.
    pub handed_on: bool,
    /// Whether the function around it returns it.
    pub returned: bool,
    /// Whether it is only compiled for tests.
    pub test: bool,
}

/// An argument of another chain. `call` is `None` for an argument of its start.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Parent {
    pub chain: usize,
    pub call: Option<usize>,
    pub arg: usize,
}

/// One call of a chain: `.key("save")`.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Call {
    /// As written, or the library's name that it stands for: [`crate::Names::renamed`].
    pub name: String,
    /// From the method's name to the closing parenthesis.
    pub place: Place,
    pub args: Vec<Arg>,
}

/// An argument.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Arg {
    pub place: Place,
    pub kind: ArgKind,
    /// Every string literal in it that isn't in an argument of a nested chain: both of
    /// `if open { "Less" } else { "More" }`.
    pub strings: Vec<Text>,
    /// The string literals that the constant or variable it names may hold, by place: `"Save"` of `text(SAVE)`. They are
    /// written somewhere else, so none is in [`Arg::strings`]. Empty where the name can't be told (a parameter, two
    /// constants it may be) and where its value holds none in sight. Like `strings`, these needn't be all: after
    /// `let t = if open { "Less" } else { more() }` only `"Less"` is seen.
    pub named: Vec<Text>,
    /// The function that it names, when [`Arg::kind`] is [`ArgKind::Name`]: an index into [`Tree::functions`]. A function
    /// or method of the tree (`save`, `Self::save`, `State::save`), or a closure held by a variable. `None` where the name
    /// can't be told: several functions share it, or a parameter hides it.
    pub function: Option<usize>,
    /// The chains whose elements it gives: written in it, or held by a variable it names.
    pub elements: Vec<usize>,
}

/// What an argument is, when it is something simple.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ArgKind {
    /// A string literal.
    Text(String),
    Bool(bool),
    /// A number, as written.
    Number(String),
    /// A variable, constant or function, as written.
    Name(String),
    Closure,
    Other,
}

/// A string literal.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Text {
    pub value: String,
    pub place: Place,
    /// The macro it is an argument of: `format`, whose `{name}` isn't text.
    pub in_macro: Option<String>,
}

/// What decides whether, and how often, a chain runs.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Within {
    If {
        condition: String,
    },
    /// The `else` of the `if` with this condition.
    Else {
        condition: String,
    },
    Arm {
        value: String,
        pattern: String,
    },
    /// `for`, `while` or `loop`; `over` is what stands before its body.
    Loop {
        over: String,
    },
    /// The closure given to this function or method (`then`, `map`, `on_press`), if it is given to one.
    Closure {
        given_to: Option<String>,
    },
}

/// A macro whose arguments aren't Rust expressions, so nothing in it was read.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Unread {
    pub place: Place,
    /// The macro's name.
    pub name: String,
    /// Whether a builder's name is called in it, so that it probably holds chains.
    pub builds: bool,
}

/// A call that is no chain because the function it runs can't be seen, so it may give an element: `(s.make)()`, or
/// `make()` where `make` is a parameter, or a variable that holds no closure in sight. One that begins a chain is that
/// chain's [`Start::Unknown`] instead. A function or method that the tree doesn't have (`other_crate::make()`,
/// `s.make()`) isn't listed.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct UnseenCall {
    /// The whole call.
    pub place: Place,
    /// The variable that is called, if it is one.
    pub name: Option<String>,
    /// The function around it, an index into [`Tree::functions`].
    pub function: Option<usize>,
    /// The nearest chain it is written inside an argument of. `None` for one held by a variable first
    /// (`let a = make(); col().child(a)`).
    pub parent: Option<Parent>,
    /// Whether it is only compiled for tests.
    pub test: bool,
}

/// A struct literal that takes the rest of its fields from a base: `AppSpec { title: "x", ..AppSpec::default() }`. The
/// base may set any field that isn't in [`Based::fields`], and which ones it sets isn't followed.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Based {
    /// The struct's name.
    pub owner: Option<String>,
    /// The whole literal.
    pub place: Place,
    /// The base, without the `..`.
    pub base: Place,
    /// The fields that the literal sets itself, named as in [`Hook::field`]. Each is a [`Hook`] too.
    pub fields: Vec<String>,
    /// Whether it is only compiled for tests.
    pub test: bool,
}

/// What a struct's field is given, in a struct literal (`AppSpec { poll: Some(poll), .. }`) or by an assignment
/// (`spec.poll = Some(|s, _, _| ..)`): in [`Tree::hooks`] when it is a closure or a function of the tree, else in
/// [`Tree::other_hooks`]. [`Hook::given`] says which it is. Not in either are fields set by a
/// struct's base (`..base()`), whose literal is in [`Tree::based`], and those changed by a destructuring assignment
/// (`(s.a, s.b) = ..`), a compound one (`s.n += 1`) or a method (`s.set_poll(..)`), which leave no trace.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Hook {
    /// The struct's name. `None` for an assignment.
    pub owner: Option<String>,
    /// Its name; for a field of a tuple struct, its number.
    pub field: String,
    /// The value, without `Some(..)`, `Box::new(..)`, `&`, `as ..` or `.then_some(..)` around it.
    pub place: Place,
    /// An index into [`Tree::functions`] when [`Hook::given`] is [`Given::Function`], else `None`.
    pub function: Option<usize>,
    pub given: Given,
    /// Whether it is only compiled for tests.
    pub test: bool,
}

/// What a [`Hook`]'s field is given.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Given {
    /// A closure written there.
    Closure,
    /// A function of this tree, or a closure held by a variable, named there: [`Hook::function`] says which.
    Function,
    /// Something that isn't a function: a literal, `None`, or a struct, array, tuple or range written there. An array or
    /// tuple may hold functions; they aren't listed.
    NoFunction,
    /// Something whose value can't be seen: a function of another crate, a name that several functions of the tree
    /// share, a variable or parameter that holds no closure, a call, a macro, any other expression.
    OutOfSight,
}

/// Every file of a tree and what was found in them.
#[derive(Clone, Debug, Default)]
#[non_exhaustive]
pub struct Tree {
    /// Whether the app has more files than these: [`crate::read_some`].
    pub partial: bool,
    pub files: Vec<File>,
    pub functions: Vec<Function>,
    /// By file, then as they are written.
    pub chains: Vec<Chain>,
    pub unread: Vec<Unread>,
    /// The calls that may give an element and are no chain, by file.
    pub unseen_calls: Vec<UnseenCall>,
    /// The fields given a closure written there or a function of the tree: [`Given::Closure`] or [`Given::Function`].
    pub hooks: Vec<Hook>,
    /// The fields given anything else: [`Given::OutOfSight`] or [`Given::NoFunction`]. [`Hook`] says what is in neither.
    pub other_hooks: Vec<Hook>,
    /// The struct literals with a base, which may set more fields than the two lists have.
    pub based: Vec<Based>,
}

/// Whether an element had a call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Has {
    Always,
    /// On some of the ways it can be made.
    Sometimes,
    Never,
    /// Part of how it is made is out of sight.
    Unknown,
}

/// The calls [`Tree::find`] found.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct Found<'t> {
    pub has: Has,
    /// The last such call on each way the element can be made.
    pub calls: Vec<&'t Call>,
}

impl Tree {
    /// The source of `place`.
    pub fn text(&self, place: &Place) -> &str {
        self.files.get(place.file).and_then(|f| f.text.get(place.bytes.clone())).unwrap_or("")
    }

    /// `file:line:column` of `place`.
    pub fn show(&self, place: &Place) -> String {
        let path = self.files.get(place.file).map_or_default(|f| f.path.display().to_string());
        format!("{path}:{}:{}", place.line, place.column)
    }

    /// The chains that end a whole element: it goes into another one as it is. The others are a part of one that a
    /// later chain goes on with, or more may be called on them out of sight.
    pub fn elements(&self) -> impl Iterator<Item = usize> + '_ {
        self.chains.iter().enumerate().filter_map(|(i, c)| (c.used && !c.handed_on).then_some(i))
    }

    /// The chains that `chain` goes on with: through a variable, in the function it calls, or in the argument that this
    /// gives back.
    pub fn origins(&self, chain: usize) -> Origins {
        if let Some(given) = self.chains.get(chain).and_then(|c| c.given.as_ref()) {
            return given.clone();
        }
        match self.chains.get(chain).map(|c| &c.start) {
            Some(Start::Builder { .. }) => Origins { chains: Vec::new(), complete: true },
            Some(Start::Element { from, .. }) => from.clone(),
            Some(Start::Function { function: Some(f), .. }) => self.functions.get(*f).map_or_default(|f| f.origins.clone()),
            _ => Origins::default(),
        }
    }

    /// For a chain with [`Chain::given`], the chains of the function that gives the element back: its calls on it.
    pub(crate) fn added(&self, chain: usize) -> Vec<usize> {
        let mut out = match self.chains.get(chain) {
            Some(Chain { start: Start::Function { function: Some(f), .. }, given: Some(_), .. }) => {
                self.functions.get(*f).map_or_default(|f| f.origins.chains.clone())
            }
            _ => return Vec::new(),
        };
        let mut seen: HashSet<usize> = out.iter().copied().collect();
        let mut next = 0;
        while let Some(&at) = out.get(next) {
            next += 1;
            out.extend(self.origins(at).chains.into_iter().filter(|c| seen.insert(*c)));
        }
        out
    }

    /// Every call that `chain` makes on its element: its own, and before them those of a function that gives back what
    /// it is given, on any way through that.
    pub fn calls(&self, chain: usize) -> impl Iterator<Item = &Call> {
        self.added(chain).into_iter().chain([chain]).filter_map(|c| self.chains.get(c)).flat_map(|c| &c.calls)
    }

    /// `chain` and every chain it goes on with, and whether these are all: not if one was handed on. The chains of a
    /// function that gives back its argument are among them.
    pub fn history(&self, chain: usize) -> Origins {
        let mut out = Origins { chains: vec![chain], complete: true };
        let mut seen = HashSet::from([chain]);
        let mut added = Vec::new();
        let mut next = 0;
        while let Some(&at) = out.chains.get(next) {
            next += 1;
            added.extend(self.added(at));
            let from = self.origins(at);
            out.complete &= from.complete && self.chains.get(at).is_some_and(|c| !c.handed_on);
            out.chains.extend(from.chains.into_iter().filter(|c| seen.insert(*c)));
        }
        // These begin with a parameter, which is known here.
        out.chains.extend(added.into_iter().filter(|c| seen.insert(*c)));
        out
    }

    /// Whether the element of `chain` had the call `method`, there or in what it goes on with.
    pub fn find(&self, chain: usize, method: &str) -> Found<'_> {
        self.find_via(chain, method, None)
    }

    /// [`Tree::find`] with `via` as the only chain that `via.0` goes on with: one of the ways out of a function.
    pub(crate) fn find_via(&self, chain: usize, method: &str, via: Option<(usize, usize)>) -> Found<'_> {
        let mut found = Found { has: Has::Unknown, calls: Vec::new() };
        // Each chain is looked at once: a call and its lack are each noted, wherever they are.
        let (mut with, mut without, mut unknown) = (false, false, false);
        let mut seen = HashSet::from([chain]);
        let mut todo = vec![chain];
        while let Some(at) = todo.pop() {
            let Some(c) = self.chains.get(at) else { continue };
            if let Some(call) = c.calls.iter().rfind(|c| c.name == method) {
                with = true;
                found.calls.push(call);
                continue;
            }
            let (last, on) = self.last_added(at, method);
            with |= !last.is_empty();
            found.calls.extend(last);
            if !on {
                continue;
            }
            let from = match via {
                Some((from, way)) if from == at => Origins { chains: vec![way], complete: true },
                _ => self.origins(at),
            };
            without |= matches!(c.start, Start::Builder { .. });
            unknown |= !from.complete || c.handed_on;
            todo.extend(from.chains.into_iter().filter(|c| seen.insert(*c)));
        }
        found.has = match (with, without, unknown) {
            (true, false, false) => Has::Always,
            (true, _, _) => Has::Sometimes,
            (false, true, false) => Has::Never,
            _ => Has::Unknown,
        };
        found
    }

    /// The last calls of `method` on the ways through the function that gives back the element of `chain`, and whether
    /// one of the ways has none.
    fn last_added(&self, chain: usize, method: &str) -> (Vec<&Call>, bool) {
        let function = match self.chains.get(chain) {
            Some(Chain { start: Start::Function { function: Some(f), .. }, given: Some(_), .. }) => self.functions.get(*f),
            _ => None,
        };
        let Some(function) = function else { return (Vec::new(), true) };
        let (mut calls, mut on) = (Vec::new(), !function.origins.complete);
        let mut todo = function.origins.chains.clone();
        let mut seen: HashSet<usize> = todo.iter().copied().collect();
        while let Some(at) = todo.pop() {
            if let Some(call) = self.chains.get(at).and_then(|c| c.calls.iter().rfind(|c| c.name == method)) {
                calls.push(call);
                continue;
            }
            // Only the parameter is out of sight here: that is the element as it was given.
            let from = self.origins(at);
            on |= !from.complete;
            todo.extend(from.chains.into_iter().filter(|c| seen.insert(*c)));
        }
        (calls, on)
    }
}
