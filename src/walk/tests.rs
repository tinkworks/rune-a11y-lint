//! What each way of writing a view gives.

use std::path::PathBuf;

use crate::{ArgKind, Chain, Has, Kind, Names, Returns, Start, Tree, Within, read_files};

fn tree(files: &[(&str, &str)]) -> Tree {
    let files = files.iter().map(|(p, t)| (PathBuf::from(p), (*t).to_string())).collect();
    read_files(files, &Names::default()).expect("the source parses")
}

fn one(text: &str) -> Tree {
    tree(&[("src/ui.rs", text)])
}

/// The chain with a call to `.key("name")`.
fn keyed<'t>(tree: &'t Tree, name: &str) -> (usize, &'t Chain) {
    let has = |c: &Chain| c.calls.iter().any(|c| c.name == "key" && c.args.iter().any(|a| a.kind == ArgKind::Text(name.into())));
    let mut found = tree.chains.iter().enumerate().filter(|(_, c)| has(c));
    let first = found.next().unwrap_or_else(|| panic!("no chain with the key {name:?}"));
    assert!(found.next().is_none(), "two chains with the key {name:?}");
    first
}

fn calls(c: &Chain) -> Vec<&str> {
    c.calls.iter().map(|c| c.name.as_str()).collect()
}

#[test]
fn a_chain_has_its_calls_arguments_and_places() {
    let t = one(
        "fn view() -> El {\n    row()\n        .key(\"é\").gap(4.0) // a note, with a comma\n        .child(\n            text(\"Hi\"))\n}\n",
    );
    let [outer, inner] = t.chains.as_slice() else { panic!("{:?}", t.chains) };
    assert_eq!((t.show(&outer.place), calls(outer)), ("src/ui.rs:2:5".into(), vec!["key", "gap", "child"]));
    assert!(t.text(&outer.place).starts_with("row()") && t.text(&outer.place).ends_with("text(\"Hi\"))"));
    assert_eq!(t.text(&outer.calls[0].place), "key(\"é\")");
    // Columns count characters, bytes count bytes: `é` is before this.
    assert_eq!((outer.calls[1].place.column, t.text(&outer.calls[1].args[0].place)), (19, "4.0"));
    let arg = &outer.calls[2].args[0];
    assert_eq!((t.show(&arg.place), t.text(&arg.place), &arg.elements), ("src/ui.rs:5:13".into(), "text(\"Hi\")", &vec![1]));
    let parent = inner.parent.expect("it is inside the first");
    assert_eq!((parent.chain, parent.call, parent.arg), (0, Some(2), 0));
    assert!(outer.returned && !outer.used && inner.used);
    assert_eq!(t.elements().collect::<Vec<_>>(), [0, 1]);
}

#[test]
fn an_argument_next_to_a_comment_is_itself() {
    let t = one("fn view() -> El { row().px(/* wide */ 4.0 /* points */).label(\n// why\n\"x\" // end\n) }");
    let c = &t.chains[0];
    let shown: Vec<_> = c.calls.iter().map(|c| (t.text(&c.args[0].place), c.args[0].place.line)).collect();
    assert_eq!(shown, [("4.0", 1), ("\"x\"", 3)]);
}

#[test]
fn strings_are_found_where_they_are() {
    let t = one(
        "fn view(open: bool) -> El {\n    row().label(if open { \"Less\" } else { \"More\" }).help(format!(\"{open} now\")).child(text(\"Mine\"))\n}",
    );
    let strings = |call: usize| -> Vec<_> {
        t.chains[0].calls[call].args[0].strings.iter().map(|s| (s.value.as_str(), s.in_macro.as_deref())).collect()
    };
    assert_eq!(strings(0), [("Less", None), ("More", None)]);
    assert_eq!(strings(1), [("{open} now", Some("format"))]);
    assert!(strings(2).is_empty(), "the inner chain has it");
}

#[test]
fn a_variable_goes_on_with_what_either_branch_left() {
    let t = one("fn view(a: bool) -> El {
        let mut c = col().key(\"start\");
        if a { c = c.key(\"then\"); }
        c.key(\"end\")
    }");
    let (start, then, end) = (keyed(&t, "start").0, keyed(&t, "then").0, keyed(&t, "end").0);
    assert_eq!(t.origins(then).chains, [start]);
    let mut from = t.origins(end);
    from.chains.sort_unstable();
    assert_eq!((from.chains, from.complete), (vec![start, then], true));
    assert_eq!(t.chains[then].within, [Within::If { condition: "a".into() }]);
    assert_eq!(t.elements().collect::<Vec<_>>(), [end], "the others are parts of it");
}

#[test]
fn a_branch_that_leaves_changes_nothing_after_it() {
    let t = one("fn view(a: bool) -> El {
        let mut c = col().key(\"start\");
        if a { c = c.key(\"gone\"); return c; }
        c.key(\"end\")
    }");
    assert_eq!(t.origins(keyed(&t, "end").0).chains, [keyed(&t, "start").0]);
    assert!(t.chains[keyed(&t, "gone").0].returned);
}

#[test]
fn a_call_in_place_changes_the_variable() {
    let t = one("fn view() -> El { let mut b = row().key(\"start\"); if x() { b.set_label(\"x\"); } b.key(\"end\") }");
    let end = keyed(&t, "end").0;
    assert_eq!((t.find(end, "set_label").has, t.elements().collect::<Vec<_>>()), (Has::Sometimes, vec![end]));
}

#[test]
fn a_loop_may_not_run() {
    let t = one("fn view(all: &[u8]) -> El {
        let mut c = col().key(\"start\");
        for x in all.iter() { c = c.key(\"each\"); }
        c.key(\"end\")
    }");
    assert_eq!(t.origins(keyed(&t, "end").0).chains, [keyed(&t, "start").0, keyed(&t, "each").0]);
    assert_eq!(keyed(&t, "each").1.within, [Within::Loop { over: "x in all.iter()".into() }]);
}

#[test]
fn a_match_says_which_arm() {
    let t = one("fn view(k: K) -> El {
        let b = match k { K::A if on() => row().key(\"a\"), K::B(row) => row, _ => col().key(\"c\") };
        b.key(\"end\")
    }");
    let arm = |pattern: &str| [Within::Arm { value: "k".into(), pattern: pattern.into() }];
    assert_eq!(keyed(&t, "a").1.within, arm("K::A if on()"));
    let from = t.origins(keyed(&t, "end").0);
    assert_eq!((from.chains, from.complete), (vec![keyed(&t, "a").0, keyed(&t, "c").0], false), "K::B's row is out of sight");
}

#[test]
fn a_closure_says_what_it_is_given_to() {
    let t = one("fn view(all: &[u8]) -> El {
        col().key(\"list\").children(all.iter().map(|x| row().key(\"each\"))).on_press(|s| go(s))
    }");
    let ((list, outer), (each, inner)) = (keyed(&t, "list"), keyed(&t, "each"));
    assert_eq!(inner.within, [Within::Closure { given_to: Some("map".into()) }]);
    assert_eq!((outer.calls[1].args[0].elements.as_slice(), inner.parent.map(|p| p.chain)), ([each].as_slice(), Some(list)));
    assert_eq!(outer.calls[2].args[0].kind, ArgKind::Closure);
}

#[test]
fn a_helper_gives_the_chains_it_returns() {
    let t = tree(&[
        (
            "app/src/ui.rs",
            "pub fn button(id: &str, p: &Pal) -> El { let b = row().role(\"button\"); if x() { b.key(\"one\") } else { b } }",
        ),
        (
            "app/src/lib.rs",
            "use crate::ui::{self, button};\nfn a() -> El { ui::button(\"x\", p).key(\"a\") }\nfn b() -> El { button(\"y\", p).label(\"b\") }",
        ),
        ("other/src/ui.rs", "fn button() -> u8 { 1 }"),
    ]);
    let (a, chain) = keyed(&t, "a");
    let Start::Function { name, function: Some(f), args } = &chain.start else { panic!("{:?}", chain.start) };
    assert_eq!((name.as_str(), args.len(), t.functions[*f].params[0].name.as_str()), ("button", 2, "id"));
    assert_eq!((t.functions[*f].callers, t.functions[*f].returns, t.functions[*f].origins.chains.len()), (2, Returns::Element, 2));
    assert_eq!(t.find(a, "role").has, Has::Always);
    assert_eq!(t.find(a, "label").has, Has::Never);
    assert_eq!(t.find(keyed(&t, "one").0, "role").has, Has::Always);
    // Two callers go on with what `button` returns, so neither of its own chains is an element by itself.
    assert_eq!(t.elements().count(), 2);
}

#[test]
fn a_closure_held_by_a_variable_is_a_function() {
    let t = one("fn view() -> El {
        let line = |key: &str| { if key.is_empty() { return el(); } row().key(\"line\") };
        col().child(line(\"x\").key(\"a\")).children(all.map(line))
    }");
    let (a, chain) = keyed(&t, "a");
    let Start::Function { function: Some(f), args, .. } = &chain.start else { panic!("{:?}", chain.start) };
    assert_eq!((args[0].kind.clone(), t.functions[*f].kind, t.functions[*f].passed), (ArgKind::Text("x".into()), Kind::Closure, true));
    assert_eq!(t.history(a).chains.len(), 3);
    assert_eq!(keyed(&t, "line").1.function, Some(*f));
}

#[test]
fn a_method_of_the_tree_starts_a_chain() {
    let t = one("impl Card { fn view(&self) -> El { row().key(\"card\") } }\nfn a(c: &Card) -> El { c.inner().view().key(\"a\") }");
    assert_eq!(t.origins(keyed(&t, "a").0).chains, [keyed(&t, "card").0]);
    assert_eq!(t.functions[0].owner.as_deref(), Some("Card"));
}

#[test]
fn what_cannot_be_seen_is_said() {
    let t = one("fn view(e: El) -> El { other::make().child(e.key(\"given\")) }\nfn b(x: Option<El>) { x.map(|e| e.child(el())); }");
    assert_eq!(t.chains[0].start, Start::Unknown);
    assert_eq!(t.find(keyed(&t, "given").0, "role").has, Has::Unknown);
    assert_eq!(t.chains.iter().filter(|c| c.start == Start::Unknown).count(), 2);
}

#[test]
fn a_name_that_is_not_the_library_s_makes_no_chain() {
    let t = one(
        "use db::row;\nfn a() { row().key(\"x\"); let col = |x| x + 1; col(2).key(\"y\"); s.label(\"z\"); }\nfn el() -> u8 { 1 }\nfn b() { el().key(\"w\") }",
    );
    assert!(t.chains.is_empty(), "{:?}", t.chains);
}

#[test]
fn macros_are_read_where_they_hold_expressions() {
    let t = one("fn view() -> El {
        col().children(vec![row().key(\"a\"), if x { row().key(\"b\") } else { el() }]).children(vec![el().key(\"c\"); 3])
    }
    thread_local! { static A: u8 = { row().key(\"d\"); 1 }; }
    odd! { a => row() }
    odd! { a => b }");
    for key in ["a", "b", "c", "d"] {
        keyed(&t, key);
    }
    assert_eq!(t.unread.iter().map(|u| (u.name.as_str(), u.builds)).collect::<Vec<_>>(), [("odd", true), ("odd", false)]);
}

#[test]
fn test_code_is_marked() {
    let t = tree(&[
        ("src/lib.rs", "#[cfg(test)] mod checks;\n#[cfg(not(test))] mod real;\n#[cfg(test)] mod t { fn a() -> El { row().key(\"in\") } }"),
        ("src/checks.rs", "fn a() -> El { row().key(\"file\") }"),
        ("src/real.rs", "fn a() -> El { row().key(\"real\") }\n#[test] fn b() { row().key(\"attr\"); }"),
    ]);
    assert_eq!(["in", "file", "real", "attr"].map(|k| keyed(&t, k).1.test), [true, true, false, true]);
    let of = |path: &str| tree(&[(path, "fn a() -> El { row() }")]).chains[0].test;
    assert_eq!(["tests/ui/a.rs", "app/src/ui/tests.rs", "app/src/latests.rs"].map(of), [true, true, false]);
}

#[test]
fn a_helper_that_calls_itself_ends() {
    let t = one("fn a(n: u8) -> El { if n == 0 { a(n - 1).key(\"x\") } else { b(n) } }\nfn b(n: u8) -> El { a(n) }");
    assert_eq!(t.find(keyed(&t, "x").0, "role").has, Has::Unknown);
    t.elements().for_each(|e| drop(t.history(e)));
}
