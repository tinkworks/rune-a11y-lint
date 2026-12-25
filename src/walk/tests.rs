//! What each way of writing a view gives.

use std::path::PathBuf;

use crate::{ArgKind, Chain, Given, Has, Kind, Names, Returns, Start, Tree, Within, read_files};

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
    assert_eq!(t.elements().collect::<Vec<_>>(), [1], "a caller may go on with the first");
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
        col().child(c.key(\"end\"))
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
    let t = one("fn view() -> El { let mut b = row().key(\"start\"); if x() { b.set_label(\"x\"); } col().child(b.key(\"end\")) }");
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
    assert_eq!(t.elements().count(), 0, "each is returned, and may be gone on with");
}

/// What each function of `files` returns, by its name.
fn returned(files: &[(&str, &str)], name: &str) -> Returns {
    let t = tree(files);
    let mut found = t.functions.iter().filter(|f| f.name == name);
    let first = found.next().unwrap_or_else(|| panic!("no function {name:?}"));
    assert!(found.next().is_none(), "two functions {name:?}");
    first.returns
}

#[test]
fn another_name_of_the_element_s_type_is_followed() {
    for name in ["type Ui = El;", "use rune::El as Ui;", "use rune::{row, El as Ui};", "type Ui = Last; type Last = Mid; type Mid = El;"] {
        let t = one(&format!(
            "{name}
            fn toolbar() -> Ui {{ row().key(\"bar\") }}
            fn maybe() -> Option<Ui> {{ None }}
            fn view(given: Ui) -> El {{ given.key(\"given\"); toolbar().key(\"view\") }}"
        ));
        let returns: Vec<Returns> = t.functions.iter().map(|f| f.returns).collect();
        assert_eq!(returns, [Returns::Element, Returns::Holds, Returns::Element], "{name}");
        assert!(keyed(&t, "bar").1.returned, "{name}");
        assert!(matches!(&keyed(&t, "given").1.start, Start::Element { .. }), "{name}");
        let Start::Function { function: Some(0), .. } = keyed(&t, "view").1.start else { panic!("{name}: a helper starts it") };
    }
    let t = one("type Ui = El; impl Named for Ui { fn named(&self) {} } fn view() -> Ui { Ui::new().key(\"new\") }");
    assert!(t.functions[0].on_element, "it is a method of the element");
    assert!(matches!(&keyed(&t, "new").1.start, Start::Builder { name, .. } if name == "El::new"));
}

#[test]
fn another_name_of_a_type_with_an_element_in_it_is_followed() {
    assert_eq!(returned(&[("src/ui.rs", "type All = Vec<Ui>; type Ui = El; fn f() -> All { all() }")], "f"), Returns::Holds);
}

#[test]
fn another_name_of_the_element_s_type_is_found_in_its_module() {
    for ui in ["pub type Ui = El;", "pub use rune::El as Ui;"] {
        for (lib, uses) in [
            ("", "use crate::ui::Ui; fn f() -> Ui { row() }"),
            ("", "use crate::ui::Ui as View; fn f() -> View { row() }"),
            ("", "use crate::ui; fn f() -> ui::Ui { row() }"),
            ("", "use crate::ui::*; fn f() -> Ui { row() }"),
            ("", "use super::ui::{self as u}; fn f() -> u::Ui { row() }"),
            ("", "use crate::ui::Ui; mod inner { use super::*; fn f() -> Ui { row() } }"),
            ("pub use ui::Ui;", "fn f() -> crate::Ui { row() }"),
            ("pub use ui::*;", "use crate::Ui; fn f() -> Ui { row() }"),
            ("pub mod all { pub use crate::ui; }", "use crate::all::ui::Ui; fn f() -> Ui { row() }"),
        ] {
            let files = [("app/src/lib.rs", lib), ("app/src/ui.rs", ui), ("app/src/list.rs", uses)];
            assert_eq!(returned(&files, "f"), Returns::Element, "{ui} {lib} {uses}");
        }
    }
}

#[test]
fn a_circle_of_globs_hides_no_name_a_later_glob_brings() {
    for globs in ["pub use list::*; pub use ui::*;", "pub use ui::*; pub use list::*;"] {
        let list = "use super::*; fn f() -> Ui { row() }";
        let files = [("app/src/lib.rs", globs), ("app/src/ui.rs", "pub type Ui = El;"), ("app/src/list.rs", list)];
        assert_eq!(returned(&files, "f"), Returns::Element, "{globs}");
    }
}

#[test]
fn a_binary_s_import_from_its_library_hides_no_name() {
    let list = ("app/src/list.rs", "fn f() -> crate::Ui { row() }");
    let ui = ("app/src/ui.rs", "pub type Ui = El;");
    let lib = ("app/src/lib.rs", "pub use ui::Ui;");
    let files = [lib, ("app/src/main.rs", "use app::Ui;"), ui, list];
    assert_eq!(returned(&files, "f"), Returns::Element);
    let files = [lib, ("app/src/main.rs", "struct Ui;"), ui, list];
    assert_eq!(returned(&files, "f"), Returns::Other, "a type of its own disagrees");
    let files = [("app/src/lib.rs", "#[cfg(a)] pub use ui::Ui; #[cfg(b)] pub use other::Ui;"), ui, list];
    assert_eq!(returned(&files, "f"), Returns::Other, "two of one file disagree");
}

#[test]
fn an_impl_for_a_name_in_another_module_is_the_element_s() {
    for (owner, is) in [("ui::Ui", true), ("crate::ui::Ui", true), ("rune::El", true), ("ui::Row", false), ("Ui", false)] {
        let list = format!("use crate::ui; impl Named for {owner} {{ fn named(&self) {{}} }}");
        let t = tree(&[("app/src/ui.rs", "pub type Ui = El; pub struct Row;"), ("app/src/list.rs", &list)]);
        let named = t.functions.iter().find(|f| f.name == "named").expect("the method is read");
        assert_eq!(named.on_element, is, "{owner}");
    }
}

#[test]
fn a_type_of_the_same_name_is_not_the_element_s() {
    for uses in [
        "fn f() -> Ui { ui() }",
        "struct Ui; fn f() -> Ui { ui() }",
        "use crate::ui::*; struct Ui; fn f() -> Ui { ui() }",
        "use other::Ui; fn f() -> Ui { ui() }",
        "mod inner { use rune::El as Ui; } use other::Ui; fn f() -> Ui { ui() }",
        "fn f() -> Ui { type Ui = El; ui() }",
        "#[cfg(a)] type Ui = El; #[cfg(b)] type Ui = u8; fn f() -> Ui { ui() }",
        // Circles end.
        "type Ui = Other; type Other = Ui; fn f() -> Ui { ui() }",
        "use self::a::*; mod a { pub use super::b::*; } mod b { pub use super::a::*; } fn f() -> Ui { ui() }",
        "use a::x as b; use b::x as a; fn f() -> a::Ui { ui() }",
    ] {
        let files = [("app/src/ui.rs", "pub type Ui = El;"), ("app/src/list.rs", uses), ("other/src/list.rs", "type Ui = El;")];
        assert_eq!(returned(&files, "f"), Returns::Other, "{uses}");
    }
    let files = [("src/main.rs", "struct Ui; fn f() -> Ui { ui() }"), ("src/lib.rs", "pub type Ui = El;")];
    assert_eq!(returned(&files, "f"), Returns::Other, "a binary's root isn't the library's");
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

fn unknown(c: &Chain) -> bool {
    matches!(c.start, Start::Unknown { .. })
}

#[test]
fn what_cannot_be_seen_is_said() {
    let t = one("fn view(e: El) -> El { other::make().child(e.key(\"given\")) }\nfn b(x: Option<El>) { x.map(|e| e.child(el())); }");
    assert!(unknown(&t.chains[0]));
    assert_eq!(t.find(keyed(&t, "given").0, "role").has, Has::Unknown);
    assert_eq!(t.chains.iter().filter(|c| unknown(c)).count(), 2);
}

#[test]
fn every_call_on_something_unseen_is_listed() {
    let t = one("fn view(s: &S) -> El {
        other::make(\"made\").gap(1.0).key(\"one\").label(\"A\").role(\"button\").on_press(h).help(\"H\");
        IconButton::new(\"i\", \"New\").label(\"B\").build(k);
        w.map(|e| e.label(\"C\"));
        s.header()?.placeholder(\"D\", c);
        a.label();
    }");
    let all: Vec<_> = t.chains.iter().map(calls).collect();
    let whole = vec!["gap", "key", "label", "role", "on_press", "help"];
    assert_eq!(all, [whole, vec!["label", "build"], vec!["label"], vec!["placeholder"]]);
    assert!(t.chains.iter().all(unknown));
    let Start::Unknown { name: Some(name), args } = &t.chains[1].start else { panic!("{:?}", t.chains[1].start) };
    assert_eq!((name.as_str(), args[1].kind.clone()), ("IconButton::new", ArgKind::Text("New".into())));
}

/// The calls of `tests/fixtures/handlers` with an argument: the method, its last argument, and the function that names.
#[test]
fn a_prefix_lists_calls_and_an_argument_has_the_function_it_names() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/handlers");
    let mut names = Names::default();
    let listed = |names: &Names| crate::read(&root, names).expect("the fixture parses");
    assert!(listed(&names).chains.is_empty(), "no name of these is Rune's by default");

    names.shared_prefixes.insert("on_".into());
    let t = listed(&names);
    assert!(t.chains.iter().all(unknown));
    let seen: Vec<_> = t
        .chains
        .iter()
        .flat_map(|c| &c.calls)
        .map(|c| {
            let arg = c.args.last().expect("one without an argument isn't listed");
            let function = arg.function.map(|f| (t.functions[f].owner.as_deref(), t.functions[f].name.as_str()));
            (c.name.as_str(), t.text(&arg.place), function)
        })
        .collect();
    let expected = [
        ("on_visibility", "save", Some((None, "save"))),
        ("on_visibility", "Self::close", Some((Some("Panel"), "close"))),
        ("on_visibility", "State::drag", Some((Some("State"), "drag"))),
        ("on_visibility", "&state::State::reset", Some((Some("State"), "reset"))),
        ("on_anim_complete", "done", Some((None, "done"))),
        ("on_anim_complete", "|s, cx| s.finish(cx)", None),
        ("on_visibility", "other_crate::save", None),
        ("on_visibility", "hidden", None),
        ("on_visibility", "State::save", None),
    ];
    assert_eq!(seen, expected);
}

#[test]
fn an_argument_names_no_function_that_cannot_be_told() {
    let function = |files: &[(&str, &str)]| {
        let t = tree(files);
        let arg = &keyed(&t, "k").1.calls[1].args[0];
        arg.function.map(|f| t.show(&t.functions[f].place))
    };
    let view = |handler: &str| format!("use crate::ui::save;\nfn view() -> El {{ row().key(\"k\").on_press({handler}) }}");
    // A re-export: only one function of the crate has the name.
    let re_export = ("src/ui.rs", "pub use inner::save;");
    let one = ("src/ui/inner.rs", "pub fn save() {}");
    assert_eq!(function(&[("src/a.rs", &view("save")), re_export, one]), Some("src/ui/inner.rs:1:5".into()));
    assert_eq!(function(&[("src/a.rs", &view("save")), re_export, one, ("src/b.rs", "fn save() {}")]), None, "two share it");
    // An inherent method and a trait's, both of one type.
    let both = ("src/s.rs", "impl S { fn go(&self) {} }\nimpl Go for S { fn go(&self) {} }");
    assert_eq!(function(&[("src/a.rs", &view("S::go")), both]), None);
    assert_eq!(function(&[("src/a.rs", &view("<S as Go>::go")), ("src/s.rs", "trait Go { fn go(&self); }")]), None);
    // A method needs its type before it.
    assert_eq!(function(&[("src/a.rs", &format!("{}\nimpl S {{ fn go(&self) {{}} }}", view("go")))]), None);
}

#[test]
fn a_widget_of_the_tree_is_an_element_once_built() {
    let t = one("impl Switch { fn build(self) -> El { el() } }
        fn view() -> El { let sw = |on| Switch::new(on).label(\"x\").build(); col().child(sw(true).key(\"k\")) }");
    assert!(matches!(keyed(&t, "k").1.start, Start::Function { .. }));
}

#[test]
fn a_builder_s_name_somewhere_else_hides_none() {
    let t = tree(&[
        ("src/fmt.rs", "pub fn text(x: u8) -> String { x.into() }\npub fn col() -> El { row() }"),
        ("src/a.rs", "use rune::*;\nuse crate::prelude::*;\nfn a() -> El { text(\"Hello\") }\nmod inner { fn text() -> u8 { 1 } }"),
        ("src/b.rs", "use crate::fmt::*;\nfn b() { text(1).key(\"b\"); col().key(\"c\"); }"),
    ]);
    assert!(t.chains.iter().any(|c| matches!(&c.start, Start::Builder { name, .. } if name == "text")));
    assert!(unknown(keyed(&t, "b").1), "that one is the String's");
    assert!(matches!(keyed(&t, "c").1.start, Start::Function { .. }));
}

/// What `end` may have had when its variable went through `body`.
fn after(body: &str) -> Has {
    let t = one(&format!("fn view(xs: &[X]) -> El {{ let mut c = row(); {body} col().child(c.key(\"end\")) }}"));
    t.find(keyed(&t, "end").0, "label").has
}

#[test]
fn an_early_way_out_of_a_loop_goes_on_after_it() {
    let named = "c = c.label(\"x\")";
    for body in [
        format!("for x in xs {{ if x.on {{ {named}; break; }} }}"),
        format!("for x in xs {{ if x.on {{ {named}; continue; }} return el(); }}"),
        format!("while a() {{ match x {{ 1 => {{ {named}; break }} _ => {{}} }} }}"),
        format!("loop {{ if a() {{ {named}; break; }} }}"),
        format!("'a: {{ if a() {{ {named}; break 'a; }} b(); }}"),
        format!("'a: for x in xs {{ for y in x {{ if y {{ {named}; continue 'a; }} }} return el(); }}"),
    ] {
        assert_eq!(after(&body), Has::Sometimes, "{body}");
    }
    // The next time round could have it, as far as is looked at.
    assert_eq!(after(&format!("for x in xs {{ if x.on {{ {named}; return c; }} }}")), Has::Unknown);
    assert_eq!(after(&format!("if a() {{ {named}; return c; }}")), Has::Never);
    assert_eq!(after(&format!("if a() {{ b(); }} else {{ {named}; return c; }}")), Has::Never);
    assert_eq!(after(&format!("let f = || {{ loop {{ break; }} }}; {named};")), Has::Always);
}

#[test]
fn a_loop_goes_on_with_what_it_did_before() {
    let t = one("fn view() -> El {
        let mut c = row();
        loop { if a() { return col().child(c.key(\"end\")); } c = c.label(\"x\"); }
    }");
    assert_eq!(t.find(keyed(&t, "end").0, "label").has, Has::Unknown);
}

#[test]
fn what_a_labeled_block_gives_is_followed() {
    let t = one("fn view() -> El { let b = 'a: { if x() { break 'a row().key(\"early\"); } row().key(\"late\") }; b.key(\"end\") }");
    assert_eq!(t.origins(keyed(&t, "end").0).chains, [keyed(&t, "early").0, keyed(&t, "late").0]);
}

#[test]
fn what_is_handed_on_is_not_known_whole() {
    for body in [
        "named(row().key(\"k\"), 1)",
        "let (a, b) = (row().key(\"k\"), 1); a",
        "col().children(on.then(|| row().key(\"k\")).map(|b| b.label(\"x\")))",
        "let all = vec![row().key(\"k\")]; name(&mut all); col().children(all)",
        "let all = vec![row().key(\"k\")]; for b in all { c = c.child(b.label(\"x\")); } col().children(all)",
        "let all = vec![row().key(\"k\")]; col()",
        "let mut b = row().key(\"k\"); name(&mut b); col().child(b)",
        "auto_grow(row().key(\"k\"), 1, 2).label(\"x\")",
        "let s = S { b: row().key(\"k\") }; s.b",
        "Dialog::new().label(\"x\").first(row().key(\"k\"))",
    ] {
        let t = one(&format!("fn view(on: bool) -> El {{ {body} }}"));
        let (id, chain) = keyed(&t, "k");
        assert!(chain.handed_on && !t.elements().any(|e| e == id), "{body}");
        assert!(!t.history(id).complete && t.find(id, "label").has == Has::Unknown, "{body}");
    }
}

/// The chains of `view`, which gives `row().key("k")` to the function `ring` with this signature and body.
fn given_to(ring: &str) -> Tree {
    one(&format!("fn ring{ring}\nfn view() -> El {{ col().child(ring(row().key(\"k\"), 1).key(\"after\")) }}"))
}

#[test]
fn a_helper_that_only_adds_calls_goes_on_with_what_it_is_given() {
    for (ring, label) in [
        ("(e: El, n: u8) -> El { e }", Has::Never),
        ("(e: Ui, n: u8) -> Ui { e.label(\"x\") }\ntype Ui = El;", Has::Always),
        ("(e: El, n: u8) -> El { e.px(n).label(\"x\") }", Has::Always),
        ("(mut e: El, n: u8) -> El { let w = n + 1; e = e.label(\"x\"); let b = e.px(w); b }", Has::Always),
        ("(e: El, n: u8) -> El { if n > 1 { e.label(\"x\") } else { e } }", Has::Sometimes),
        ("(e: El, n: u8) -> El { if n > 1 { e.label(\"x\") } else { e.label(\"y\") } }", Has::Always),
        ("(e: El, n: u8) -> El { if n > 1 { return e.px(1.0); } e.label(\"x\") }", Has::Sometimes),
        ("(mut e: El, n: u8) -> El { if n > 1 { e = e.label(\"x\"); } e.px(1.0) }", Has::Sometimes),
        ("(e: El, n: Option<u8>) -> El { let Some(n) = n else { return e }; e.label(n) }", Has::Sometimes),
        (
            "(e: El, n: u8) -> El { match n { 1 => e.label(\"x\"), n if n > 3 => { e.label(\"y\") } _ => e.px(1.0).label(\"z\") } }",
            Has::Always,
        ),
    ] {
        let t = given_to(ring);
        let ((given, k), (call, after)) = (keyed(&t, "k"), keyed(&t, "after"));
        assert_eq!((after.given.as_ref().map(|g| (g.chains.as_slice(), g.complete))), Some(([given].as_slice(), true)), "{ring}");
        assert!(!k.handed_on && !k.used && t.elements().any(|e| e == call) && t.history(call).complete, "{ring}");
        assert_eq!((t.find(call, "label").has, t.find(call, "role").has), (label, Has::Never), "{ring}");
    }
}

#[test]
fn a_helper_that_does_more_is_handed_the_element() {
    for ring in [
        "(e: El, n: u8) -> El { row().child(e) }",
        "(e: El, n: u8) -> El { keep(e.clone()); e }",
        "(e: El, n: u8) -> El { e.clone() }",
        "(e: El, n: u8) -> El { log!(e); e }",
        "(e: El, n: u8) -> El { println!(\"{e:?}\"); e }",
        "(e: El, n: u8) -> El { if n > 1 { return row(); } e }",
        "(e: El, n: u8) -> El { if n > 1 { e } else { row() } }",
        "(e: El, n: u8) -> El { let e = row(); e }",
        "(e: El, n: Option<El>) -> El { match n { Some(e) => e, None => e } }",
        "(e: El, n: u8) -> El { let f = || e.label(\"x\"); f() }",
        "(e: El, n: u8) -> El { for _ in 0..n { e = e.label(\"x\"); } e }",
        "(e: El, n: u8) -> El { e.set_label(\"x\"); e }",
        "(e: El, n: u8) -> El { e.child(S { e }.b) }",
        "(e: El, n: u8) -> El { named(e) }",
        "(e: &mut El, n: u8) -> &mut El { e.label(\"x\") }",
        "(e: El, n: u8) -> Option<El> { Some(e) }",
        "(n: u8, e: El) -> El { e }",
    ] {
        let t = given_to(ring);
        let (_, k) = keyed(&t, "k");
        assert!(k.handed_on, "{ring}");
    }
}

#[test]
fn what_is_lent_to_a_helper_is_handed_on() {
    let t = one("type Lent<'a> = &'a mut El;
    fn ring(e: Lent) -> Lent { e.label(\"x\") }
    fn view() -> El { let mut b = row().key(\"k\"); ring(&mut b); col().child(b) }");
    assert!(keyed(&t, "k").1.handed_on);
}

#[test]
fn each_call_to_a_helper_is_about_its_own_element() {
    let t = one("impl Theme { fn ring(&self, n: u8, e: El) -> El { e.px(n) } }
    fn view(s: &S) -> El {
        let mut b = row().key(\"b\");
        if s.on { b = s.theme.ring(1, b); }
        col().child(b.key(\"end\")).child(s.theme.ring(2, col().role(\"tab\")).key(\"tab\"))
    }");
    let (end, tab) = (keyed(&t, "end").0, keyed(&t, "tab").0);
    assert_eq!((t.find(end, "role").has, t.find(tab, "role").has), (Has::Never, Has::Always));
    assert_eq!((t.find(end, "px").has, t.find(tab, "px").has), (Has::Sometimes, Has::Always));
    assert_eq!(t.calls(tab).map(|c| c.name.as_str()).collect::<Vec<_>>(), ["px", "key"], "the helper's calls run first");
    assert!(t.history(end).complete && !keyed(&t, "b").1.handed_on);
}

#[test]
fn a_child_is_known_whole_however_it_is_given() {
    for child in [
        "child(row().key(\"k\"))",
        "child(if on { row().key(\"k\") } else { el() })",
        "child({ let b = row().key(\"k\"); b })",
        "children(on.then(|| row().key(\"k\")))",
        "children(xs.iter().filter(|x| x.on).map(|x| match x { _ => row().key(\"k\") }).rev().collect::<Vec<_>>())",
        "children(vec![el(), row().key(\"k\")].into_iter().chain([el()]))",
        "child(el()).children({ let mut all: Vec<El> = Vec::new(); if on { all.push(row().key(\"k\")); } let c = col().children(all); c })",
        "children([Some(row().key(\"k\"))].into_iter().flatten())",
    ] {
        let t = one(&format!("fn view(on: bool) -> El {{ col().{child} }}"));
        let (id, chain) = keyed(&t, "k");
        assert!(chain.used && t.elements().any(|e| e == id) && t.history(id).complete, "{child}");
    }
}

/// A hook as its struct, its field, the source of its value, what that is and the function's name.
type Seen<'t> = (Option<&'t str>, &'t str, &'t str, Given, Option<&'t str>);

/// [`Tree::hooks`], then [`Tree::other_hooks`].
fn hooks(t: &Tree) -> (Vec<Seen<'_>>, Vec<Seen<'_>>) {
    (seen(t, &t.hooks), seen(t, &t.other_hooks))
}

fn seen<'t>(t: &'t Tree, all: &'t [crate::Hook]) -> Vec<Seen<'t>> {
    let name = |f: Option<usize>| f.map(|f| t.functions[f].name.as_str());
    all.iter().map(|h| (h.owner.as_deref(), h.field.as_str(), t.text(&h.place), h.given, name(h.function))).collect()
}

#[test]
fn a_struct_s_field_says_what_it_runs() {
    let t = tree(&[
        ("src/lib.rs", "fn main() { let every = |s| s.go(); let made = make(); App::new(AppSpec { poll: Some(poll), tick: every, key: on.then_some(keys::press as K), size: Some(1), name, other: made, none: None, pair: (1, 2), ..x });
            spec.poll = Some(|s, _, _| s.go()); spec.0 = Box::new(&*f()); }\nfn poll(s: &mut S) -> bool { true }"),
        ("src/keys.rs", "pub fn press() {}"),
    ]);
    let of = Some("AppSpec");
    let expected = [
        (of, "poll", "poll", Given::Function, Some("poll")),
        (of, "tick", "every", Given::Function, Some("every")),
        (of, "key", "keys::press", Given::Function, Some("press")),
        (None, "poll", "|s, _, _| s.go()", Given::Closure, None),
    ];
    let others = [
        (of, "size", "1", Given::NoFunction, None),
        (of, "name", "name", Given::OutOfSight, None),
        (of, "other", "made", Given::OutOfSight, None),
        (of, "none", "None", Given::NoFunction, None),
        (of, "pair", "(1, 2)", Given::NoFunction, None),
        (None, "0", "*f()", Given::OutOfSight, None),
    ];
    assert_eq!(hooks(&t), (expected.to_vec(), others.to_vec()));
}

/// `poll` here is the parameter, not the function of that name. An array and a struct aren't functions, a macro may give one.
#[test]
fn a_name_in_sight_hides_a_function_of_the_tree() {
    let t = one(concat!(
        "fn poll() {}\n",
        "fn f(poll: P) { S { a: poll, b: [poll], c: 0..1, d: T { e: hook!(poll) } }; }\n",
        "#[test] fn t() { S { a: poll, b: other::poll }; }\n",
    ));
    let (s, no, out) = (Some("S"), Given::NoFunction, Given::OutOfSight);
    let others = [
        (s, "a", "poll", out, None),
        (s, "b", "[poll]", no, None),
        (s, "c", "0..1", no, None),
        (s, "d", "T { e: hook!(poll) }", no, None),
        (Some("T"), "e", "hook!(poll)", out, None),
        (s, "b", "other::poll", out, None),
    ];
    assert_eq!(hooks(&t), (vec![(s, "a", "poll", Given::Function, Some("poll"))], others.to_vec()));
    assert!(t.hooks[0].test);
    assert_eq!(t.other_hooks.iter().map(|h| h.test).collect::<Vec<_>>(), [false, false, false, false, false, true]);
}

/// The cases of tinkworks/rune-a11y-lint#20, which were left out without a trace.
#[test]
fn a_field_given_a_function_out_of_sight_is_a_hook() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/hooks");
    let t = crate::read(&root, &Names::default()).expect("the fixture parses");
    let of = Some("AppSpec");
    let expected = [(of, "poll", "|s, _, _| s.step()", Given::Closure, None), (of, "on_key", "on_key", Given::Function, Some("on_key"))];
    let others = [
        // A function of another crate.
        (of, "poll", "other_crate::poll", Given::OutOfSight, None),
        // A name that two functions of the tree share.
        (of, "poll", "poll", Given::OutOfSight, None),
        // An expression.
        (of, "poll", "spec::make_poll()", Given::OutOfSight, None),
        (of, "title", "\"Hooks\"", Given::NoFunction, None),
    ];
    assert_eq!(hooks(&t), (expected.to_vec(), others.to_vec()));
    let lines = |all: &[crate::Hook]| -> Vec<_> {
        all.iter().map(|h| (t.files[h.place.file].path.ends_with("src/lib.rs"), h.place.line)).collect()
    };
    assert_eq!(lines(&t.hooks), [(true, 26), (true, 26)]);
    assert_eq!(lines(&t.other_hooks), [(true, 23), (true, 24), (true, 25), (true, 26)]);
}

/// The cases of tinkworks/rune-a11y-lint#22.
fn unseen() -> Tree {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/unseen");
    crate::read(&root, &Names::default()).expect("the fixture parses")
}

#[test]
fn a_call_whose_function_is_out_of_sight_is_listed() {
    let t = unseen();
    // The chain, call and argument that each is written in.
    let seen: Vec<_> = t
        .unseen_calls
        .iter()
        .map(|c| {
            let of = c.function.map(|f| t.functions[f].name.as_str());
            (t.text(&c.place), c.name.as_deref(), of, c.parent.map(|p| (p.chain, p.call, p.arg)), c.test)
        })
        .collect();
    let list = Some("list");
    let expected = [
        ("(s.make)()", None, list, Some((1, Some(0), 0)), false),
        ("make()", Some("make"), list, Some((1, Some(1), 0)), false),
        ("given(1)", Some("given"), list, None, false),
        ("given(2)", Some("given"), Some("in_a_test"), None, true),
    ];
    assert_eq!(seen, expected);
    // One that begins a chain is that chain's start, and isn't listed twice.
    let (_, c) = keyed(&t, "made");
    assert!(unknown(c), "{c:?}");
}

#[test]
fn a_call_in_a_call_out_of_sight_is_listed_too() {
    let t = one("fn view(f: F) -> El { (f(1))(f(2)).key(\"a\"); (|| 1)(); row() }");
    assert_eq!(t.unseen_calls.iter().map(|c| t.text(&c.place)).collect::<Vec<_>>(), ["f(1)", "f(2)", "(|| 1)()"]);
}

#[test]
fn a_struct_s_base_is_said() {
    let t = unseen();
    let seen: Vec<_> = t
        .based
        .iter()
        .map(|b| (b.owner.as_deref(), b.place.line, t.text(&b.base), b.fields.iter().map(String::as_str).collect::<Vec<_>>(), b.test))
        .collect();
    let of = Some("AppSpec");
    let expected = [
        (of, 23, "AppSpec::default()", vec!["title"], false),
        (of, 24, "base", vec!["title", "poll"], false),
        (Some("Pair"), 31, "pair()", vec!["0"], true),
    ];
    assert_eq!(seen, expected);
    assert!(t.text(&t.based[1].place).starts_with("AppSpec {") && t.text(&t.based[1].place).ends_with("..base }"));
}

#[test]
fn a_string_that_only_decides_is_no_text() {
    let t = one(
        "fn view() -> El { row().label(if kind == \"a\" { \"Less\" } else { match k(\"b\") { \"c\" => \"More\", _ => \"None\" } }).fill(x != \"d\") }",
    );
    let strings = |call: usize| -> Vec<_> { t.chains[0].calls[call].args[0].strings.iter().map(|s| s.value.as_str()).collect() };
    assert_eq!((strings(0), strings(1)), (vec!["Less", "More", "None"], vec![]));
}

/// What the first argument of the last call names, in the chain with `.key(key)`.
fn named(t: &Tree, key: &str) -> Vec<String> {
    let (_, c) = keyed(t, key);
    let arg = &c.calls.last().expect("it has the key").args[0];
    assert!(arg.strings.is_empty(), "what is written somewhere else isn't in the argument");
    arg.named.iter().map(|s| s.value.clone()).collect()
}

/// What `.label(t)` names after `body`, in a function with the parameters `open: bool` and `given: &str`.
fn label_after(body: &str) -> Vec<String> {
    let text = format!("const SAVE: &str = \"Save\";\nfn view(open: bool, given: &str) -> El {{ {body}\nrow().key(\"k\").label(t) }}");
    named(&one(&text), "k")
}

#[test]
fn an_argument_gives_the_text_of_the_name_it_is() {
    let t = one(
        "const SAVE: &str = \"Save\";\n\nfn view() -> El {\n    let held = \"Held\";\n    row().child(text(SAVE)).child(text(held)).label(&SAVE)\n}",
    );
    let args = t.chains.iter().filter_map(|c| if let Start::Builder { args, .. } = &c.start { args.first() } else { None });
    let seen: Vec<_> = args.chain(&t.chains[0].calls[2].args).map(|a| (&a.kind, a.strings.len(), a.named.as_slice())).collect();
    let [(save, 0, [a]), (held, 0, [b]), (_, 0, [c])] = seen.as_slice() else { panic!("{seen:?}") };
    assert_eq!((*save, *held), (&ArgKind::Name("SAVE".into()), &ArgKind::Name("held".into())));
    assert_eq!((a.value.as_str(), t.show(&a.place), t.text(&a.place)), ("Save", "src/ui.rs:1:20".into(), "\"Save\""));
    assert_eq!((b.value.as_str(), t.show(&b.place), t.text(&b.place)), ("Held", "src/ui.rs:4:16".into(), "\"Held\""));
    assert_eq!(a, c);
}

#[test]
fn a_variable_gives_every_text_it_may_hold() {
    for (body, expected) in [
        ("let t = if open { \"Less\" } else { \"More\" };", vec!["Less", "More"]),
        ("let t = match given { \"a\" => \"A\", _ => { let b = \"B\"; b } };", vec!["A", "B"]),
        ("let t; if open { t = \"Less\"; } else { t = \"More\"; }", vec!["Less", "More"]),
        ("let mut t = \"Less\"; if open { t = \"More\"; }", vec!["Less", "More"]),
        ("let mut t = \"Less\"; t = \"More\";", vec!["More"]),
        ("let t = if open { \"Less\" } else { return row() };", vec!["Less"]),
        ("let a = SAVE; let t: &str = a;", vec!["Save"]),
        ("let t = String::from(\"Less\");", vec!["Less"]),
        ("let t = \"Less\".to_string();", vec!["Less"]),
        ("let t = find(given).unwrap_or(\"None\");", vec!["None"]),
        ("let t = if open { \"Less\" } else { more() };", vec!["Less"]),
        ("let t = \"Less\"; let s = format!(\"{t}\", t = SAVE);", vec!["Less"]),
        ("let t = \"Less\"; { let t = \"More\"; }", vec!["Less"]),
    ] {
        assert_eq!(label_after(body), expected, "{body}");
    }
    let t = one("fn view(n: usize) -> El { let t = format!(\"{n} left\"); row().key(\"k\").label(t) }");
    let text = &t.chains[0].calls[1].args[0].named[0];
    assert_eq!((text.value.as_str(), text.in_macro.as_deref()), ("{n} left", Some("format")));
}

#[test]
fn a_name_that_cannot_be_told_gives_no_text() {
    for body in [
        "let t = given;",
        "let t = \"Less\"; let t = given;",
        "let SAVE = given; let t = SAVE;",
        // What a function makes of it isn't known.
        "let t = tr(\"less\");",
        "let t = \"Less\".len();",
        // Changed in place.
        "let mut t = String::from(\"Less\"); t.push_str(given);",
        "let mut t = String::from(\"Less\"); t += given;",
        "let mut t = String::from(\"Less\"); fill(&mut t);",
        "let mut t = String::new(); t = \"Less\".into(); write!(t, \"{given}\");",
        "let mut t = \"Less\"; (t, _) = given.split_at(1);",
    ] {
        assert!(label_after(body).is_empty(), "{body}");
    }
    let t = one("fn view() -> El { let mut t = \"a\"; for x in all { row().key(\"k\").label(t); t = x; } row() }");
    assert!(named(&t, "k").is_empty(), "the time before may have left something else in it");
}

#[test]
fn a_constant_is_found_by_its_path() {
    let t = tree(&[
        (
            "src/labels.rs",
            "pub const SAVE: &str = \"Save\";\npub static OPEN: &str = &SAVE;\npub const A: &str = B;\npub const B: &str = A;",
        ),
        ("src/other.rs", "pub const SAVE: &str = \"Other\";\npub static mut NOW: &str = \"Now\";"),
        (
            "src/ui.rs",
            "use crate::labels::{self, OPEN, SAVE as KEEP};
            use crate::labels::A;
            #[cfg(unix)] const TWICE: &str = \"One\";
            #[cfg(windows)] const TWICE: &str = \"Two\";
            const HERE: &str = \"Here\";
            struct Bar;
            impl Bar {
                const NAME: &'static str = \"Bar\";
                fn view() -> El {
                    const HERE: &str = \"Inside\";
                    col()
                        .child(row().key(\"module\").label(labels::SAVE))
                        .child(row().key(\"renamed\").label(KEEP))
                        .child(row().key(\"through\").label(OPEN))
                        .child(row().key(\"owned\").label(Self::NAME))
                        .child(row().key(\"typed\").label(Bar::NAME))
                        .child(row().key(\"inside\").label(HERE))
                        .child(row().key(\"circle\").label(A))
                        .child(row().key(\"twice\").label(TWICE))
                        .child(row().key(\"changes\").label(crate::other::NOW))
                        .child(row().key(\"trait\").label(<Bar as Named>::NAME))
                        .child(row().key(\"nowhere\").label(SAVE))
                }
            }
            fn after() -> El { row().key(\"outside\").label(HERE) }",
        ),
    ]);
    for (key, text) in [
        ("module", "Save"),
        ("renamed", "Save"),
        ("through", "Save"),
        ("owned", "Bar"),
        ("typed", "Bar"),
        ("inside", "Inside"),
        ("outside", "Here"),
    ] {
        assert_eq!(named(&t, key), [text], "{key}");
    }
    for key in ["circle", "twice", "changes", "trait", "nowhere"] {
        assert!(named(&t, key).is_empty(), "{key}");
    }
}

/// Each path says where its constant is, and none is there: the only one of that name in sight is another.
#[test]
fn a_constant_out_of_sight_gives_no_text_of_another() {
    let t = tree(&[
        (
            "src/list.rs",
            "const TITLE: &str = \"List\";\nconst NAME: &str = \"Free\";\nconst NOW: &str = \"Then\";\nconst ALL: &str = \"All\";",
        ),
        ("src/bar.rs", "pub struct Bar;\nimpl Named for Bar {}\npub static mut NOW: &str = \"Now\";"),
        (
            "src/detail.rs",
            "use crate::labels::TITLE;
            use crate::bar::Bar;
            use crate::prelude::*;
            const THROUGH: &str = crate::labels::TITLE;
            fn view() -> El {
                col()
                    .child(row().key(\"imported\").label(TITLE))
                    .child(row().key(\"written\").label(crate::labels::TITLE))
                    .child(row().key(\"through\").label(THROUGH))
                    .child(row().key(\"default\").label(Bar::NAME))
                    .child(row().key(\"changes\").label(crate::bar::NOW))
                    .child(row().key(\"glob\").label(ALL))
                    .child(row().key(\"there\").label(crate::list::TITLE))
            }",
        ),
    ]);
    for key in ["imported", "written", "through", "default", "changes", "glob"] {
        assert!(named(&t, key).is_empty(), "{key}");
    }
    assert_eq!(named(&t, "there"), ["List"]);
}

/// The last module of each path is also another's, which has a constant of that name.
#[test]
fn a_constant_is_found_by_its_whole_path() {
    let row = |key: &str, path: &str| format!("fn {key}() -> El {{ row().key(\"{key}\").label({path}) }}\n");
    let title = |text: &str| format!("pub const TITLE: &str = \"{text}\";\n");
    let in_row = [
        row("above", "super::super::TITLE"),
        row("parent", "super::TITLE"),
        row("beyond", "super::super::super::super::TITLE"),
        row("whole", "crate::home::labels::TITLE"),
        row("exported", "crate::settings::labels::TITLE"),
        row("root", "crate::TITLE"),
        row("type_there", "crate::home::labels::Bar::NAME"),
        row("other_type", "crate::settings::labels::Bar::NAME"),
    ]
    .concat();
    let imports = [
        "use shared::labels::TITLE;\n",
        &row("elsewhere", "TITLE"),
        "use crate::home;\nuse home::labels as l;\n",
        &row("twice", "l::TITLE"),
    ]
    .concat();
    let own = [&title("Own"), &row("own", "TITLE"), "mod tests { use super::TITLE; ", &row("inner", "TITLE"), "}"].concat();
    let t = tree(&[
        ("a/src/lib.rs", "pub use labels::TITLE;"),
        ("a/src/ui.rs", &title("App")),
        ("a/src/ui/list.rs", &title("List")),
        ("a/src/ui/list/row.rs", &in_row),
        ("a/src/ui/own.rs", &own),
        ("a/src/imports.rs", &imports),
        ("a/src/home/labels.rs", &(title("Home") + "pub struct Bar;\nimpl Bar { pub const NAME: &str = \"Bar\"; }")),
        ("a/src/settings/labels.rs", "pub use crate::texts::TITLE;"),
        ("b/src/lib.rs", &title("Other crate")),
    ]);
    for (key, text) in [
        ("above", "App"),
        ("parent", "List"),
        ("whole", "Home"),
        ("type_there", "Bar"),
        ("twice", "Home"),
        ("own", "Own"),
        ("inner", "Own"),
    ] {
        assert_eq!(named(&t, key), [text], "{key}");
    }
    for key in ["beyond", "exported", "root", "other_type", "elsewhere"] {
        assert!(named(&t, key).is_empty(), "{key}");
    }
}

#[test]
fn a_block_s_constant_may_name_a_later_one() {
    let body = "const A: &str = B; const B: &str = SAVE; const SAVE: &str = \"Inner\"; let t = A;";
    assert_eq!(label_after(body), ["Inner"]);
    assert!(label_after("const A: &str = SAVE; const SAVE: &str = A; let t = A;").is_empty(), "a circle");
}

#[test]
fn a_string_changed_in_place_gives_no_text_however_it_came() {
    let view = |inputs: &str, body: &str| named(&one(&format!("fn view({inputs}) -> El {{ {body} }}")), "k");
    let ends = "t = \"Less\".into(); t.push_str(more); row().key(\"k\").label(t)";
    for (inputs, body) in [
        ("mut t: String", ends.to_string()),
        ("", format!("let (mut t, n) = both(); {ends}")),
        ("", format!("match both() {{ (mut t, n) => {{ {ends} }} }}")),
        ("", format!("for mut t in all {{ return {{ {ends} }}; }} row()")),
    ] {
        assert!(view(inputs, &body).is_empty(), "{inputs} {body}");
    }
    // Given another text only.
    let ends = "t = \"Less\".into(); row().key(\"k\").label(t)";
    assert_eq!(view("mut t: String", ends), ["Less"]);
    assert_eq!(view("", &format!("let (mut t, n) = both(); {ends}")), ["Less"]);
}

#[test]
fn a_function_in_a_function_sees_the_constants_around_it() {
    let t = one("const S: &str = \"A\";
        fn f(open: bool) -> El {
            const S: &str = \"B\";
            let held = S;
            fn g() -> El { col().child(row().key(\"inner\").label(S)).child(row().key(\"variable\").label(held)) }
            fn h(S: &str) -> El { row().key(\"parameter\").label(S) }
            mod m { fn i() -> El { row().key(\"module\").label(S) } }
            row().key(\"outer\").label(S)
        }
        fn after() -> El { row().key(\"after\").label(S) }");
    for (key, text) in [("inner", "B"), ("outer", "B"), ("after", "A")] {
        assert_eq!(named(&t, key), [text], "{key}");
    }
    for key in ["variable", "parameter", "module"] {
        assert!(named(&t, key).is_empty(), "{key}");
    }
}

#[test]
fn a_variable_keeps_only_so_many_texts() {
    let ifs = (0..300).fold(String::new(), |ifs, i| ifs + &format!("if open {{ t = \"{i}\"; }}\n"));
    assert_eq!(label_after(&format!("let mut t = \"Less\";\n{ifs}")).len(), super::MOST_ORIGINS);
}

/// The work grows with the square of the branches at most: with its cube, this took minutes in a debug build.
#[test]
fn many_branches_on_one_variable_are_no_problem() {
    let body = "if a() { c = c.gap(1.0); }\n".repeat(6_000);
    assert_eq!(after(&body), Has::Unknown, "more ways than are kept");
    assert_eq!(after(&"if a() { c = c.gap(1.0); }\n".repeat(100)), Has::Never);
}

/// Each field of a struct nested in fields is a hook. Reading each value whole to find its place took more than the
/// 30 s that a test is given.
#[test]
fn values_nested_in_fields_are_read_once() {
    let list = format!("[{}]", vec!["1"; 1_000].join(", "));
    let value = format!("{}1{}", format!("S {{ b: {list}, a: ").repeat(300), " }".repeat(300));
    let t = one(&format!("fn main() {{ let s = {value}; }}"));
    assert_eq!((t.hooks.len(), t.other_hooks.len()), (0, 600));
    assert_eq!(t.text(&t.other_hooks[1].place).len(), value.len() - "S { b: , a: ".len() - list.len() - " }".len());
}

#[test]
fn a_name_that_is_not_the_library_s_makes_no_chain() {
    let t = one(
        "use db::row;\nfn a() { row().key(\"x\"); let col = |x| x + 1; col(2).key(\"y\"); s.label(\"z\"); }\nfn el() -> u8 { 1 }\nfn b() { el().key(\"w\") }",
    );
    assert!(t.chains.iter().all(unknown), "{:?}", t.chains);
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

/// A hook's place is found from the ends of its value, without reading all of it: it must be the value's own span.
#[test]
fn the_ends_of_a_value_are_its_span() {
    use syn::spanned::Spanned;
    for written in [
        "poll",
        "::app::poll",
        "<S as T>::poll",
        "Vec::<u8>::new",
        "f()",
        "a::b(1, |x| x)",
        "s.go().then(|| 1)",
        "s.a.0",
        "xs[1]",
        "1 + f(2) * 3",
        "x as fn(u8)",
        "f()?",
        "f().await",
        "a = b",
        "1..",
        "..=2",
        "a..b",
        "\"text\"",
        "S { a: 1, ..s }",
        "::m::S { a: 1 }",
        "[1, 2]",
        "[0; 4]",
        "(1, 2)",
        "(f)",
        "&mut x",
        "!x",
        "-1",
        "{ 1 }",
        "'a: { 1 }",
        "unsafe { f() }",
        "async move { 1 }",
        "format!(\"{x}\")",
        "::std::vec![1]",
        "|s, _, _| s.go()",
        "move |s| s",
        "async |s| s",
        "for<'a> |s: &'a S| s",
        "|| -> u8 { 1 }",
        "if a { 1 } else if b { 2 } else { 3 }",
        "if a { 1 }",
        "match a { _ => 1 }",
        "for x in xs { f(x) }",
        "while a { f() }",
        "'l: loop { break 'l; }",
        "#[allow(unused)] f()",
        "#[allow(unused)] |s| s",
        "return 1",
        "break",
        "break 'a f()",
        "const { 1 }",
        "loop { f() }",
        "x.0",
    ] {
        let e: syn::Expr = syn::parse_str(written).expect("an expression");
        let (start, end) = (super::first(&e).byte_range().start, super::last(&e).byte_range().end);
        assert_eq!(start..end, e.span().byte_range(), "{written}");
    }
}
