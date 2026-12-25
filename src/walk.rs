//! Walks the parsed files and writes down their chains.
//!
//! It follows an element through the variables of one function: each variable knows the chains it may hold. A
//! branch works on a copy, and after it a variable may hold what either way left in it.

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::Path;

use proc_macro2::{Span, TokenStream, TokenTree};
use syn::parse::{ParseStream, Parser};
use syn::punctuated::Punctuated;
use syn::spanned::Spanned;
use syn::visit::{self, Visit};
use syn::{Block, Expr, Lit, Member, Pat, Stmt, Token};

use crate::helper::gives_back;
use crate::names::{self, Called, Here, Imports, Known, Module, Names, Table, TestModules, test_only, written};
use crate::tree::{
    Arg, ArgKind, Based, Call, Chain, File, Function, Given, Hook, Kind, Origins, Param, Parent, Place, Returns, Start, Text, Tree, Unread,
    UnseenCall, Within,
};
use crate::types::{Around, Types};

fn module(root: &Path, file: &File) -> Module {
    Module::of(file.path.strip_prefix(root).unwrap_or(&file.path))
}

/// The modules in files of their own that `files` declare for tests only.
pub(crate) fn test_modules(root: &Path, files: &[File], parsed: &[syn::File]) -> HashSet<Module> {
    let mut tests = HashSet::new();
    for (file, parsed) in files.iter().zip(parsed) {
        let Module { root, path } = module(root, file);
        let mut found = TestModules { at: path, found: Vec::new() };
        found.visit_file(parsed);
        tests.extend(found.found.into_iter().map(|path| Module { root: root.clone(), path }));
    }
    tests
}

/// `tests` are the [`test_modules`] of these files, and of others that may declare them.
pub(crate) fn walk(root: &Path, files: Vec<File>, parsed: &[syn::File], tests: &HashSet<Module>, names: &Names) -> Tree {
    let modules: Vec<Module> = files.iter().map(|f| module(root, f)).collect();
    let mut collector = Collector {
        names,
        tree: Tree { files, ..Tree::default() },
        table: Table { types: Types::of(parsed, &modules, names), ..Table::default() },
        ids: HashMap::new(),
        texts: Vec::new(),
        at: At::default(),
        in_block: false,
    };
    let contexts = || {
        modules.iter().enumerate().map(|(file, module)| {
            let declared = (1..=module.path.len())
                .any(|n| tests.contains(&Module { root: module.root.clone(), path: module.path.get(..n).unwrap_or_default().to_vec() }));
            // `tests.rs`, or anything under a `tests` directory.
            let by_name = module.path.iter().any(|p| p == "tests");
            At { file, module: module.clone(), owner: None, open: false, element: false, test: declared || by_name }
        })
    };
    for (file, at) in parsed.iter().zip(contexts()) {
        collector.at = at;
        collector.visit_file(file);
    }
    let Collector { tree, mut table, ids, texts, .. } = collector;
    // What these do is known by the name they stand for, so their bodies say nothing more.
    table.methods.retain(|name, _| !names.renamed.contains_key(name));
    let mut walker = Walker {
        names,
        table,
        ids,
        tree,
        imports: parsed.iter().map(Imports::of).collect(),
        at: At::default(),
        function: None,
        returns: None,
        in_closure: false,
        variables: Vec::new(),
        within: Vec::new(),
        parent: None,
        given_to: None,
        in_macro: None,
        kept: false,
        lists: Vec::new(),
        exits: Vec::new(),
        strings: Vec::new(),
        texts,
    };
    for (file, at) in parsed.iter().zip(contexts()) {
        walker.at = at;
        walker.visit_file(file);
    }
    walker.tree
}

/// Where a walk is.
#[derive(Clone, Debug, Default)]
struct At {
    file: usize,
    module: Module,
    owner: Option<String>,
    /// Whether the owner is a trait, or any type: `impl<T: Into<El>> Named for T`.
    open: bool,
    /// Whether the owner is the element's type, by any of its names.
    element: bool,
    test: bool,
}

impl At {
    fn around<'a>(&'a self, table: &'a Table) -> Around<'a> {
        Around { types: &table.types, file: self.file, module: &self.module }
    }

    /// Enters `m`, and gives back where it was.
    fn enter_module(&mut self, m: &syn::ItemMod) -> At {
        let before = self.clone();
        self.module.path.push(m.ident.to_string());
        self.test |= test_only(&m.attrs);
        before
    }

    fn enter_owner(&mut self, owner: Option<String>, attrs: &[syn::Attribute]) -> At {
        let before = self.clone();
        self.owner = owner;
        self.open = false;
        self.element = false;
        self.test |= test_only(attrs);
        before
    }
}

fn type_name(ty: &syn::Type) -> Option<String> {
    match ty {
        syn::Type::Path(p) => p.path.segments.last().map(|s| s.ident.to_string()),
        syn::Type::Reference(r) => type_name(&r.elem),
        _ => None,
    }
}

fn place(file: usize, start: Span, end: Span) -> Place {
    let at = start.start();
    let bytes = start.byte_range().start..end.byte_range().end;
    Place { file, line: at.line, column: at.column + 1, bytes }
}

/// The first pass: every function, so that the second one knows what a call returns.
struct Collector<'a> {
    names: &'a Names,
    tree: Tree,
    table: Table,
    /// A function's index by its file and the place of its name.
    ids: HashMap<(usize, usize), usize>,
    /// The string literals that constants are given.
    texts: Vec<Text>,
    at: At,
    /// Whether this is in a function's body: a constant there is known only to the walk of that body.
    in_block: bool,
}

/// What a constant's value `e` is.
enum Held<'e> {
    Text(&'e syn::LitStr),
    Name(&'e syn::Path),
    Other,
}

fn held(e: &Expr) -> Held<'_> {
    match e {
        Expr::Paren(p) => held(&p.expr),
        Expr::Group(g) => held(&g.expr),
        Expr::Reference(r) => held(&r.expr),
        Expr::Lit(syn::ExprLit { lit: Lit::Str(s), .. }) => Held::Text(s),
        Expr::Path(p) if p.qself.is_none() => Held::Name(&p.path),
        _ => Held::Other,
    }
}

/// The name and the value of a `const`, or of a `static` that can't be given another.
fn constant(i: &syn::Item) -> Option<(&proc_macro2::Ident, &Expr)> {
    match i {
        syn::Item::Const(c) => Some((&c.ident, &c.expr)),
        syn::Item::Static(s) if matches!(s.mutability, syn::StaticMutability::None) => Some((&s.ident, &s.expr)),
        _ => None,
    }
}

impl Collector<'_> {
    fn add_constant(&mut self, name: &proc_macro2::Ident, value: &Expr) {
        if self.in_block {
            return;
        }
        let given = match held(value) {
            Held::Text(s) => {
                self.texts.push(Text { value: s.value(), place: place(self.at.file, s.span(), s.span()), in_macro: None });
                names::Given::Text(self.texts.len() - 1)
            }
            Held::Name(path) => names::Given::Name(written(path)),
            Held::Other => names::Given::Other,
        };
        let known = Known {
            id: self.table.given.len(),
            file: self.at.file,
            module: self.at.module.clone(),
            owner: self.at.owner.clone(),
            element: false,
            on_element: false,
        };
        self.table.given.push(given);
        self.table.constants.entry(name.to_string()).or_default().push(known);
    }

    /// `gives_back` is [`Function::gives_back`].
    fn add(&mut self, sig: &syn::Signature, attrs: &[syn::Attribute], end: Span, gives_back: Option<usize>) {
        let id = self.tree.functions.len();
        let around = self.at.around(&self.table);
        let returns = self.names.returns(around, &sig.output);
        let method = sig.receiver().is_some();
        let place = place(self.at.file, sig.fn_token.span, end);
        let written = |s: Span| self.tree.files.get(place.file).and_then(|f| f.text.get(s.byte_range())).unwrap_or("").to_string();
        let params = sig.inputs.iter().filter_map(|i| match i {
            syn::FnArg::Typed(t) => Some(Param { name: written(t.pat.span()), ty: written(t.ty.span()) }),
            syn::FnArg::Receiver(_) => None,
        });
        let function = Function {
            kind: if method { Kind::Method } else { Kind::Function },
            name: sig.ident.to_string(),
            owner: self.at.owner.clone(),
            params: params.collect(),
            place,
            returns,
            test: self.at.test || test_only(attrs),
            origins: Origins::default(),
            callers: 0,
            on_element: self.names.on_element(around, self.at.owner.as_deref(), self.at.element, self.at.open, sig),
            passed: false,
            gives_back,
        };
        let known = Known {
            id,
            file: self.at.file,
            module: self.at.module.clone(),
            owner: self.at.owner.clone(),
            element: returns == Returns::Element,
            on_element: function.on_element,
        };
        let table = if method { &mut self.table.methods } else { &mut self.table.free };
        table.entry(function.name.clone()).or_default().push(known);
        self.ids.insert((self.at.file, sig.ident.span().byte_range().start), id);
        self.tree.functions.push(function);
    }
}

impl<'ast> Visit<'ast> for Collector<'_> {
    fn visit_item(&mut self, i: &'ast syn::Item) {
        if let Some((name, value)) = constant(i) {
            self.add_constant(name, value);
        }
        visit::visit_item(self, i);
    }

    fn visit_impl_item_const(&mut self, c: &'ast syn::ImplItemConst) {
        self.add_constant(&c.ident, &c.expr);
        visit::visit_impl_item_const(self, c);
    }

    fn visit_block(&mut self, b: &'ast Block) {
        let before = std::mem::replace(&mut self.in_block, true);
        visit::visit_block(self, b);
        self.in_block = before;
    }

    fn visit_item_fn(&mut self, f: &'ast syn::ItemFn) {
        self.add(&f.sig, &f.attrs, f.block.brace_token.span.close(), gives_back(self.names, self.at.around(&self.table), &f.sig, &f.block));
        // A function inside a function has no owner.
        let owner = self.at.owner.take();
        visit::visit_item_fn(self, f);
        self.at.owner = owner;
    }

    fn visit_impl_item_fn(&mut self, f: &'ast syn::ImplItemFn) {
        self.add(&f.sig, &f.attrs, f.block.brace_token.span.close(), gives_back(self.names, self.at.around(&self.table), &f.sig, &f.block));
        visit::visit_impl_item_fn(self, f);
    }

    fn visit_trait_item_fn(&mut self, f: &'ast syn::TraitItemFn) {
        let end = f.default.as_ref().map(|b| b.brace_token.span.close()).or(f.semi_token.as_ref().map(|s| s.span));
        // An `impl` may do something else than the trait's own body.
        self.add(&f.sig, &f.attrs, end.unwrap_or_else(|| f.sig.ident.span()), None);
        visit::visit_trait_item_fn(self, f);
    }

    fn visit_item_mod(&mut self, m: &'ast syn::ItemMod) {
        let before = self.at.enter_module(m);
        visit::visit_item_mod(self, m);
        self.at = before;
    }

    fn visit_item_impl(&mut self, i: &'ast syn::ItemImpl) {
        let before = self.at.enter_owner(type_name(&i.self_ty), &i.attrs);
        self.at.open = i.generics.type_params().any(|p| Some(p.ident.to_string()) == self.at.owner);
        self.at.element = !self.at.open && self.names.is_element(self.at.around(&self.table), &i.self_ty);
        visit::visit_item_impl(self, i);
        self.at = before;
    }

    fn visit_item_trait(&mut self, t: &'ast syn::ItemTrait) {
        let before = self.at.enter_owner(Some(t.ident.to_string()), &t.attrs);
        self.at.open = true;
        visit::visit_item_trait(self, t);
        self.at = before;
    }
}

/// What an expression gives.
#[derive(Clone, Debug, Default)]
#[expect(clippy::struct_excessive_bools, reason = "each is a fact of its own")]
struct Value {
    /// Whether it is an element.
    element: bool,
    /// Whether it gives nothing, because it leaves: `return x`.
    leaves: bool,
    /// The function it is, when it is a closure held by a variable.
    closure: Option<usize>,
    /// The list it is, in [`Walker::lists`], when all its elements become children as they are: see [`Listed`].
    list: Option<usize>,
    /// The string literals it may be, in [`Walker::texts`], sorted.
    texts: Vec<usize>,
    /// Whether it is held by a variable that is changed in place (`s.push_str(..)`): then its text isn't known.
    in_place: bool,
    /// Whether it is held by a constant of a block, which a function in that block sees too.
    constant: bool,
    origins: Origins,
}

impl Value {
    fn chain(id: usize) -> Value {
        Value { element: true, origins: Origins { chains: vec![id], complete: true }, ..Value::default() }
    }

    fn unseen() -> Value {
        Value { element: true, ..Value::default() }
    }

    fn text(texts: Vec<usize>) -> Value {
        Value { texts, ..Value::default() }
    }

    fn left() -> Value {
        Value { leaves: true, ..Value::default() }
    }

    /// Either this or `other`.
    fn or(mut self, other: Value) -> Value {
        if self.leaves || other.leaves {
            return if self.leaves { other } else { self };
        }
        self.closure = self.closure.filter(|c| other.closure == Some(*c));
        self.origins = both(self.origins, other.origins);
        self.element |= other.element;
        self.texts = all_texts(self.texts, other.texts);
        self.in_place |= other.in_place;
        self.list = self.list.filter(|l| other.list == Some(*l));
        self
    }
}

/// No variable of a view has this many ways to be made. One that does is known in part.
const MOST_ORIGINS: usize = 256;

/// The chains of `a` and of `b`, each sorted.
fn both(a: Origins, b: Origins) -> Origins {
    let mut complete = a.complete && b.complete;
    let mut chains = merged(a.chains, b.chains);
    if chains.len() > MOST_ORIGINS {
        chains.truncate(MOST_ORIGINS);
        complete = false;
    }
    Origins { chains, complete }
}

/// The texts of `a` and of `b`, each sorted: as many as there may be origins.
fn all_texts(a: Vec<usize>, b: Vec<usize>) -> Vec<usize> {
    let mut texts = merged(a, b);
    texts.truncate(MOST_ORIGINS);
    texts
}

/// What is in `a` or in `b`, each sorted.
fn merged(a: Vec<usize>, b: Vec<usize>) -> Vec<usize> {
    if a == b || b.is_empty() {
        return a;
    }
    let mut all = Vec::with_capacity(a.len() + b.len());
    let (mut a, mut b) = (a.into_iter().peekable(), b.into_iter().peekable());
    while let Some(next) = [a.peek(), b.peek()].into_iter().flatten().min().copied() {
        a.next_if_eq(&next);
        b.next_if_eq(&next);
        all.push(next);
    }
    all
}

type Variables = Vec<(String, Value)>;

/// What the variables may hold after either `a` or `b`, which began as copies of one list.
fn either(a: Variables, b: Variables) -> Variables {
    a.into_iter().zip(b).map(|((name, a), (_, b))| (name, a.or(b))).collect()
}

/// A loop, or a block with a label: what `break` and `continue` in it take to the code after it.
struct Exit {
    label: Option<String>,
    is_loop: bool,
    /// How many variables were in sight before it.
    names: usize,
    /// What the variables may hold after it, by one of the ways that leave early.
    left: Option<Variables>,
    /// What `break` gives, if there is one.
    value: Option<Value>,
}

/// The variables that a loop's body changes.
struct Changed(HashSet<String>);

impl<'ast> Visit<'ast> for Changed {
    fn visit_expr_assign(&mut self, a: &'ast syn::ExprAssign) {
        self.0.extend(name_of(&a.left));
        visit::visit_expr_assign(self, a);
    }

    fn visit_expr_method_call(&mut self, m: &'ast syn::ExprMethodCall) {
        self.0.extend(name_of(&m.receiver).filter(|_| m.method.to_string().starts_with("set_")));
        visit::visit_expr_method_call(self, m);
    }
}

/// Whether `path` is a function that only wraps its argument: `Some`, `Box::new`.
fn wraps(path: &syn::Path) -> bool {
    let mut last = path.segments.iter().rev().map(|s| s.ident.to_string());
    match (last.next().as_deref(), last.next().as_deref()) {
        (Some("Some" | "Ok" | "once"), _) => true,
        (Some("new"), Some(of)) => matches!(of, "Arc" | "Box" | "Rc"),
        _ => false,
    }
}

/// Whether `path` is a function that gives its argument's text in another type: `String::from`.
fn converts(path: &syn::Path) -> bool {
    let mut last = path.segments.iter().rev().map(|s| s.ident.to_string());
    last.next().is_some_and(|n| n == "from") && last.next().is_some_and(|of| matches!(of.as_str(), "Arc" | "Box" | "Cow" | "Rc" | "String"))
}

/// The first token of `e`. Asking `e` for its span would read all of it, again at every level of a value nested in
/// fields; this follows only its left edge. What it doesn't know it asks `e`.
fn first(mut e: &Expr) -> Span {
    loop {
        e = match e {
            Expr::Call(c) if c.attrs.is_empty() => &c.func,
            Expr::MethodCall(m) if m.attrs.is_empty() => &m.receiver,
            Expr::Field(f) if f.attrs.is_empty() => &f.base,
            Expr::Index(i) if i.attrs.is_empty() => &i.expr,
            Expr::Binary(b) if b.attrs.is_empty() => &b.left,
            Expr::Cast(c) if c.attrs.is_empty() => &c.expr,
            Expr::Try(t) if t.attrs.is_empty() => &t.expr,
            Expr::Await(a) if a.attrs.is_empty() => &a.base,
            Expr::Assign(a) if a.attrs.is_empty() => &a.left,
            Expr::Range(syn::ExprRange { start: Some(s), attrs, .. }) if attrs.is_empty() => s,
            Expr::If(i) if i.attrs.is_empty() => return i.if_token.span,
            Expr::Match(m) if m.attrs.is_empty() => return m.match_token.span,
            Expr::Lit(l) if l.attrs.is_empty() => return l.lit.span(),
            Expr::Path(p) if p.attrs.is_empty() && p.qself.is_none() => return path_first(&p.path).unwrap_or_else(|| p.span()),
            Expr::Struct(s) if s.attrs.is_empty() && s.qself.is_none() => return path_first(&s.path).unwrap_or_else(|| s.span()),
            Expr::Array(a) if a.attrs.is_empty() => return a.bracket_token.span.open(),
            Expr::Repeat(r) if r.attrs.is_empty() => return r.bracket_token.span.open(),
            Expr::Tuple(t) if t.attrs.is_empty() => return t.paren_token.span.open(),
            Expr::Paren(p) if p.attrs.is_empty() => return p.paren_token.span.open(),
            Expr::Reference(r) if r.attrs.is_empty() => return r.and_token.span,
            Expr::Unary(u) if u.attrs.is_empty() => return u.op.span(),
            Expr::Block(b) if b.attrs.is_empty() && b.label.is_none() => return b.block.brace_token.span.open(),
            Expr::Unsafe(u) if u.attrs.is_empty() => return u.unsafe_token.span,
            Expr::Async(a) if a.attrs.is_empty() => return a.async_token.span,
            Expr::Const(c) if c.attrs.is_empty() => return c.const_token.span,
            Expr::ForLoop(f) if f.attrs.is_empty() && f.label.is_none() => return f.for_token.span,
            Expr::While(w) if w.attrs.is_empty() && w.label.is_none() => return w.while_token.span,
            Expr::Loop(l) if l.attrs.is_empty() && l.label.is_none() => return l.loop_token.span,
            Expr::Return(r) if r.attrs.is_empty() => return r.return_token.span,
            Expr::Break(b) if b.attrs.is_empty() => return b.break_token.span,
            Expr::Macro(m) if m.attrs.is_empty() => return path_first(&m.mac.path).unwrap_or_else(|| m.span()),
            Expr::Closure(c) if c.attrs.is_empty() && c.lifetimes.is_none() && c.constness.is_none() => {
                return c.asyncness.as_ref().map(|a| a.span).or(c.capture.as_ref().map(|c| c.span)).unwrap_or(c.inputs_begin.span);
            }
            _ => return e.span(),
        }
    }
}

fn path_first(path: &syn::Path) -> Option<Span> {
    path.leading_colon.as_ref().map(|c| c.spans[0]).or_else(|| path.segments.first().map(|s| s.ident.span()))
}

/// The last token of `e`, the way [`first`] finds the first.
fn last(mut e: &Expr) -> Span {
    loop {
        e = match e {
            Expr::Closure(c) => &c.body,
            Expr::Binary(b) => &b.right,
            Expr::Unary(u) => &u.expr,
            Expr::Reference(r) => &r.expr,
            Expr::Assign(a) => &a.right,
            Expr::Range(syn::ExprRange { end: Some(end), .. }) => end,
            Expr::Return(syn::ExprReturn { expr: Some(e), .. }) | Expr::Break(syn::ExprBreak { expr: Some(e), .. }) => e,
            Expr::If(i) => match &i.else_branch {
                Some((_, other)) => other,
                None => return i.then_branch.brace_token.span.close(),
            },
            Expr::ForLoop(f) => return f.body.brace_token.span.close(),
            Expr::While(w) => return w.body.brace_token.span.close(),
            Expr::Loop(l) => return l.body.brace_token.span.close(),
            Expr::Call(c) => return c.paren_token.span.close(),
            Expr::MethodCall(m) => return m.paren_token.span.close(),
            Expr::Index(i) => return i.bracket_token.span.close(),
            Expr::Array(a) => return a.bracket_token.span.close(),
            Expr::Repeat(r) => return r.bracket_token.span.close(),
            Expr::Tuple(t) => return t.paren_token.span.close(),
            Expr::Paren(p) => return p.paren_token.span.close(),
            Expr::Struct(s) => return s.brace_token.span.close(),
            Expr::Block(b) => return b.block.brace_token.span.close(),
            Expr::Unsafe(u) => return u.block.brace_token.span.close(),
            Expr::Async(a) => return a.block.brace_token.span.close(),
            Expr::Const(c) => return c.block.brace_token.span.close(),
            Expr::Match(m) => return m.brace_token.span.close(),
            Expr::Macro(m) => return m.mac.delimiter.span().close(),
            Expr::Try(t) => return t.question_token.span,
            Expr::Await(a) => return a.await_token.span,
            Expr::Lit(l) => return l.lit.span(),
            Expr::Field(f) => {
                return match &f.member {
                    Member::Named(i) => i.span(),
                    Member::Unnamed(i) => i.span,
                };
            }
            Expr::Path(p) if p.path.segments.last().is_some_and(|s| s.arguments.is_none()) => {
                return p.path.segments.last().map_or(p.span(), |s| s.ident.span());
            }
            _ => return e.span(),
        }
    }
}

/// A field's name; for one of a tuple struct, its number.
fn field_name(field: &Member) -> String {
    match field {
        Member::Named(name) => name.to_string(),
        Member::Unnamed(index) => index.index.to_string(),
    }
}

/// The one name that `let pat` brings into sight.
pub(crate) fn pat_name(pat: &Pat) -> Option<String> {
    match pat {
        Pat::Ident(i) if i.subpat.is_none() => Some(i.ident.to_string()),
        Pat::Type(t) => pat_name(&t.pat),
        _ => None,
    }
}

/// How the code after `let name = ..` uses `name`.
struct Listed<'a> {
    names: &'a Names,
    name: &'a str,
    /// It is given to `.children(name)`.
    children: bool,
    /// It is used some other way.
    other: bool,
}

/// Methods that put their argument into a list.
const FILL: &[&str] = &["extend", "push"];

impl Listed<'_> {
    /// Whether `all` only fill the list `name` and give it to `.children()`.
    fn only(names: &Names, name: &str, all: &[Stmt]) -> bool {
        let mut listed = Listed { names, name, children: false, other: false };
        for s in all {
            listed.visit_stmt(s);
        }
        listed.children && !listed.other
    }

    fn is(&self, e: &Expr) -> bool {
        name_of(e).is_some_and(|n| n == self.name)
    }
}

impl<'ast> Visit<'ast> for Listed<'_> {
    fn visit_expr_method_call(&mut self, m: &'ast syn::ExprMethodCall) {
        let name = m.method.to_string();
        self.visit_ident(&m.method);
        if !(self.is(&m.receiver) && (FILL.contains(&name.as_str()) || matches!(name.as_str(), "is_empty" | "len"))) {
            self.visit_expr(&m.receiver);
        }
        for a in &m.args {
            if self.names.method(&m.method) == "children" && self.is(a) {
                self.children = true;
            } else {
                self.visit_expr(a);
            }
        }
    }

    fn visit_ident(&mut self, i: &'ast proc_macro2::Ident) {
        self.other |= i == self.name;
    }

    fn visit_macro(&mut self, m: &'ast syn::Macro) {
        self.other |= idents(&m.tokens).iter().any(|i| i == self.name);
    }
}

/// Whether the code that sees `mut name` changes `name` in place, other than by `name = ..`.
struct InPlace<'a> {
    name: &'a str,
    /// Whether what is being read is changed.
    changing: bool,
    found: bool,
}

/// Methods that give the same text as what they are called on.
const SAME: &[&str] = &["as_ref", "as_str", "clone", "into", "to_owned", "to_string"];

impl InPlace<'_> {
    fn changes(name: &str, all: &[Stmt]) -> bool {
        let mut in_place = InPlace { name, changing: false, found: false };
        for s in all {
            in_place.visit_stmt(s);
        }
        in_place.found
    }

    fn changing(&mut self, e: &Expr) {
        let before = std::mem::replace(&mut self.changing, true);
        self.visit_expr(e);
        self.changing = before;
    }
}

impl<'ast> Visit<'ast> for InPlace<'_> {
    fn visit_expr_reference(&mut self, r: &'ast syn::ExprReference) {
        if r.mutability.is_some() { self.changing(&r.expr) } else { self.visit_expr(&r.expr) }
    }

    fn visit_expr_method_call(&mut self, m: &'ast syn::ExprMethodCall) {
        let reads = |n: &str| SAME.contains(&n) || matches!(n, "is_empty" | "len");
        if name_of(&m.receiver).is_some() && !reads(&m.method.to_string()) {
            self.changing(&m.receiver);
        } else {
            self.visit_expr(&m.receiver);
        }
        m.args.iter().for_each(|a| self.visit_expr(a));
    }

    fn visit_expr_binary(&mut self, b: &'ast syn::ExprBinary) {
        if matches!(b.op, syn::BinOp::AddAssign(_)) {
            self.changing(&b.left);
        } else {
            self.visit_expr(&b.left);
        }
        self.visit_expr(&b.right);
    }

    fn visit_expr_assign(&mut self, a: &'ast syn::ExprAssign) {
        // `name = ..` is followed, `(name, _) = ..` isn't.
        if name_of(&a.left).is_none() {
            self.changing(&a.left);
        }
        self.visit_expr(&a.right);
    }

    fn visit_ident(&mut self, i: &'ast proc_macro2::Ident) {
        self.found |= self.changing && i == self.name;
    }

    fn visit_macro(&mut self, m: &'ast syn::Macro) {
        // `write!(name, ..)` changes it. `format!` and `vec!` only read.
        let reads = m.path.is_ident("format") || m.path.is_ident("vec");
        self.found |= !reads && idents(&m.tokens).iter().any(|i| i == self.name);
    }
}

/// Every name in `tokens`, at any depth.
pub(crate) fn idents(tokens: &TokenStream) -> Vec<proc_macro2::Ident> {
    let mut found = Vec::new();
    let mut todo = vec![tokens.clone()];
    while let Some(tokens) = todo.pop() {
        for t in tokens {
            match t {
                TokenTree::Group(g) => todo.push(g.stream()),
                TokenTree::Ident(i) => found.push(i),
                _ => {}
            }
        }
    }
    found
}

/// The variable that `e` is.
pub(crate) fn name_of(e: &Expr) -> Option<String> {
    if let Expr::Path(p) = e { p.path.get_ident().map(ToString::to_string) } else { None }
}

/// Methods that give on what their argument, or the closure in it, gives: `open.then(|| row())`.
const GIVE: &[&str] = &[
    "and_then",
    "chain",
    "filter_map",
    "flat_map",
    "map",
    "map_or",
    "map_or_else",
    "or",
    "or_else",
    "then",
    "then_some",
    "unwrap_or",
    "unwrap_or_else",
];

/// Methods that give on what they are called on, as it is.
const PASS: &[&str] = &[
    "chain",
    "collect",
    "filter",
    "flatten",
    "into_iter",
    "or",
    "or_else",
    "rev",
    "skip",
    "skip_while",
    "step_by",
    "take",
    "take_while",
    "unwrap_or",
    "unwrap_or_default",
    "unwrap_or_else",
];

/// The arguments of a macro call, as far as they are expressions.
struct Inside(Vec<Stmt>);

impl Inside {
    fn parse(name: &str, tokens: &TokenStream) -> Option<Inside> {
        let list = |i: ParseStream<'_>| Ok(Punctuated::<Expr, Token![,]>::parse_terminated(i)?.into_iter().collect::<Vec<_>>());
        // `vec![x; n]`
        let repeat = |i: ParseStream<'_>| {
            let x = i.parse::<Expr>()?;
            i.parse::<Token![;]>()?;
            Ok(vec![x, i.parse::<Expr>()?])
        };
        // `matches!(x, pattern)`
        let first = |i: ParseStream<'_>| {
            let x = i.parse::<Expr>()?;
            i.parse::<TokenStream>()?;
            Ok(vec![x])
        };
        let all = |exprs: Vec<Expr>| Inside(exprs.into_iter().map(|e| Stmt::Expr(e, None)).collect());
        if matches!(name, "matches" | "assert_matches" | "debug_assert_matches") {
            return first.parse2(tokens.clone()).ok().map(all);
        }
        list.parse2(tokens.clone())
            .or_else(|_| repeat.parse2(tokens.clone()))
            .map(all)
            .or_else(|_| Block::parse_within.parse2(tokens.clone()).map(Inside))
            .ok()
    }
}

/// The second pass: the chains.
struct Walker<'a> {
    names: &'a Names,
    table: Table,
    ids: HashMap<(usize, usize), usize>,
    tree: Tree,
    /// What each file imports.
    imports: Vec<Imports>,
    at: At,
    function: Option<usize>,
    /// What the function gives back so far, when that is an element.
    returns: Option<Value>,
    /// Whether a `return` here leaves a closure, not the function.
    in_closure: bool,
    /// The variables in sight, the innermost last.
    variables: Variables,
    within: Vec<Within>,
    parent: Option<Parent>,
    /// The function or method whose argument is being read.
    given_to: Option<String>,
    in_macro: Option<String>,
    /// Whether what the next expression gives becomes a child of an element as it is, so that nothing is called on
    /// it any more. [`Walker::expr`] takes it.
    kept: bool,
    /// The chains in each list that a variable holds.
    lists: Vec<Vec<usize>>,
    /// The loops and labeled blocks around, the innermost last.
    exits: Vec<Exit>,
    /// The string literals of each argument being read, the innermost last.
    strings: Vec<Vec<Text>>,
    /// The string literals that a constant or a variable may hold.
    texts: Vec<Text>,
}

impl Walker<'_> {
    fn place(&self, start: Span, end: Span) -> Place {
        place(self.at.file, start, end)
    }

    /// The source between `start` and `end`, neither included.
    fn between(&self, start: Span, end: Span) -> String {
        let text = self.tree.files.get(self.at.file).map_or("", |f| f.text.as_str());
        text.get(start.byte_range().end..end.byte_range().start).unwrap_or("").trim().to_string()
    }

    fn written(&self, span: Span) -> String {
        self.tree.text(&self.place(span, span)).to_string()
    }

    /// `v` is put into an element, if it is `kept`, or else somewhere this walk doesn't follow.
    fn put(&mut self, v: &Value, kept: bool) {
        for &c in &v.origins.chains {
            if let Some(c) = self.tree.chains.get_mut(c) {
                if kept {
                    c.used = true;
                } else {
                    c.handed_on = true;
                }
            }
        }
    }

    fn hand_on(&mut self, v: &Value) {
        self.put(v, false);
    }

    fn keep(&mut self, e: &Expr, kept: bool) -> Value {
        self.kept = kept;
        self.expr(e)
    }

    /// Reads what only decides something: its strings are no one's text.
    fn decide(&mut self, e: &Expr) {
        self.strings.push(Vec::new());
        self.visit_expr(e);
        self.strings.pop();
    }

    /// `break` or `continue`: the code after the loop goes on with what the variables hold here.
    fn exit(&mut self, label: Option<&syn::Lifetime>, value: Option<Value>) {
        let label = label.map(|l| l.ident.to_string());
        let to = self.exits.iter_mut().rev().find(|e| if label.is_some() { e.label == label } else { e.is_loop });
        let Some(to) = to else { return };
        let mut these = self.variables.clone();
        these.truncate(to.names);
        to.left = Some(match to.left.take() {
            Some(others) => either(others, these),
            None => these,
        });
        if let Some(v) = value {
            to.value = Some(match to.value.take() {
                Some(others) => others.or(v),
                None => v,
            });
        }
    }

    /// Puts the elements from the chain `first` on into `list`, if they were kept.
    fn fill(&mut self, list: Option<usize>, first: usize) {
        let these = self.tree.chains.iter().enumerate().skip(first).filter(|(_, c)| c.used && c.parent == self.parent).map(|(i, _)| i);
        if let Some(list) = list.and_then(|l| self.lists.get_mut(l)) {
            list.extend(these);
        }
    }

    fn enter_exit(&mut self, label: Option<&syn::Label>, is_loop: bool) {
        let label = label.map(|l| l.name.ident.to_string());
        self.exits.push(Exit { label, is_loop, names: self.variables.len(), left: None, value: None });
    }

    fn give_back(&mut self, v: Value) {
        for &c in &v.origins.chains {
            if let Some(c) = self.tree.chains.get_mut(c) {
                c.returned = true;
            }
        }
        if self.returns.is_some() && !v.leaves {
            // The signature of a function promises an element. A closure's body is all there is to go by.
            let promised = self.function.and_then(|f| self.tree.functions.get(f)).is_some_and(|f| f.returns == Returns::Element);
            let v = if promised && !v.element { Value::unseen() } else { v };
            self.returns = self.returns.take().map(|others| others.or(v));
        } else {
            self.hand_on(&v);
        }
    }

    fn variable(&self, name: &str) -> Option<&Value> {
        self.variables.iter().rev().find(|(n, _)| n == name).map(|(_, v)| v)
    }

    /// Brings the names of `pat` into sight, holding `v` when it is only a name. `after` is the code that sees them;
    /// without it, one that is `mut` is taken to be changed in place.
    fn bind(&mut self, pat: &Pat, mut v: Value, after: Option<&[Stmt]>) {
        let in_place = |i: &syn::PatIdent| i.mutability.is_some() && after.is_none_or(|a| InPlace::changes(&i.ident.to_string(), a));
        match pat {
            Pat::Ident(i) if i.subpat.is_none() => {
                v.in_place = in_place(i);
                if v.in_place {
                    v.texts.clear();
                }
                self.variables.push((i.ident.to_string(), v));
            }
            Pat::Type(t) => {
                let v = if !v.element && self.names.is_element(self.at.around(&self.table), &t.ty) { Value::unseen() } else { v };
                self.bind(&t.pat, v, after);
            }
            _ => {
                self.hand_on(&v);
                let mut names = Bound(Vec::new());
                names.visit_pat(pat);
                self.variables
                    .extend(names.0.into_iter().map(|i| (i.ident.to_string(), Value { in_place: in_place(i), ..Value::default() })));
            }
        }
    }

    /// Runs `body` inside `within`. What it brings into sight goes out of sight again.
    fn inside<T>(&mut self, within: Within, body: impl FnOnce(&mut Self) -> T) -> T {
        let given_to = self.given_to.take();
        let names = self.variables.len();
        self.within.push(within);
        let out = body(self);
        self.within.pop();
        self.variables.truncate(names);
        self.given_to = given_to;
        out
    }

    fn block(&mut self, b: &Block) -> Value {
        let names = self.variables.len();
        let v = self.statements(&b.stmts);
        self.variables.truncate(names);
        v
    }

    /// Brings the constants of a block into sight. Each is so in the whole block, for one written before it too.
    fn block_constants(&mut self, all: &[Stmt]) {
        let mut named = Vec::new();
        for (name, value) in all.iter().filter_map(|s| if let Stmt::Item(i) = s { constant(i) } else { None }) {
            let texts = match held(value) {
                Held::Text(s) => vec![self.keep_text(s)],
                Held::Name(path) => {
                    named.push((self.variables.len(), path));
                    Vec::new()
                }
                Held::Other => Vec::new(),
            };
            self.variables.push((name.to_string(), Value { constant: true, ..Value::text(texts) }));
        }
        // One may name another that names a third. A circle never gets a text.
        for _ in 0..names::MOST_NAMES {
            let before = named.len();
            named.retain(|&(at, path)| {
                let texts = self.texts_named(path);
                let found = !texts.is_empty();
                if let Some((_, v)) = self.variables.get_mut(at) {
                    v.texts = texts;
                }
                !found
            });
            if named.len() == before {
                break;
            }
        }
    }

    fn statements(&mut self, all: &[Stmt]) -> Value {
        let kept = std::mem::take(&mut self.kept);
        let mut last = Value::default();
        self.block_constants(all);
        for (i, s) in all.iter().enumerate() {
            self.kept = kept && i + 1 == all.len() && !matches!(s, Stmt::Item(_) | Stmt::Local(_));
            last = match s {
                Stmt::Expr(e, semi) => {
                    let v = self.expr(e);
                    if semi.is_some() && !v.leaves { Value::default() } else { v }
                }
                Stmt::Macro(m) => {
                    let kept = std::mem::take(&mut self.kept);
                    self.mac(&m.mac, kept)
                }
                Stmt::Local(l) => {
                    let mut v = Value::default();
                    let after = all.get(i + 1..).unwrap_or_default();
                    let listed = pat_name(&l.pat).is_some_and(|n| Listed::only(self.names, &n, after));
                    if let Some(init) = &l.init {
                        self.kept = listed;
                        let first = self.tree.chains.len();
                        v = match (&*init.expr, &l.pat) {
                            (Expr::Closure(c), Pat::Ident(name)) => self.named_closure(name.ident.to_string(), c),
                            (e, _) => self.expr(e),
                        };
                        if listed && !v.element {
                            v.list = Some(self.lists.len());
                            self.lists.push(Vec::new());
                            self.fill(v.list, first);
                        }
                        if let Some((_, other)) = &init.diverge {
                            let before = self.variables.clone();
                            self.inside(Within::Else { condition: "let".into() }, |w| w.expr(other));
                            self.variables = before;
                        }
                    }
                    self.bind(&l.pat, v, Some(after));
                    Value::default()
                }
                Stmt::Item(i) => {
                    self.visit_item(i);
                    Value::default()
                }
            };
        }
        last
    }

    fn expr(&mut self, e: &Expr) -> Value {
        let kept = std::mem::take(&mut self.kept);
        match e {
            Expr::MethodCall(_) => self.methods(e, kept),
            Expr::Call(c) => self.call(c, kept),
            Expr::Path(p) => {
                let v = self.path(&p.path);
                // `<Save as Named>::NAME` says more than its path.
                if p.qself.is_some() { Value { texts: Vec::new(), ..v } } else { v }
            }
            Expr::Lit(syn::ExprLit { lit: Lit::Str(s), .. }) => {
                self.visit_lit_str(s);
                Value::text(vec![self.keep_text(s)])
            }
            Expr::Paren(p) => self.keep(&p.expr, kept),
            Expr::Group(g) => self.keep(&g.expr, kept),
            Expr::Reference(r) => self.keep(&r.expr, kept),
            Expr::Block(b) if b.label.is_some() => self.labeled(b),
            Expr::Block(syn::ExprBlock { block, .. }) | Expr::Unsafe(syn::ExprUnsafe { block, .. }) => {
                self.kept = kept;
                self.block(block)
            }
            Expr::If(i) => self.if_else(i, kept),
            Expr::Match(m) => self.arms(m, kept),
            Expr::Array(a) => {
                for e in &a.elems {
                    let v = self.keep(e, kept);
                    self.put(&v, kept);
                }
                Value::default()
            }
            Expr::Binary(b) if matches!(b.op, syn::BinOp::Eq(_) | syn::BinOp::Ne(_)) => {
                self.decide(&b.left);
                self.decide(&b.right);
                Value::default()
            }
            Expr::Struct(s) => {
                let owner = s.path.segments.last().map(|s| s.ident.to_string());
                for f in &s.fields {
                    self.hook(owner.clone(), &f.member, &f.expr);
                }
                if let Some(base) = &s.rest {
                    self.tree.based.push(Based {
                        owner,
                        place: self.place(first(e), last(e)),
                        base: self.place(first(base), last(base)),
                        fields: s.fields.iter().map(|f| field_name(&f.member)).collect(),
                        test: self.in_test(),
                    });
                }
                visit::visit_expr(self, e);
                Value::default()
            }
            Expr::ForLoop(f) => {
                self.visit_expr(&f.expr);
                let over = self.between(f.for_token.span, f.body.brace_token.span.open());
                self.repeat(f.label.as_ref(), over, Some(&f.pat), &f.body)
            }
            Expr::While(w) => {
                let names = self.variables.len();
                self.decide(&w.cond);
                let over = self.between(w.while_token.span, w.body.brace_token.span.open());
                let v = self.repeat(w.label.as_ref(), over, None, &w.body);
                self.variables.truncate(names);
                v
            }
            Expr::Loop(l) => self.repeat(l.label.as_ref(), String::new(), None, &l.body),
            Expr::Closure(c) => self.closure(c, kept),
            Expr::Let(l) => {
                let v = self.expr(&l.expr);
                self.bind(&l.pat, v, None);
                Value::default()
            }
            Expr::Return(r) => {
                let v = r.expr.as_ref().map_or_default(|e| self.expr(e));
                if self.in_closure {
                    self.hand_on(&v);
                } else {
                    self.give_back(v);
                }
                Value::left()
            }
            Expr::Break(b) => {
                let v = b.expr.as_ref().map_or_default(|e| self.expr(e));
                self.exit(b.label.as_ref(), Some(v));
                Value::left()
            }
            Expr::Continue(c) => {
                self.exit(c.label.as_ref(), None);
                Value::left()
            }
            Expr::Assign(a) => self.assign(a),
            Expr::Macro(m) => self.mac(&m.mac, kept),
            _ => {
                // Each part comes back through `visit_expr`.
                visit::visit_expr(self, e);
                Value::default()
            }
        }
    }

    fn assign(&mut self, a: &syn::ExprAssign) -> Value {
        let v = self.expr(&a.right);
        if let Expr::Field(f) = &*a.left {
            self.hook(None, &f.member, &a.right);
        }
        let held = name_of(&a.left).and_then(|n| self.variables.iter_mut().rev().find(|(m, _)| *m == n));
        if let Some((_, held)) = held {
            let in_place = held.in_place;
            *held = v;
            held.in_place = in_place;
            if in_place {
                held.texts.clear();
            }
        } else {
            self.hand_on(&v);
            self.visit_expr(&a.left);
        }
        Value::default()
    }

    fn labeled(&mut self, b: &syn::ExprBlock) -> Value {
        self.enter_exit(b.label.as_ref(), false);
        let v = self.block(&b.block);
        let Some(exit) = self.exits.pop() else { return v };
        if let Some(left) = exit.left {
            let after = std::mem::take(&mut self.variables);
            self.variables = if v.leaves { left } else { either(after, left) };
        }
        exit.value.unwrap_or_else(Value::left).or(v)
    }

    fn path(&mut self, path: &syn::Path) -> Value {
        if let Some(v) = path.get_ident().and_then(|i| self.variable(&i.to_string())).cloned() {
            if let Some(f) = v.closure.and_then(|f| self.tree.functions.get_mut(f)) {
                f.passed = true;
            }
            return Value { constant: false, ..v };
        }
        if let Called::Function(_, Some(f)) = self.called(path)
            && let Some(f) = self.tree.functions.get_mut(f)
        {
            f.passed = true;
        }
        Value::text(self.texts_named(path))
    }

    /// The string literals that the variable or constant `path` may hold.
    fn texts_named(&self, path: &syn::Path) -> Vec<usize> {
        if let Some(v) = path.get_ident().and_then(|i| self.variable(&i.to_string())) {
            return v.texts.clone();
        }
        let here = self.here();
        here.and_then(|h| self.table.text(h, &written(path), &self.imports)).into_iter().collect()
    }

    fn string(&self, s: &syn::LitStr) -> Text {
        Text { value: s.value(), place: self.place(s.span(), s.span()), in_macro: self.in_macro.clone() }
    }

    /// Notes `s` as what a constant or a variable may hold.
    fn keep_text(&mut self, s: &syn::LitStr) -> usize {
        self.texts.push(self.string(s));
        self.texts.len() - 1
    }

    fn if_else(&mut self, i: &syn::ExprIf, kept: bool) -> Value {
        let names = self.variables.len();
        self.decide(&i.cond);
        let condition = self.between(i.if_token.span, i.then_branch.brace_token.span.open());
        let mut before = self.variables.clone();
        before.truncate(names);
        self.kept = kept;
        let then = self.inside(Within::If { condition: condition.clone() }, |w| w.block(&i.then_branch));
        self.variables.truncate(names);
        let after = std::mem::replace(&mut self.variables, before);
        let other = match &i.else_branch {
            Some((_, e)) => self.inside(Within::Else { condition }, |w| w.keep(e, kept)),
            None => Value::default(),
        };
        if other.leaves {
            self.variables = after;
        } else if !then.leaves {
            let others = std::mem::take(&mut self.variables);
            self.variables = either(after, others);
        }
        then.or(other)
    }

    fn arms(&mut self, m: &syn::ExprMatch, kept: bool) -> Value {
        self.decide(&m.expr);
        let value = self.between(m.match_token.span, m.brace_token.span.open());
        let before = self.variables.clone();
        let mut after: Option<Variables> = None;
        let mut out = Value::left();
        for arm in &m.arms {
            self.variables.clone_from(&before);
            let pattern = self.written(arm.pat.span());
            let v = self.inside(Within::Arm { value: value.clone(), pattern }, |w| {
                w.bind(&arm.pat, Value::default(), None);
                if let Pat::Guard(g) = &arm.pat {
                    w.decide(&g.guard);
                }
                w.keep(&arm.body, kept)
            });
            if !v.leaves {
                let these = std::mem::take(&mut self.variables);
                after = Some(match after {
                    Some(others) => either(others, these),
                    None => these,
                });
            }
            out = out.or(v);
        }
        self.variables = after.unwrap_or(before);
        out
    }

    fn repeat(&mut self, label: Option<&syn::Label>, over: String, pat: Option<&Pat>, body: &Block) -> Value {
        let before = self.variables.clone();
        let mut changed = Changed(HashSet::new());
        changed.visit_block(body);
        for (name, v) in &mut self.variables {
            // The time before may have left something else in it.
            if changed.0.contains(name) {
                v.origins.complete = false;
                v.texts.clear();
            }
        }
        self.enter_exit(label, true);
        let v = self.inside(Within::Loop { over }, |w| {
            if let Some(pat) = pat {
                w.bind(pat, Value::default(), Some(&body.stmts));
            }
            w.block(body)
        });
        let after = std::mem::replace(&mut self.variables, before);
        let exit = self.exits.pop();
        let left = exit.as_ref().and_then(|e| e.left.clone());
        for these in (!v.leaves).then_some(after).into_iter().chain(left) {
            let others = std::mem::take(&mut self.variables);
            self.variables = either(others, these);
        }
        exit.and_then(|e| e.value).unwrap_or_default()
    }

    fn closure(&mut self, c: &syn::ExprClosure, kept: bool) -> Value {
        let exits = std::mem::take(&mut self.exits);
        let before = self.variables.clone();
        let in_closure = std::mem::replace(&mut self.in_closure, true);
        let given_to = self.given_to.clone();
        self.inside(Within::Closure { given_to }, |w| {
            for pat in &c.inputs {
                w.bind(pat, Value::default(), None);
            }
            let v = w.keep(&c.body, kept);
            w.put(&v, kept);
        });
        self.exits = exits;
        self.in_closure = in_closure;
        // It may run or not.
        let after = std::mem::take(&mut self.variables);
        self.variables = either(before, after);
        Value::default()
    }

    /// `let line = |key| row().key(key);`: a function of its own, which only this one can call.
    fn named_closure(&mut self, name: String, c: &syn::ExprClosure) -> Value {
        let id = self.tree.functions.len();
        let param = |p: &Pat| match p {
            Pat::Type(t) => Param { name: self.written(t.pat.span()), ty: self.written(t.ty.span()) },
            _ => Param { name: self.written(p.span()), ty: String::new() },
        };
        self.tree.functions.push(Function {
            kind: Kind::Closure,
            name,
            owner: None,
            place: self.place(c.span(), c.span()),
            params: c.inputs.iter().map(param).collect(),
            returns: Returns::Other,
            test: self.in_test(),
            origins: Origins::default(),
            callers: 0,
            on_element: false,
            passed: false,
            gives_back: None,
        });
        let before = self.variables.clone();
        let names = before.len();
        let outer = self.enter(Some(id), true);
        for pat in &c.inputs {
            self.bind(pat, Value::default(), None);
        }
        let v = self.expr(&c.body);
        self.give_back(v);
        let given = self.returns.take().unwrap_or_default();
        self.leave(outer);
        self.variables.truncate(names);
        let after = std::mem::take(&mut self.variables);
        self.variables = either(before, after);
        if !given.element {
            self.hand_on(&given);
        } else if let Some(f) = self.tree.functions.get_mut(id) {
            f.returns = Returns::Element;
            f.origins = given.origins;
        }
        Value { closure: Some(id), ..Value::default() }
    }

    fn in_test(&self) -> bool {
        self.at.test || self.function.and_then(|f| self.tree.functions.get(f)).is_some_and(|f| f.test)
    }

    /// A field of a struct that is given a value: `poll: Some(poll)`.
    fn hook(&mut self, owner: Option<String>, field: &Member, value: &Expr) {
        let mut e = value;
        loop {
            e = match e {
                Expr::Paren(p) => &p.expr,
                Expr::Group(g) => &g.expr,
                Expr::Reference(r) => &r.expr,
                Expr::Cast(c) => &c.expr,
                Expr::MethodCall(m) if m.method == "then_some" && m.args.len() == 1 => &m.args[0],
                Expr::Call(c) if c.args.len() == 1 && matches!(&*c.func, Expr::Path(p) if wraps(&p.path)) => &c.args[0],
                _ => break,
            }
        }
        let (given, function) = match e {
            Expr::Closure(_) => (Given::Closure, None),
            Expr::Path(p) if p.path.is_ident("None") => (Given::NoFunction, None),
            Expr::Path(p) => {
                let written: Vec<String> = p.path.segments.iter().map(|s| s.ident.to_string()).collect();
                let held = p.path.get_ident().and_then(|i| self.variable(&i.to_string()));
                let known = held.map_or_else(|| self.table.function(&self.here()?, &written), |v| v.closure);
                (if known.is_some() { Given::Function } else { Given::OutOfSight }, known)
            }
            Expr::Lit(_) | Expr::Struct(_) | Expr::Array(_) | Expr::Repeat(_) | Expr::Tuple(_) | Expr::Range(_) => {
                (Given::NoFunction, None)
            }
            _ => (Given::OutOfSight, None),
        };
        let field = field_name(field);
        let place = self.place(first(e), last(e));
        let hook = Hook { owner, field, place, function, given, test: self.in_test() };
        if matches!(given, Given::Closure | Given::Function) {
            self.tree.hooks.push(hook);
        } else {
            self.tree.other_hooks.push(hook);
        }
    }

    fn mac(&mut self, m: &syn::Macro, kept: bool) -> Value {
        let name = m.path.segments.last().map_or_default(|s| s.ident.to_string());
        if matches!(name.as_str(), "panic" | "unreachable" | "todo" | "unimplemented") {
            return Value::left();
        }
        let Some(Inside(statements)) = Inside::parse(&name, &m.tokens) else {
            self.unread(&name, m.path.span(), &m.tokens);
            return Value::default();
        };
        let before = self.in_macro.replace(name.clone());
        let given_to = self.given_to.replace(name);
        let names = self.variables.len();
        let kept = kept && m.path.is_ident("vec");
        let format = m.path.is_ident("format");
        let mut texts = Vec::new();
        for s in &statements {
            self.kept = kept;
            let v = match s {
                // `format!("{name}", name = x)` changes no variable called `name`.
                Stmt::Expr(Expr::Assign(a), None) if name_of(&a.left).is_some() => self.expr(&a.right),
                _ => self.statements(std::slice::from_ref(s)),
            };
            self.put(&v, kept);
            if format {
                texts = all_texts(texts, v.texts);
            }
        }
        self.variables.truncate(names);
        self.given_to = given_to;
        self.in_macro = before;
        Value::text(texts)
    }

    fn unread(&mut self, name: &str, at: Span, tokens: &TokenStream) {
        let mut builds = false;
        let mut todo = vec![tokens.clone().into_iter()];
        let mut name_before = false;
        while let Some(level) = todo.last_mut() {
            match level.next() {
                None => drop(todo.pop()),
                Some(TokenTree::Group(g)) => {
                    builds |= name_before;
                    name_before = false;
                    todo.push(g.stream().into_iter());
                }
                Some(TokenTree::Ident(i)) => name_before = self.names.builders.contains(&i.to_string()),
                Some(_) => name_before = false,
            }
        }
        let place = self.place(at, at);
        self.tree.unread.push(Unread { place, name: name.to_string(), builds });
    }

    fn here(&self) -> Option<Here<'_>> {
        let imports = self.imports.get(self.at.file)?;
        Some(Here { file: self.at.file, module: &self.at.module, owner: self.at.owner.as_deref(), imports })
    }

    fn called(&self, path: &syn::Path) -> Called {
        let written: Vec<String> = path.segments.iter().map(|s| s.ident.to_string()).collect();
        if let [one] = written.as_slice()
            && let Some(v) = self.variable(one)
        {
            let element = v.closure.filter(|f| self.tree.functions.get(*f).is_some_and(|f| f.returns == Returns::Element));
            return element.map_or(Called::Other, |f| Called::Function(one.clone(), Some(f)));
        }
        self.here().map_or(Called::Other, |here| self.table.call(self.names, &here, &written))
    }

    fn call(&mut self, c: &syn::ExprCall, kept: bool) -> Value {
        let (open, close) = (c.paren_token.span.open(), c.paren_token.span.close());
        let Expr::Path(p) = &*c.func else {
            self.unseen_call(c, None);
            self.visit_expr(&c.func);
            self.plain_args(&c.args, None, false);
            return Value::default();
        };
        let start = match self.called(&p.path) {
            Called::Builder(name) => Start::Builder { name, args: Vec::new() },
            Called::Function(name, function) => Start::Function { name, function, args: Vec::new() },
            Called::Other => {
                // A closure in sight is known to give no element.
                let held = p.path.get_ident().map(ToString::to_string);
                if let Some(name) = held.filter(|n| self.variable(n).is_some_and(|v| v.closure.is_none())) {
                    self.unseen_call(c, Some(name));
                }
                let wraps = wraps(&p.path);
                let texts = self.plain_args(&c.args, p.path.segments.last().map(|s| s.ident.to_string()), kept && wraps);
                return if wraps || converts(&p.path) { Value::text(texts) } else { Value::default() };
            }
        };
        let id = self.begin(p.path.span(), start);
        self.start_args(id, &c.args, open, close);
        self.end(id, close);
        Value::chain(id)
    }

    fn unseen_call(&mut self, c: &syn::ExprCall, name: Option<String>) {
        let place = self.place(first(&c.func), c.paren_token.span.close());
        let call = UnseenCall { place, name, function: self.function, parent: self.parent, test: self.in_test() };
        self.tree.unseen_calls.push(call);
    }

    /// The arguments of something that makes no element. Gives the string literals they may be.
    fn plain_args(&mut self, args: &Punctuated<Expr, Token![,]>, given_to: Option<String>, kept: bool) -> Vec<usize> {
        let before = self.given_to.take();
        let mut texts = Vec::new();
        for a in args {
            self.given_to.clone_from(&given_to);
            let v = self.keep(a, kept);
            self.put(&v, kept);
            texts = all_texts(texts, v.texts);
        }
        self.given_to = before;
        texts
    }

    fn begin(&mut self, at: Span, start: Start) -> usize {
        if let Start::Function { function: Some(f), .. } = start
            && let Some(f) = self.tree.functions.get_mut(f)
        {
            f.callers += 1;
        }
        self.tree.chains.push(Chain {
            place: self.place(at, at),
            start,
            calls: Vec::new(),
            given: None,
            function: self.function,
            within: self.within.clone(),
            parent: self.parent,
            used: false,
            handed_on: false,
            returned: false,
            test: self.in_test(),
        });
        self.tree.chains.len() - 1
    }

    fn end(&mut self, id: usize, at: Span) {
        if let Some(c) = self.tree.chains.get_mut(id) {
            c.place.bytes.end = at.byte_range().end;
        }
    }

    fn start_args(&mut self, id: usize, args: &Punctuated<Expr, Token![,]>, open: Span, close: Span) {
        let name = match self.tree.chains.get(id).map(|c| &c.start) {
            Some(Start::Builder { name, .. } | Start::Function { name, .. } | Start::Unknown { name: Some(name), .. }) => name.clone(),
            _ => String::new(),
        };
        // What a function does with its argument, it may do to the element it gives.
        let read = self.args(Parent { chain: id, call: None, arg: 0 }, name, args, open..close, false);
        if let Some(Start::Builder { args, .. } | Start::Function { args, .. } | Start::Unknown { args, .. }) =
            self.tree.chains.get_mut(id).map(|c| &mut c.start)
        {
            *args = read;
        }
    }

    /// A chain of method calls. It is walked from its start, however long it is.
    fn methods(&mut self, e: &Expr, kept: bool) -> Value {
        let mut calls = Vec::new();
        let mut root = e;
        while let Expr::MethodCall(m) = root {
            calls.push(m);
            root = &m.receiver;
        }
        calls.reverse();
        let names: Vec<String> = calls.iter().map(|m| self.names.method(&m.method)).collect();
        // Where what comes out of a call is the last word: only `PASS` after it.
        let end = names.iter().rposition(|n| !PASS.contains(&n.as_str())).map_or(0, |i| i + 1);
        let strong = names.iter().any(|n| self.names.methods.contains(n) || self.table.method(n) != Called::Other);
        let listed = |w: &Self, i: usize, m: &syn::ExprMethodCall| {
            names.get(i).is_some_and(|n| w.names.methods.contains(n) || (!m.args.is_empty() && w.names.is_shared(n)))
        };
        let own = |w: &Self, i: usize| if let Some(n) = names.get(i) { w.table.method(n) } else { Called::Other };
        let first = calls.iter().enumerate().position(|(i, m)| listed(self, i, m) || own(self, i) != Called::Other);
        let unknown = first.is_some_and(|i| own(self, i) == Called::Other);

        // `IconButton::new("save").label("Save")`: no element's builder, but a chain all the same.
        if unknown
            && let Expr::Call(c) = root
            && let Expr::Path(p) = &*c.func
            && self.called(&p.path) == Called::Other
        {
            let name = p.path.segments.iter().map(|s| s.ident.to_string()).collect::<Vec<_>>().join("::");
            let id = self.begin(p.path.span(), Start::Unknown { name: Some(name), args: Vec::new() });
            self.start_args(id, &c.args, c.paren_token.span.open(), c.paren_token.span.close());
            return self.unknown(id, calls, strong);
        }
        let unseen = self.tree.unseen_calls.len();
        let v = self.keep(root, kept && end == 0);
        // The chain that the first call goes on with, if its element was only just made.
        if v.element {
            let made = if let Expr::Call(_) = root { v.origins.chains.first().copied() } else { None };
            let id = made.unwrap_or_else(|| self.begin(root.span(), Start::Element { name: name_of(root), from: v.origins.clone() }));
            let sets = calls.iter().any(|m| m.method.to_string().starts_with("set_"));
            for m in calls {
                self.step(id, m);
            }
            // `b.set_label("x");` changes the element in place, and gives none.
            if sets
                && let Some(name) = name_of(root)
                && let Some((_, held)) = self.variables.iter_mut().rev().find(|(n, _)| *n == name)
            {
                *held = Value::chain(id);
                return Value::default();
            }
            return Value::chain(id);
        }
        self.hand_on(&v);
        if unknown {
            // `(s.make)().key("save")`: the call begins this chain, so it isn't one that is no chain.
            if let Expr::Call(_) = root {
                self.tree.unseen_calls.remove(unseen);
            }
            let id = self.begin(e.span(), Start::Unknown { name: None, args: Vec::new() });
            return self.unknown(id, calls, strong);
        }
        let list = name_of(root).and_then(|n| self.variable(&n)).and_then(|v| v.list);
        let mut id = None;
        let mut texts = v.texts;
        for (i, (m, name)) in calls.into_iter().zip(&names).enumerate() {
            if let Some(id) = id {
                self.step(id, m);
            } else if first == Some(i)
                && let Called::Function(name, function) = self.table.method(name)
            {
                let new = self.begin(e.span(), Start::Function { name, function, args: Vec::new() });
                self.start_args(new, &m.args, m.paren_token.span.open(), m.paren_token.span.close());
                self.end(new, m.paren_token.span.close());
                id = Some(new);
            } else {
                let gives = kept && i + 1 >= end && GIVE.contains(&name.as_str());
                let fills = list.is_some() && i == 0 && FILL.contains(&name.as_str());
                let first = self.tree.chains.len();
                let args = self.plain_args(&m.args, Some(name.clone()), gives || fills);
                texts = match name.as_str() {
                    "unwrap_or" => all_texts(texts, args),
                    same if SAME.contains(&same) => texts,
                    _ => Vec::new(),
                };
                if fills {
                    self.fill(list, first);
                }
            }
        }
        id.map_or_else(|| Value::text(texts), Value::chain)
    }

    /// The calls on something that can't be seen. With a call that only an element has (`strong`) it is taken for one.
    fn unknown(&mut self, id: usize, calls: Vec<&syn::ExprMethodCall>, strong: bool) -> Value {
        for m in calls {
            self.step(id, m);
        }
        if strong {
            return Value::chain(id);
        }
        self.hand_on(&Value::chain(id));
        Value::default()
    }

    /// Adds the call `m` to `chain`.
    fn step(&mut self, chain: usize, m: &syn::ExprMethodCall) {
        let name = self.names.method(&m.method);
        let (open, close) = (m.paren_token.span.open(), m.paren_token.span.close());
        let call = self.tree.chains.get(chain).map_or(0, |c| c.calls.len());
        let place = self.place(m.method.span(), close);
        // A widget's own builder, or a method of the tree, may do more to what it is given.
        let unseen = matches!(self.tree.chains.get(chain).map(|c| &c.start), Some(Start::Unknown { .. }));
        let kept = !self.table.on_element(&name) && (!unseen || matches!(name.as_str(), "child" | "children"));
        let args = self.args(Parent { chain, call: Some(call), arg: 0 }, name.clone(), &m.args, open..close, kept);
        if let Some(c) = self.tree.chains.get_mut(chain) {
            c.calls.push(Call { name, place, args });
        }
        self.end(chain, close);
    }

    /// The arguments between the brackets `at`. `kept` says whether an element among them stays as it is.
    fn args(&mut self, mut parent: Parent, name: String, args: &Punctuated<Expr, Token![,]>, at: Range<Span>, kept: bool) -> Vec<Arg> {
        let outer = self.parent;
        let given_to = self.given_to.replace(name);
        let in_macro = self.in_macro.take();
        let mut out = Vec::new();
        let mut from = at.start;
        for (i, pair) in args.pairs().enumerate() {
            let (e, comma) = pair.into_tuple();
            parent.arg = i;
            self.parent = Some(parent);
            self.strings.push(Vec::new());
            let first = self.tree.chains.len();
            let v = self.keep(e, kept);
            // What is lent (`ring(&mut b)`) goes on by its own name too.
            if parent.call.is_none() && !matches!(e, Expr::Reference(_)) && self.gives_back(parent.chain) == Some(i) {
                if let Some(c) = self.tree.chains.get_mut(parent.chain) {
                    c.given = Some(v.origins.clone());
                }
            } else {
                self.put(&v, kept);
            }
            let strings = self.strings.pop().unwrap_or_default();
            for &c in v.list.and_then(|l| self.lists.get(l)).into_iter().flatten() {
                if let Some(c) = self.tree.chains.get_mut(c) {
                    c.parent = Some(parent);
                }
            }
            let kind = self.kind(e);
            let function = self.function_named(e);
            let mut named = Vec::new();
            if let ArgKind::Name(_) = kind {
                named.extend(v.texts.iter().filter_map(|&t| self.texts.get(t)).cloned());
                named.sort_by_key(|t| (t.place.file, t.place.bytes.start));
            }
            let mut elements = v.origins.chains;
            let inside = self.tree.chains.iter().enumerate().skip(first);
            let inside: Vec<usize> = inside
                .filter(|(c, chain)| chain.parent == Some(parent) && (chain.used || chain.handed_on) && !elements.contains(c))
                .map(|(c, _)| c)
                .collect();
            elements.extend(inside);
            let end = comma.map_or(at.end, |c| c.span);
            out.push(Arg { place: self.arg_place(e, from, end), kind, strings, named, function, elements });
            from = end;
        }
        self.in_macro = in_macro;
        self.given_to = given_to;
        self.parent = outer;
        out
    }

    /// The argument that the function which `chain` begins with gives back.
    fn gives_back(&self, chain: usize) -> Option<usize> {
        let Start::Function { function: Some(f), .. } = self.tree.chains.get(chain)?.start else { return None };
        self.tree.functions.get(f)?.gives_back
    }

    /// An argument's place, from what stands around it: asking `e` for its end would read all of it again, at
    /// every level of a view.
    fn arg_place(&self, e: &Expr, from: Span, to: Span) -> Place {
        let text = self.tree.files.get(self.at.file).map_or("", |f| f.text.as_str());
        let (start, end) = (from.byte_range().end, to.byte_range().start);
        let inside = text.get(start..end).unwrap_or("");
        if inside.contains("//") || inside.contains("/*") {
            // A comment may stand before or after it.
            return self.place(e.span(), e.span());
        }
        let first = start + (inside.len() - inside.trim_start().len());
        let at = from.end();
        let skipped = text.get(start..first).unwrap_or("");
        let (line, column) = match skipped.rsplit_once('\n') {
            Some((lines, last)) => (at.line + lines.matches('\n').count() + 1, last.chars().count()),
            None => (at.line, at.column + skipped.chars().count()),
        };
        Place { file: self.at.file, line, column: column + 1, bytes: first..start + inside.trim_end().len() }
    }

    fn kind(&self, e: &Expr) -> ArgKind {
        match e {
            Expr::Paren(p) => self.kind(&p.expr),
            Expr::Group(g) => self.kind(&g.expr),
            Expr::Reference(r) => self.kind(&r.expr),
            Expr::Closure(_) => ArgKind::Closure,
            Expr::Path(p) => ArgKind::Name(self.written(p.path.span())),
            Expr::Lit(l) => match &l.lit {
                Lit::Str(s) => ArgKind::Text(s.value()),
                Lit::Bool(b) => ArgKind::Bool(b.value),
                Lit::Int(n) => ArgKind::Number(n.to_string()),
                Lit::Float(n) => ArgKind::Number(n.to_string()),
                _ => ArgKind::Other,
            },
            _ => ArgKind::Other,
        }
    }

    /// The function that the argument `e` names, looked through as [`Walker::kind`] does.
    fn function_named(&self, e: &Expr) -> Option<usize> {
        match e {
            Expr::Paren(p) => self.function_named(&p.expr),
            Expr::Group(g) => self.function_named(&g.expr),
            Expr::Reference(r) => self.function_named(&r.expr),
            // `<Save as Named>::run` says more than its path.
            Expr::Path(p) if p.qself.is_none() => match p.path.get_ident().and_then(|i| self.variable(&i.to_string())) {
                Some(held) => held.closure,
                None => self.table.function_or_method(&self.here()?, &written(&p.path)),
            },
            _ => None,
        }
    }

    /// Goes into the body of a function, and gives back what it was in.
    fn enter(&mut self, function: Option<usize>, element: bool) -> Outer {
        Outer {
            function: std::mem::replace(&mut self.function, function),
            returns: std::mem::replace(&mut self.returns, element.then(Value::left)),
            in_closure: std::mem::take(&mut self.in_closure),
            within: std::mem::take(&mut self.within),
            parent: self.parent.take(),
            given_to: self.given_to.take(),
            in_macro: self.in_macro.take(),
            exits: std::mem::take(&mut self.exits),
        }
    }

    fn leave(&mut self, outer: Outer) {
        self.function = outer.function;
        self.returns = outer.returns;
        self.in_closure = outer.in_closure;
        self.within = outer.within;
        self.parent = outer.parent;
        self.given_to = outer.given_to;
        self.in_macro = outer.in_macro;
        self.exits = outer.exits;
    }

    fn body(&mut self, sig: &syn::Signature, body: &Block) {
        let id = self.ids.get(&(self.at.file, sig.ident.span().byte_range().start)).copied();
        let outer = self.enter(id, self.names.returns(self.at.around(&self.table), &sig.output) == Returns::Element);
        // Of what is around it, a function sees the constants only.
        let constants = self.variables.iter().filter(|(_, v)| v.constant).cloned().collect();
        let variables = std::mem::replace(&mut self.variables, constants);
        for input in &sig.inputs {
            if let syn::FnArg::Typed(t) = input {
                let v = if self.names.is_element(self.at.around(&self.table), &t.ty) { Value::unseen() } else { Value::default() };
                self.bind(&t.pat, v, Some(&body.stmts));
            }
        }
        let v = self.block(body);
        self.give_back(v);
        if let (Some(v), Some(f)) = (self.returns.take(), id.and_then(|f| self.tree.functions.get_mut(f))) {
            f.origins = v.origins;
        }
        self.variables = variables;
        self.leave(outer);
    }
}

/// What a walk goes back to after a function inside a function.
struct Outer {
    function: Option<usize>,
    returns: Option<Value>,
    in_closure: bool,
    within: Vec<Within>,
    parent: Option<Parent>,
    given_to: Option<String>,
    in_macro: Option<String>,
    exits: Vec<Exit>,
}

/// The names a pattern brings into sight.
struct Bound<'a>(Vec<&'a syn::PatIdent>);

impl<'ast> Visit<'ast> for Bound<'ast> {
    fn visit_pat_ident(&mut self, i: &'ast syn::PatIdent) {
        self.0.push(i);
        visit::visit_pat_ident(self, i);
    }

    // A guard's own closures bring nothing into sight for the arm.
    fn visit_expr(&mut self, _: &'ast Expr) {}
}

impl<'ast> Visit<'ast> for Walker<'_> {
    fn visit_expr(&mut self, e: &'ast Expr) {
        let v = self.keep(e, false);
        self.hand_on(&v);
    }

    fn visit_block(&mut self, b: &'ast Block) {
        self.kept = false;
        let v = self.block(b);
        self.hand_on(&v);
    }

    fn visit_member(&mut self, _: &'ast Member) {}

    fn visit_macro(&mut self, m: &'ast syn::Macro) {
        self.mac(m, false);
    }

    fn visit_lit_str(&mut self, s: &'ast syn::LitStr) {
        let text = self.string(s);
        if let Some(strings) = self.strings.last_mut() {
            strings.push(text);
        }
    }

    // An attribute's values are no code: `#[doc = "..."]`.
    fn visit_attribute(&mut self, _: &'ast syn::Attribute) {}

    fn visit_item_fn(&mut self, f: &'ast syn::ItemFn) {
        let owner = self.at.owner.take();
        self.body(&f.sig, &f.block);
        self.at.owner = owner;
    }

    fn visit_impl_item_fn(&mut self, f: &'ast syn::ImplItemFn) {
        self.body(&f.sig, &f.block);
    }

    fn visit_trait_item_fn(&mut self, f: &'ast syn::TraitItemFn) {
        if let Some(b) = &f.default {
            self.body(&f.sig, b);
        }
    }

    fn visit_item_mod(&mut self, m: &'ast syn::ItemMod) {
        let before = self.at.enter_module(m);
        // A module in a function's body sees nothing of it.
        let variables = std::mem::take(&mut self.variables);
        visit::visit_item_mod(self, m);
        self.variables = variables;
        self.at = before;
    }

    fn visit_item_impl(&mut self, i: &'ast syn::ItemImpl) {
        let before = self.at.enter_owner(type_name(&i.self_ty), &i.attrs);
        visit::visit_item_impl(self, i);
        self.at = before;
    }

    fn visit_item_trait(&mut self, t: &'ast syn::ItemTrait) {
        let before = self.at.enter_owner(Some(t.ident.to_string()), &t.attrs);
        visit::visit_item_trait(self, t);
        self.at = before;
    }
}

#[cfg(test)]
mod tests;
