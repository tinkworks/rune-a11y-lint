//! Walks the parsed files and writes down their chains.
//!
//! It follows an element through the variables of one function: each variable knows the chains it may hold. A
//! branch works on a copy, and after it a variable may hold what either way left in it.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use proc_macro2::{Span, TokenStream, TokenTree};
use syn::parse::{ParseStream, Parser};
use syn::punctuated::Punctuated;
use syn::spanned::Spanned;
use syn::visit::{self, Visit};
use syn::{Block, Expr, Lit, Member, Pat, Stmt, Token};

use crate::names::{Called, Here, Imports, Known, Module, Names, Table, TestModules, test_only};
use crate::tree::{
    Arg, ArgKind, Call, Chain, File, Function, Kind, Origins, Param, Parent, Place, Returns, Start, Text, Tree, Unread, Within,
};

pub(crate) fn walk(root: &Path, files: Vec<File>, parsed: &[syn::File], names: &Names) -> Tree {
    let modules: Vec<Module> = files.iter().map(|f| Module::of(f.path.strip_prefix(root).unwrap_or(&f.path))).collect();
    let mut tests = HashSet::new();
    for (file, module) in parsed.iter().zip(&modules) {
        let mut found = TestModules { at: module.path.clone(), found: Vec::new() };
        found.visit_file(file);
        tests.extend(found.found.into_iter().map(|path| Module { root: module.root.clone(), path }));
    }
    let mut collector =
        Collector { names, tree: Tree { files, ..Tree::default() }, table: Table::default(), ids: HashMap::new(), at: At::default() };
    let contexts = || {
        modules.iter().enumerate().map(|(file, module)| {
            let declared = (1..=module.path.len())
                .any(|n| tests.contains(&Module { root: module.root.clone(), path: module.path.get(..n).unwrap_or_default().to_vec() }));
            // `tests.rs`, or anything under a `tests` directory.
            let by_name = module.path.iter().any(|p| p == "tests");
            At { file, module: module.clone(), owner: None, test: declared || by_name }
        })
    };
    for (file, at) in parsed.iter().zip(contexts()) {
        collector.at = at;
        collector.visit_file(file);
    }
    let Collector { tree, table, ids, .. } = collector;
    let mut walker = Walker {
        names,
        table,
        ids,
        tree,
        imports: Imports::default(),
        at: At::default(),
        function: None,
        returns: None,
        in_closure: false,
        variables: Vec::new(),
        within: Vec::new(),
        parent: None,
        given_to: None,
        in_macro: None,
        strings: Vec::new(),
    };
    for (file, at) in parsed.iter().zip(contexts()) {
        walker.at = at;
        walker.imports = Imports::of(file);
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
    test: bool,
}

impl At {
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
    at: At,
}

impl Collector<'_> {
    fn add(&mut self, sig: &syn::Signature, attrs: &[syn::Attribute], end: Span) {
        let id = self.tree.functions.len();
        let returns = self.names.returns(&sig.output);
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
            passed: false,
        };
        let known = Known {
            id,
            file: self.at.file,
            module: self.at.module.clone(),
            owner: self.at.owner.clone(),
            element: returns == Returns::Element,
        };
        let table = if method { &mut self.table.methods } else { &mut self.table.free };
        table.entry(function.name.clone()).or_default().push(known);
        self.ids.insert((self.at.file, sig.ident.span().byte_range().start), id);
        self.tree.functions.push(function);
    }
}

impl<'ast> Visit<'ast> for Collector<'_> {
    fn visit_item_fn(&mut self, f: &'ast syn::ItemFn) {
        self.add(&f.sig, &f.attrs, f.block.brace_token.span.close());
        // A function inside a function has no owner.
        let owner = self.at.owner.take();
        visit::visit_item_fn(self, f);
        self.at.owner = owner;
    }

    fn visit_impl_item_fn(&mut self, f: &'ast syn::ImplItemFn) {
        self.add(&f.sig, &f.attrs, f.block.brace_token.span.close());
        visit::visit_impl_item_fn(self, f);
    }

    fn visit_trait_item_fn(&mut self, f: &'ast syn::TraitItemFn) {
        let end = f.default.as_ref().map(|b| b.brace_token.span.close()).or(f.semi_token.as_ref().map(|s| s.span));
        self.add(&f.sig, &f.attrs, end.unwrap_or_else(|| f.sig.ident.span()));
        visit::visit_trait_item_fn(self, f);
    }

    fn visit_item_mod(&mut self, m: &'ast syn::ItemMod) {
        let before = self.at.enter_module(m);
        visit::visit_item_mod(self, m);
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

/// What an expression gives.
#[derive(Clone, Debug, Default)]
struct Value {
    /// Whether it is an element.
    element: bool,
    /// Whether it gives nothing, because it leaves: `return x`.
    leaves: bool,
    /// The function it is, when it is a closure held by a variable.
    closure: Option<usize>,
    origins: Origins,
}

impl Value {
    fn chain(id: usize) -> Value {
        Value { element: true, origins: Origins { chains: vec![id], complete: true }, ..Value::default() }
    }

    fn unseen() -> Value {
        Value { element: true, ..Value::default() }
    }

    fn left() -> Value {
        Value { leaves: true, ..Value::default() }
    }

    /// Either this or `other`.
    fn or(mut self, other: Value) -> Value {
        if self.leaves || other.leaves {
            return if self.leaves { other } else { self };
        }
        self.origins.complete &= other.origins.complete;
        self.closure = self.closure.filter(|c| other.closure == Some(*c));
        for c in other.origins.chains {
            if !self.origins.chains.contains(&c) {
                self.origins.chains.push(c);
            }
        }
        self.element |= other.element;
        self
    }
}

type Variables = Vec<(String, Value)>;

/// What the variables may hold after either `a` or `b`, which began as copies of one list.
fn either(a: Variables, b: Variables) -> Variables {
    a.into_iter().zip(b).map(|((name, a), (_, b))| (name, a.or(b))).collect()
}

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
    imports: Imports,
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
    /// The string literals of each argument being read, the innermost last.
    strings: Vec<Vec<Text>>,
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

    /// `v` is put somewhere this walk doesn't follow.
    fn put(&mut self, v: &Value) {
        for &c in &v.origins.chains {
            if let Some(c) = self.tree.chains.get_mut(c) {
                c.used = true;
            }
        }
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
            self.put(&v);
        }
    }

    fn variable(&self, name: &str) -> Option<&Value> {
        self.variables.iter().rev().find(|(n, _)| n == name).map(|(_, v)| v)
    }

    /// Brings the names of `pat` into sight, holding `v` when it is only a name.
    fn bind(&mut self, pat: &Pat, v: Value) {
        match pat {
            Pat::Ident(i) if i.subpat.is_none() => self.variables.push((i.ident.to_string(), v)),
            Pat::Type(t) => {
                let v = if !v.element && self.names.is_element(&t.ty) { Value::unseen() } else { v };
                self.bind(&t.pat, v);
            }
            _ => {
                self.put(&v);
                let mut names = Bound(Vec::new());
                names.visit_pat(pat);
                self.variables.extend(names.0.into_iter().map(|n| (n, Value::default())));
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

    fn statements(&mut self, all: &[Stmt]) -> Value {
        let mut last = Value::default();
        for s in all {
            last = match s {
                Stmt::Expr(e, semi) => {
                    let v = self.expr(e);
                    if semi.is_some() && !v.leaves {
                        self.put(&v);
                        Value::default()
                    } else {
                        v
                    }
                }
                Stmt::Macro(m) => self.mac(&m.mac),
                Stmt::Local(l) => {
                    let mut v = Value::default();
                    if let Some(init) = &l.init {
                        v = match (&*init.expr, &l.pat) {
                            (Expr::Closure(c), Pat::Ident(name)) => self.named_closure(name.ident.to_string(), c),
                            (e, _) => self.expr(e),
                        };
                        if let Some((_, other)) = &init.diverge {
                            let before = self.variables.clone();
                            self.inside(Within::Else { condition: "let".into() }, |w| w.expr(other));
                            self.variables = before;
                        }
                    }
                    self.bind(&l.pat, v);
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
        match e {
            Expr::MethodCall(_) => self.methods(e),
            Expr::Call(c) => self.call(c),
            Expr::Path(p) => self.path(&p.path),
            Expr::Paren(p) => self.expr(&p.expr),
            Expr::Group(g) => self.expr(&g.expr),
            Expr::Reference(r) => self.expr(&r.expr),
            Expr::Block(b) => self.block(&b.block),
            Expr::Unsafe(b) => self.block(&b.block),
            Expr::If(i) => self.if_else(i),
            Expr::Match(m) => self.arms(m),
            Expr::ForLoop(f) => {
                self.visit_expr(&f.expr);
                let over = self.between(f.for_token.span, f.body.brace_token.span.open());
                self.repeat(over, Some(&f.pat), &f.body)
            }
            Expr::While(w) => {
                let names = self.variables.len();
                self.visit_expr(&w.cond);
                let over = self.between(w.while_token.span, w.body.brace_token.span.open());
                let v = self.repeat(over, None, &w.body);
                self.variables.truncate(names);
                v
            }
            Expr::Loop(l) => self.repeat(String::new(), None, &l.body),
            Expr::Closure(c) => self.closure(c),
            Expr::Let(l) => {
                let v = self.expr(&l.expr);
                self.bind(&l.pat, v);
                Value::default()
            }
            Expr::Return(r) => {
                let v = r.expr.as_ref().map_or_default(|e| self.expr(e));
                if self.in_closure {
                    self.put(&v);
                } else {
                    self.give_back(v);
                }
                Value::left()
            }
            Expr::Break(b) => {
                if let Some(e) = &b.expr {
                    self.visit_expr(e);
                }
                Value::left()
            }
            Expr::Continue(_) => Value::left(),
            Expr::Assign(a) => {
                let v = self.expr(&a.right);
                let name = if let Expr::Path(p) = &*a.left { p.path.get_ident().map(ToString::to_string) } else { None };
                let held = name.and_then(|n| self.variables.iter_mut().rev().find(|(m, _)| *m == n));
                if let Some((_, held)) = held {
                    *held = v;
                } else {
                    self.put(&v);
                    self.visit_expr(&a.left);
                }
                Value::default()
            }
            Expr::Macro(m) => self.mac(&m.mac),
            _ => {
                // Each part comes back through `visit_expr`.
                visit::visit_expr(self, e);
                Value::default()
            }
        }
    }

    fn path(&mut self, path: &syn::Path) -> Value {
        if let Some(v) = path.get_ident().and_then(|i| self.variable(&i.to_string())).cloned() {
            if let Some(f) = v.closure.and_then(|f| self.tree.functions.get_mut(f)) {
                f.passed = true;
            }
            return v;
        }
        if let Called::Function(_, Some(f)) = self.called(path)
            && let Some(f) = self.tree.functions.get_mut(f)
        {
            f.passed = true;
        }
        Value::default()
    }

    fn if_else(&mut self, i: &syn::ExprIf) -> Value {
        let names = self.variables.len();
        self.visit_expr(&i.cond);
        let condition = self.between(i.if_token.span, i.then_branch.brace_token.span.open());
        let mut before = self.variables.clone();
        before.truncate(names);
        let then = self.inside(Within::If { condition: condition.clone() }, |w| w.block(&i.then_branch));
        self.variables.truncate(names);
        let after = std::mem::replace(&mut self.variables, before);
        let other = match &i.else_branch {
            Some((_, e)) => self.inside(Within::Else { condition }, |w| w.expr(e)),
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

    fn arms(&mut self, m: &syn::ExprMatch) -> Value {
        self.visit_expr(&m.expr);
        let value = self.between(m.match_token.span, m.brace_token.span.open());
        let before = self.variables.clone();
        let mut after: Option<Variables> = None;
        let mut out = Value::left();
        for arm in &m.arms {
            self.variables.clone_from(&before);
            let pattern = self.written(arm.pat.span());
            let v = self.inside(Within::Arm { value: value.clone(), pattern }, |w| {
                w.bind(&arm.pat, Value::default());
                if let Pat::Guard(g) = &arm.pat {
                    w.visit_expr(&g.guard);
                }
                w.expr(&arm.body)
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

    fn repeat(&mut self, over: String, pat: Option<&Pat>, body: &Block) -> Value {
        let before = self.variables.clone();
        self.inside(Within::Loop { over }, |w| {
            if let Some(pat) = pat {
                w.bind(pat, Value::default());
            }
            let v = w.block(body);
            w.put(&v);
        });
        let after = std::mem::take(&mut self.variables);
        self.variables = either(before, after);
        Value::default()
    }

    fn closure(&mut self, c: &syn::ExprClosure) -> Value {
        let before = self.variables.clone();
        let in_closure = std::mem::replace(&mut self.in_closure, true);
        let given_to = self.given_to.clone();
        self.inside(Within::Closure { given_to }, |w| {
            for pat in &c.inputs {
                w.bind(pat, Value::default());
            }
            let v = w.expr(&c.body);
            w.put(&v);
        });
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
            passed: false,
        });
        let before = self.variables.clone();
        let names = before.len();
        let outer = self.enter(Some(id), true);
        for pat in &c.inputs {
            self.bind(pat, Value::default());
        }
        let v = self.expr(&c.body);
        self.give_back(v);
        let given = self.returns.take().unwrap_or_default();
        self.leave(outer);
        self.variables.truncate(names);
        let after = std::mem::take(&mut self.variables);
        self.variables = either(before, after);
        if !given.element {
            self.put(&given);
        } else if let Some(f) = self.tree.functions.get_mut(id) {
            f.returns = Returns::Element;
            f.origins = given.origins;
        }
        Value { closure: Some(id), ..Value::default() }
    }

    fn in_test(&self) -> bool {
        self.at.test || self.function.and_then(|f| self.tree.functions.get(f)).is_some_and(|f| f.test)
    }

    fn mac(&mut self, m: &syn::Macro) -> Value {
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
        for s in &statements {
            let v = self.statements(std::slice::from_ref(s));
            self.put(&v);
        }
        self.variables.truncate(names);
        self.given_to = given_to;
        self.in_macro = before;
        Value::default()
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

    fn called(&self, path: &syn::Path) -> Called {
        let written: Vec<String> = path.segments.iter().map(|s| s.ident.to_string()).collect();
        if let [one] = written.as_slice()
            && let Some(v) = self.variable(one)
        {
            let element = v.closure.filter(|f| self.tree.functions.get(*f).is_some_and(|f| f.returns == Returns::Element));
            return element.map_or(Called::Other, |f| Called::Function(one.clone(), Some(f)));
        }
        let here = Here { file: self.at.file, module: &self.at.module, owner: self.at.owner.as_deref(), imports: &self.imports };
        self.table.call(self.names, &here, &written)
    }

    fn call(&mut self, c: &syn::ExprCall) -> Value {
        let (open, close) = (c.paren_token.span.open(), c.paren_token.span.close());
        let Expr::Path(p) = &*c.func else {
            self.visit_expr(&c.func);
            self.plain_args(&c.args, None);
            return Value::default();
        };
        let start = match self.called(&p.path) {
            Called::Builder(name) => Start::Builder { name, args: Vec::new() },
            Called::Function(name, function) => Start::Function { name, function, args: Vec::new() },
            Called::Other => {
                self.plain_args(&c.args, p.path.segments.last().map(|s| s.ident.to_string()));
                return Value::default();
            }
        };
        let id = self.begin(p.path.span(), start);
        self.start_args(id, &c.args, open, close);
        self.end(id, close);
        Value::chain(id)
    }

    /// The arguments of something that makes no element.
    fn plain_args(&mut self, args: &Punctuated<Expr, Token![,]>, given_to: Option<String>) {
        let before = std::mem::replace(&mut self.given_to, given_to);
        args.iter().for_each(|a| self.visit_expr(a));
        self.given_to = before;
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
            function: self.function,
            within: self.within.clone(),
            parent: self.parent,
            used: false,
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
            Some(Start::Builder { name, .. } | Start::Function { name, .. }) => name.clone(),
            _ => String::new(),
        };
        let read = self.args(Parent { chain: id, call: None, arg: 0 }, name, args, open, close);
        if let Some(Start::Builder { args, .. } | Start::Function { args, .. }) = self.tree.chains.get_mut(id).map(|c| &mut c.start) {
            *args = read;
        }
    }

    /// A chain of method calls. It is walked from its start, however long it is.
    fn methods(&mut self, e: &Expr) -> Value {
        let mut calls = Vec::new();
        let mut root = e;
        while let Expr::MethodCall(m) = root {
            calls.push(m);
            root = &m.receiver;
        }
        let v = self.expr(root);
        // The chain that the first call goes on with, if its element was only just made.
        let mut id = match (&v, root) {
            (_, Expr::Call(_)) if v.element => v.origins.chains.first().copied(),
            _ if v.element => {
                let name = if let Expr::Path(p) = root { p.path.get_ident().map(ToString::to_string) } else { None };
                Some(self.begin(root.span(), Start::Element { name, from: v.origins.clone() }))
            }
            _ => None,
        };
        let sets = v.element && calls.iter().any(|c| c.method.to_string().starts_with("set_"));
        for m in calls.into_iter().rev() {
            let name = m.method.to_string();
            let (open, close) = (m.paren_token.span.open(), m.paren_token.span.close());
            let Some(chain) = id else {
                if let Called::Function(name, function) = self.table.method(&name) {
                    let new = self.begin(e.span(), Start::Function { name, function, args: Vec::new() });
                    self.start_args(new, &m.args, open, close);
                    self.end(new, close);
                    id = Some(new);
                    continue;
                }
                if self.names.methods.contains(&name) {
                    let new = self.begin(e.span(), Start::Unknown);
                    self.step(new, name, m);
                    id = Some(new);
                    continue;
                }
                self.plain_args(&m.args, Some(name));
                continue;
            };
            self.step(chain, name, m);
        }
        // `b.set_label("x");` changes the element in place, and gives none.
        if let (Some(id), Expr::Path(p)) = (id, root)
            && sets
            && let Some(name) = p.path.get_ident().map(ToString::to_string)
            && let Some((_, held)) = self.variables.iter_mut().rev().find(|(n, _)| *n == name)
        {
            *held = Value::chain(id);
            return Value::default();
        }
        id.map_or_default(Value::chain)
    }

    /// Adds the call `m` to `chain`.
    fn step(&mut self, chain: usize, name: String, m: &syn::ExprMethodCall) {
        let (open, close) = (m.paren_token.span.open(), m.paren_token.span.close());
        let call = self.tree.chains.get(chain).map_or(0, |c| c.calls.len());
        let place = self.place(m.method.span(), close);
        let args = self.args(Parent { chain, call: Some(call), arg: 0 }, name.clone(), &m.args, open, close);
        if let Some(c) = self.tree.chains.get_mut(chain) {
            c.calls.push(Call { name, place, args });
        }
        self.end(chain, close);
    }

    fn args(&mut self, mut parent: Parent, name: String, args: &Punctuated<Expr, Token![,]>, open: Span, close: Span) -> Vec<Arg> {
        let outer = self.parent;
        let given_to = self.given_to.replace(name);
        let in_macro = self.in_macro.take();
        let mut out = Vec::new();
        let mut from = open;
        for (i, pair) in args.pairs().enumerate() {
            let (e, comma) = pair.into_tuple();
            parent.arg = i;
            self.parent = Some(parent);
            self.strings.push(Vec::new());
            let first = self.tree.chains.len();
            let v = self.expr(e);
            self.put(&v);
            let strings = self.strings.pop().unwrap_or_default();
            let mut elements = v.origins.chains;
            let inside = self.tree.chains.iter().enumerate().skip(first);
            let inside: Vec<usize> =
                inside.filter(|(c, chain)| chain.parent == Some(parent) && chain.used && !elements.contains(c)).map(|(c, _)| c).collect();
            elements.extend(inside);
            let end = comma.map_or(close, |c| c.span);
            out.push(Arg { place: self.arg_place(e, from, end), kind: self.kind(e), strings, elements });
            from = end;
        }
        self.in_macro = in_macro;
        self.given_to = given_to;
        self.parent = outer;
        out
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
    }

    fn body(&mut self, sig: &syn::Signature, body: &Block) {
        let id = self.ids.get(&(self.at.file, sig.ident.span().byte_range().start)).copied();
        let outer = self.enter(id, self.names.returns(&sig.output) == Returns::Element);
        let variables = std::mem::take(&mut self.variables);
        for input in &sig.inputs {
            if let syn::FnArg::Typed(t) = input {
                let v = if self.names.is_element(&t.ty) { Value::unseen() } else { Value::default() };
                self.bind(&t.pat, v);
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
}

/// The names a pattern brings into sight.
struct Bound(Vec<String>);

impl<'ast> Visit<'ast> for Bound {
    fn visit_pat_ident(&mut self, i: &'ast syn::PatIdent) {
        self.0.push(i.ident.to_string());
        visit::visit_pat_ident(self, i);
    }

    // A guard's own closures bring nothing into sight for the arm.
    fn visit_expr(&mut self, _: &'ast Expr) {}
}

impl<'ast> Visit<'ast> for Walker<'_> {
    fn visit_expr(&mut self, e: &'ast Expr) {
        let v = self.expr(e);
        self.put(&v);
    }

    fn visit_block(&mut self, b: &'ast Block) {
        let v = self.block(b);
        self.put(&v);
    }

    fn visit_member(&mut self, _: &'ast Member) {}

    fn visit_macro(&mut self, m: &'ast syn::Macro) {
        self.mac(m);
    }

    fn visit_lit_str(&mut self, s: &'ast syn::LitStr) {
        let text = Text { value: s.value(), place: self.place(s.span(), s.span()), in_macro: self.in_macro.clone() };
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
        visit::visit_item_mod(self, m);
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
