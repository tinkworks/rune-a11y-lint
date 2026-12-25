//! Which functions give back the element they are given, with nothing done to it but calls:
//! `fn ring(e: El) -> El { e.focus_ring(2.0) }`.
//!
//! It goes by the syntax alone, and only by the ways of writing it that it knows. Anything else done with the element
//! may store it, copy it or put it into another one, so the function isn't taken for such a helper.

use syn::visit::Visit;
use syn::{Block, Expr, Stmt};

use crate::names::Names;
use crate::types::Around;
use crate::walk::{idents, name_of, pat_name};

/// The parameter of `sig`, written `around` there, not counting `self`, that every way out of `body` gives back.
pub(crate) fn gives_back(names: &Names, around: Around<'_>, sig: &syn::Signature, body: &Block) -> Option<usize> {
    let syn::ReturnType::Type(_, given) = &sig.output else { return None };
    // What a reference is to may be changed in place.
    let owned = |ty: &syn::Type| matches!(ty, syn::Type::Path(_)) && names.is_element(around, ty);
    if sig.asyncness.is_some() || !owned(given) {
        return None;
    }
    let params = sig.inputs.iter().filter_map(|i| if let syn::FnArg::Typed(t) = i { Some(t) } else { None });
    let mut elements = params.enumerate().filter(|(_, t)| owned(&t.ty));
    elements.find_map(|(at, t)| Followed { held: vec![pat_name(&t.pat)?] }.block(body).then_some(at))
}

/// The variables that hold the element.
struct Followed {
    held: Vec<String>,
}

impl Followed {
    /// Whether `e` gives the element, or leaves the function with it.
    fn gives(&mut self, e: &Expr) -> bool {
        match e {
            Expr::Path(_) => name_of(e).is_some_and(|n| self.held.contains(&n)),
            Expr::MethodCall(_) => {
                // From the last call to the first, however many there are.
                let mut e = e;
                while let Expr::MethodCall(m) = e {
                    // `e.set_label("x")` gives nothing, and a clone leaves the element for something else.
                    let name = m.method.to_string();
                    if name == "clone" || name.starts_with("set_") || !m.args.iter().all(|a| self.apart(|u| u.visit_expr(a))) {
                        return false;
                    }
                    e = &m.receiver;
                }
                self.gives(e)
            }
            Expr::Paren(p) => self.gives(&p.expr),
            Expr::Group(g) => self.gives(&g.expr),
            Expr::Block(b) if b.label.is_none() => self.block(&b.block),
            Expr::If(i) => {
                let other = i.else_branch.as_ref().is_some_and(|(_, e)| self.gives(e));
                other && self.apart(|u| u.visit_expr(&i.cond)) && self.block(&i.then_branch)
            }
            Expr::Match(m) => self.arms(m, Self::gives),
            Expr::Return(r) => r.expr.as_ref().is_some_and(|e| self.gives(e)),
            _ => false,
        }
    }

    /// Whether `b` gives the element.
    fn block(&mut self, b: &Block) -> bool {
        let Some((last, before)) = b.stmts.split_last() else { return false };
        self.scoped(|f| {
            before.iter().all(|s| f.statement(s))
                && match last {
                    Stmt::Expr(e, None) | Stmt::Expr(e @ Expr::Return(_), Some(_)) => f.gives(e),
                    _ => false,
                }
        })
    }

    /// Whether the element is still held after `s`, or was given back.
    fn statement(&mut self, s: &Stmt) -> bool {
        match s {
            Stmt::Expr(e, _) => self.keeps(e),
            Stmt::Local(l) => {
                let Some(init) = &l.init else { return self.apart(|u| u.visit_local(l)) };
                if init.diverge.is_none()
                    && let Some(name) = pat_name(&l.pat)
                    && self.gives(&init.expr)
                {
                    self.held.push(name);
                    return true;
                }
                // `let Some(name) = name else { return e };`
                self.apart(|u| {
                    u.visit_pat(&l.pat);
                    u.visit_expr(&init.expr);
                }) && init.diverge.as_ref().is_none_or(|(_, e)| self.keeps(e))
            }
            _ => self.apart(|u| u.visit_stmt(s)),
        }
    }

    /// [`Followed::statement`] for an expression whose value goes nowhere.
    fn keeps(&mut self, e: &Expr) -> bool {
        match e {
            Expr::Assign(a) if name_of(&a.left).is_some_and(|n| self.held.contains(&n)) => self.gives(&a.right),
            Expr::Return(_) => self.gives(e),
            Expr::Block(b) if b.label.is_none() => self.scoped(|f| b.block.stmts.iter().all(|s| f.statement(s))),
            Expr::If(i) => {
                self.apart(|u| u.visit_expr(&i.cond))
                    && self.scoped(|f| i.then_branch.stmts.iter().all(|s| f.statement(s)))
                    && i.else_branch.as_ref().is_none_or(|(_, e)| self.keeps(e))
            }
            Expr::Match(m) => self.arms(m, Self::keeps),
            _ => self.apart(|u| u.visit_expr(e)),
        }
    }

    fn arms(&mut self, m: &syn::ExprMatch, body: fn(&mut Self, &Expr) -> bool) -> bool {
        self.apart(|u| u.visit_expr(&m.expr)) && m.arms.iter().all(|a| self.apart(|u| u.visit_pat(&a.pat)) && body(self, &a.body))
    }

    /// Runs `inside`. The variables it brings into sight go out of sight again.
    fn scoped(&mut self, inside: impl FnOnce(&mut Self) -> bool) -> bool {
        let before = self.held.len();
        let out = inside(self);
        self.held.truncate(before);
        out
    }

    /// Whether what `read` visits has nothing to do with the element, and doesn't leave the function.
    fn apart(&self, read: impl FnOnce(&mut Used<'_>)) -> bool {
        let mut used = Used { held: &self.held, found: false };
        read(&mut used);
        !used.found
    }
}

/// Whether some code names one of `held`, or returns.
struct Used<'a> {
    held: &'a [String],
    found: bool,
}

impl<'ast> Visit<'ast> for Used<'_> {
    fn visit_ident(&mut self, i: &'ast proc_macro2::Ident) {
        self.found |= self.held.iter().any(|h| i == h);
    }

    // The name of a method or a field is no variable's.
    fn visit_expr_method_call(&mut self, m: &'ast syn::ExprMethodCall) {
        self.visit_expr(&m.receiver);
        m.args.iter().for_each(|a| self.visit_expr(a));
    }

    fn visit_member(&mut self, _: &'ast syn::Member) {}

    fn visit_expr_return(&mut self, _: &'ast syn::ExprReturn) {
        self.found = true;
    }

    fn visit_expr_try(&mut self, _: &'ast syn::ExprTry) {
        self.found = true;
    }

    fn visit_macro(&mut self, m: &'ast syn::Macro) {
        // `format!("{e}")` names it in a string.
        let text = m.tokens.to_string();
        let named = |h: &String| text.contains(&format!("{{{h}"));
        self.found |= idents(&m.tokens).iter().any(|i| i == "return" || self.held.iter().any(|h| i == h)) || self.held.iter().any(named);
    }
}
