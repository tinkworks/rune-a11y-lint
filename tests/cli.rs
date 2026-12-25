//! Runs the built binary the way CI does.

use std::path::{Path, PathBuf};
use std::process::Command;

use rune_a11y_lint::{Names, Tree, read};

mod scoreboard;
mod stripped;

/// The exit code, standard output and standard error of a run in `tests/fixtures`.
fn run(args: &[&str]) -> (Option<i32>, String, String) {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let out = Command::new(env!("CARGO_BIN_EXE_rune-a11y-lint")).args(args).current_dir(fixtures).output().expect("run rune-a11y-lint");
    let text = |b: Vec<u8>| String::from_utf8(b).expect("UTF-8");
    (out.status.code(), text(out.stdout), text(out.stderr))
}

fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("make a directory");
    dir
}

/// The lines of `out` about `rule`. Fixtures for one rule may have mistakes that others find.
fn of_rule(out: &str, rule: &str) -> String {
    out.split_inclusive('\n').filter(|l| l.contains(&format!(": {rule} (WCAG "))).collect()
}

#[test]
fn prints_its_version() {
    let (code, out, _) = run(&["--version"]);
    assert_eq!((code, out.trim()), (Some(0), concat!("rune-a11y-lint ", env!("CARGO_PKG_VERSION"))));
}

#[test]
fn checking_nothing_is_not_a_pass() {
    assert_eq!(run(&[]).0, Some(2), "no root");
    let (code, _, err) = run(&["no-such-directory"]);
    assert!(code == Some(2) && err.contains("no-such-directory: ") && err.contains("nothing was checked"), "{err}");

    let empty = scratch("empty");
    let root = empty.to_str().expect("UTF-8");
    let (code, _, err) = run(&[root]);
    assert!(code == Some(2) && err.contains("no .rs file"), "{err}");

    std::fs::write(empty.join("lib.rs"), "fn main() {}").expect("write a file");
    let (code, _, err) = run(&[root]);
    assert!(code == Some(2) && err.contains("no view in 1 files"), "{err}");

    std::fs::write(empty.join("tests.rs"), "fn view() -> El { row().role(\"button\") }").expect("write a file");
    let (code, _, err) = run(&[root]);
    assert!(code == Some(2) && err.contains("no view in 2 files"), "only a test's view: {err}");
    assert_eq!(run(&[root, "--chains"]).0, Some(0));
}

#[test]
fn a_file_that_does_not_parse_is_named() {
    let (code, out, err) = run(&["broken"]);
    assert_eq!((code, out.as_str()), (Some(2), ""));
    assert!(err.starts_with("broken/src/lib.rs:") && err.contains("nothing was checked"), "{err}");

    let dir = scratch("bytes");
    std::fs::write(dir.join("a.rs"), b"fn a() {}\xff").expect("write a file");
    std::fs::write(dir.join("b.rs"), "fn b(").expect("write a file");
    let (code, _, err) = run(&[dir.to_str().expect("UTF-8")]);
    assert_eq!(code, Some(2));
    assert!(err.contains("a.rs: isn't UTF-8 text"), "{err}");
}

#[test]
fn every_chain_is_listed_once() {
    let (code, out, err) = run(&["app", "--chains"]);
    assert_eq!(code, Some(0));
    assert_eq!(
        out,
        "\
app/src/lib.rs:7:20: view: col .key .child
app/src/lib.rs:10:13: view: text
app/src/lib.rs:13:16: view: <page> .child
app/src/lib.rs:13:27: view: line()
app/src/lib.rs:15:5: view: <page> .children .children
app/src/lib.rs:15:24: view: el
app/src/lib.rs:15:30: view: row .gap
app/src/lib.rs:17:13: view: row .role .child
app/src/lib.rs:19:24: view: text
app/src/surfaces/mod.rs:4:5: line: row .key .role .focusable .child .on_press
app/src/surfaces/mod.rs:4:60: line: text
"
    );
    assert_eq!(err, "11 chains in 2 files, 0 with a start out of sight; 0 other calls out of sight; 0 macros not read\n");
}

#[test]
fn calls_out_of_sight_are_counted() {
    let (code, _, err) = run(&["unseen", "--chains"]);
    assert_eq!(
        (code, err.as_str()),
        (Some(0), "5 chains in 1 files, 1 with a start out of sight; 4 other calls out of sight; 0 macros not read\n")
    );
}

#[test]
fn a_control_without_a_name_is_found() {
    let (code, out, _) = run(&["unnamed"]);
    let out = of_rule(&out, "unnamed-control");
    let shown: Vec<&str> = out.lines().map(|l| l.split(": ").next().unwrap_or(l)).collect();
    let expected = [
        "13:16", "17:16", "18:16", "19:16", "20:16", "22:16", "24:16", "30:16", "31:16", "32:16", "51:17", "51:31", "68:17", "68:40",
        "68:64",
    ]
    .map(|at| format!("unnamed/src/lib.rs:{at}"));
    assert_eq!(shown, expected, "{out}");
    assert!(out.lines().all(|l| l.contains("(WCAG 4.1.2): ")), "{out}");
    assert!(out.lines().filter(|l| l.contains("needs a reason")).count() == 1, "{out}");
    assert_eq!(code, Some(1));
}

#[test]
fn a_control_with_a_name_or_out_of_sight_is_not() {
    let (code, out, err) = run(&["named"]);
    assert_ne!(code, Some(2), "it was checked: {err}");
    assert_eq!(of_rule(&out, "unnamed-control"), "");
}

/// Controls of `tests/fixtures/controls` that aren't found without their names, and why.
const MISSED: &[(&str, &str)] = &[
    ("memo", "a closure given to a function: what that does with the element is out of sight"),
    ("by-name", "a function given by name: its callers are out of sight"),
    ("boxed", "handed to a function that does more than call its methods"),
    ("method", "a trait's method of the tree, which may name it"),
    ("given", "holds something out of sight, which may be a text"),
    ("returned", "nothing in the tree calls the function, so a caller elsewhere may name it"),
];

/// A rule that is silent everywhere passes every other test of named controls.
#[test]
fn a_control_is_found_once_its_name_is_gone() {
    let (code, out, err) = run(&["controls"]);
    assert_ne!(code, Some(2), "it was checked: {err}");
    assert_eq!(of_rule(&out, "unnamed-control"), "", "each has a name");
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/controls");
    let answer = stripped::check(&read(&root, &Names::default()).expect("the fixture parses"));
    let mut missed: Vec<&str> = answer.missed.iter().map(|m| m.key.as_deref().unwrap_or("no key")).collect();
    let mut expected: Vec<&str> = MISSED.iter().map(|(key, _)| *key).collect();
    missed.sort_unstable();
    expected.sort_unstable();
    assert_eq!(missed, expected, "{:?}", answer.missed.iter().map(|m| &m.shown).collect::<Vec<_>>());
    assert_eq!((answer.controls, answer.findings), (36, 30));
}

/// Each rule, and where its failing fixture has a mistake: the line and column, and the WCAG criterion.
const RULES: &[(&str, &[(&str, &str)])] = &[
    ("decoration-not-hidden", &[("9:28", "1.1.1"), ("10:16", "1.1.1"), ("11:16", "1.1.1")]),
    (
        "focus-role-mismatch",
        &[("10:16", "2.1.1"), ("11:16", "2.1.1"), ("12:16", "2.1.1"), ("14:16", "4.1.2"), ("15:16", "4.1.2"), ("17:16", "2.1.1")],
    ),
    ("heading-without-level", &[("9:16", "1.3.1"), ("10:16", "1.3.1")]),
    ("missing-glyph", &[("5:21", "1.1.1"), ("6:45", "1.1.1"), ("7:29", "1.1.1")]),
    ("unnamed-control", &[("5:16", "4.1.2"), ("6:16", "4.1.2")]),
    ("unnamed-image", &[("9:16", "1.1.1"), ("11:16", "1.1.1"), ("12:16", "1.1.1"), ("14:16", "1.1.1"), ("15:16", "1.1.1")]),
];

#[test]
fn each_rule_finds_its_mistakes_and_nothing_else() {
    for (rule, places) in RULES {
        let fails = format!("rules/{rule}/fails.rs");
        let (code, out, _) = run(&[&fails]);
        let expected: Vec<String> = places.iter().map(|(at, wcag)| format!("{fails}:{at}: {rule} (WCAG {wcag})")).collect();
        let shown: Vec<&str> = out.lines().map(|l| l.split_once("): ").map_or(l, |(start, _)| start)).collect();
        let shown: Vec<String> = shown.iter().map(|l| format!("{l})")).collect();
        assert_eq!((code, shown), (Some(1), expected), "{out}");

        let (code, out, _) = run(&[&format!("rules/{rule}/passes.rs")]);
        assert_eq!((code, out.as_str()), (Some(0), ""), "{rule}");
    }
}

/// A pardon works for the rule it names, and only with a reason.
#[test]
fn a_pardon_without_a_reason_is_a_finding() {
    let dir = scratch("pardon");
    let file = dir.join("a.rs");
    let check = |text: &str| {
        std::fs::write(&file, text).expect("write a file");
        let (code, out, _) = run(&[file.to_str().expect("UTF-8")]);
        let found: Vec<String> = out.lines().map(|l| l.rsplit_once("a.rs:").map_or(l, |(_, l)| l).to_string()).collect();
        (code, found)
    };
    let view = |mark: &str, element: &str| format!("fn view() -> El {{\n    col()\n        {mark}\n        .child({element})\n}}\n");
    let image = "canvas(shape())";
    let needs =
        |at: &str| format!("{at}: unnamed-image (WCAG 1.1.1): `a11y-ok(unnamed-image)` needs a reason: `// a11y-ok(unnamed-image): why`");

    assert_eq!(check(&view("// a11y-ok(unnamed-image): it decorates", image)), (Some(0), vec![]));
    // Reported once, where the mistake is; and at the comment when there is no mistake.
    for mark in ["// a11y-ok(unnamed-image)", "// a11y-ok(unnamed-image):", "// a11y-ok(unnamed-image): "] {
        assert_eq!(check(&view(mark, image)), (Some(1), vec![needs("4:16")]), "{mark:?}");
        assert_eq!(check(&view(mark, "text(\"é\")")), (Some(1), vec![needs("3:9")]), "{mark:?}");
    }
    let (code, found) = check(&view("// a11y-ok(missing-glyph): another rule", image));
    assert!(code == Some(1) && found.len() == 1 && !found[0].contains("reason"), "{found:?}");
    // Words about a mark aren't one, and tests aren't checked.
    assert_eq!(check(&view("// Write a11y-ok(unnamed-image) here", "el()")), (Some(0), vec![]));
    let test =
        format!("fn view() -> El {{ col().child(el()) }}\n#[cfg(test)]\nmod tests {{\n{}}}\n", view("// a11y-ok(unnamed-image)", image));
    assert_eq!(check(&test), (Some(0), vec![]));
}

/// An app with a font of its own may have any glyph in it, and one that asks for the web's focus reaches what is pressed.
#[test]
fn what_an_app_sets_for_all_its_views_counts() {
    let dir = scratch("app-wide");
    let root = dir.to_str().expect("UTF-8");
    let view = "fn view() -> El { col().child(text(\"\\u{f013}\")).child(el().role(\"switch\").label(\"On\").on_press(go)) }";
    std::fs::write(dir.join("a.rs"), view).expect("write a file");
    let rules = |out: &str| out.lines().filter_map(|l| l.split(": ").nth(1)).map(String::from).collect::<Vec<_>>();
    assert_eq!(rules(&run(&[root]).1), ["missing-glyph (WCAG 1.1.1)", "focus-role-mismatch (WCAG 2.1.1)"]);
    std::fs::write(dir.join("b.rs"), "const ICONS: &[u8] = include_bytes!(\"icons.ttf\");").expect("write a file");
    assert_eq!(rules(&run(&[root]).1), ["focus-role-mismatch (WCAG 2.1.1)"]);
    std::fs::write(dir.join("c.rs"), "fn start(cx: &mut Cx<State>) { cx.web_focus(); }").expect("write a file");
    let (code, out, _) = run(&[root]);
    assert_eq!((code, out.as_str()), (Some(0), ""));
}

/// The place and the rule of each line of `out`, without the file.
fn found(out: &str) -> Vec<String> {
    let short = |l: &str| l.split_once(".rs:").and_then(|(_, l)| l.split_once(" (WCAG")).map(|(l, _)| l.to_string());
    out.lines().map(|l| short(l).unwrap_or_else(|| l.to_string())).collect()
}

#[test]
fn a_config_says_what_the_apps_own_names_stand_for() {
    let with = |file: &str| run(&[file, "--config", "config/a11y.toml"]);
    let (code, out, err) = with("config/views.rs");
    assert_eq!((code, out.as_str()), (Some(0), ""), "{err}");
    let (code, out, _) = run(&["config/views.rs"]);
    assert_eq!(code, Some(1), "{out}");

    // It isn't silence: what the names stand for is judged.
    let (code, out, _) = with("config/mistakes.rs");
    let expected = ["11:15: unnamed-control", "13:15: unnamed-control", "14:15: focus-role-mismatch", "15:15: heading-without-level"];
    assert_eq!((code, found(&out)), (Some(1), expected.map(String::from).to_vec()));
    assert_eq!(run(&["config/mistakes.rs"]).1, "", "without the config none of them shows");
}

#[test]
fn a_config_that_cannot_be_used_is_no_answer() {
    let file = scratch("bad-config").join("a11y.toml");
    let config = file.to_str().expect("UTF-8");
    let (code, _, err) = run(&["app", "--config", config]);
    assert!(code == Some(2) && err.contains("a11y.toml: ") && err.contains("nothing was checked"), "{err}");
    std::fs::write(&file, "[methods]\nlabl = [\"named\"]\n").expect("write a file");
    let (code, out, err) = run(&["app", "--config", config]);
    assert_eq!((code, out.as_str()), (Some(2), ""));
    assert!(err.contains("a11y.toml:2: no rule reads a method `labl`"), "{err}");
}

/// A git repository of a test's own.
struct Repo(PathBuf);

impl Repo {
    fn new(name: &str) -> Repo {
        let repo = Repo(scratch(name));
        repo.git(&["init", "--quiet", "--initial-branch=main"]);
        repo
    }

    fn git(&self, args: &[&str]) {
        let mut git = Command::new("git");
        // Nothing of the host's: no config, hooks or signing.
        git.env("GIT_CONFIG_GLOBAL", "/dev/null").env("GIT_CONFIG_NOSYSTEM", "1");
        git.args(["-c", "user.name=test", "-c", "user.email=test@example.com"]).args(args).current_dir(&self.0);
        let out = git.output().expect("run git");
        assert!(out.status.success(), "{args:?}: {}", String::from_utf8_lossy(&out.stderr));
    }

    fn write(&self, path: &str, text: &str) {
        let path = self.0.join(path);
        std::fs::create_dir_all(path.parent().expect("a parent")).expect("make a directory");
        std::fs::write(path, text).expect("write a file");
    }

    fn commit(&self) {
        self.git(&["add", "--all"]);
        self.git(&["commit", "--quiet", "--message=a change"]);
    }

    fn check(&self, base: &str) -> (Option<i32>, Vec<String>, String) {
        self.check_at("app", base)
    }

    fn check_at(&self, root: &str, base: &str) -> (Option<i32>, Vec<String>, String) {
        let (code, out, err) = run(&[self.0.join(root).to_str().expect("UTF-8"), "--base", base]);
        (code, found(&out), err)
    }
}

const OLD: &str = "fn view() -> El {\n    col()\n        .child(canvas(old()))\n}\n";
const NEW: &str = "fn view() -> El {\n    col()\n        .child(canvas(old()))\n        .child(canvas(new()))\n}\n";

#[test]
fn a_base_reports_only_what_the_change_adds() {
    let repo = Repo::new("base");
    repo.write("app/src/ui.rs", OLD);
    // Were it read, the check would have no answer.
    repo.write("app/src/untouched.rs", "fn broken(");
    repo.commit();
    repo.write("app/src/ui.rs", NEW);
    repo.commit();
    let (code, out, err) = repo.check("HEAD~1");
    assert_eq!((code, out), (Some(1), vec!["4:16: unnamed-image".to_string()]), "{err}");
    assert!(err.contains("1 findings on lines the change doesn't add"), "{err}");
    let file = repo.check_at("app/src/ui.rs", "HEAD~1");
    assert_eq!((file.0, file.1), (Some(1), vec!["4:16: unnamed-image".to_string()]));

    // What isn't committed counts too, and a file that git doesn't know.
    repo.write("app/src/ui.rs", &NEW.replace("new()", "newer()"));
    repo.write("app/src/more.rs", OLD);
    let (code, out, _) = repo.check("HEAD");
    assert_eq!((code, out), (Some(1), vec!["3:16: unnamed-image".to_string(), "4:16: unnamed-image".to_string()]));
}

/// Lines that only main has are not this branch's.
#[test]
fn a_base_that_moved_on_adds_nothing() {
    let repo = Repo::new("moved-on");
    repo.write("app/src/ui.rs", NEW);
    repo.commit();
    repo.git(&["switch", "--quiet", "--create", "work"]);
    repo.write("app/src/other.rs", "fn other() -> El { col().child(text(\"Hi\")) }\n");
    repo.commit();
    repo.git(&["switch", "--quiet", "main"]);
    repo.write("app/src/ui.rs", OLD);
    repo.commit();
    repo.git(&["switch", "--quiet", "work"]);
    let (code, out, err) = repo.check("main");
    assert_eq!((code, out), (Some(0), vec![]), "{err}");
}

/// rustfmt gives each call its own line, so a mistake may come with a line that isn't its element's first.
#[test]
fn a_call_added_to_an_old_element_counts() {
    let repo = Repo::new("added-call");
    let view = |role: &str| format!("fn view() -> El {{\n    col().child(\n        row()\n            .key(\"a\"){role},\n    )\n}}\n");
    repo.write("app/src/ui.rs", &view(""));
    repo.commit();
    repo.write("app/src/ui.rs", &view("\n            .role(\"heading\")"));
    let (code, out, _) = repo.check("HEAD");
    assert_eq!((code, out), (Some(1), vec!["3:9: heading-without-level".to_string()]));
}

/// A rule judges an element by all it goes on from, so a line added to any part of it counts.
#[test]
fn a_call_added_to_an_earlier_part_of_an_element_counts() {
    let added = "\n        .role(\"heading\")";
    let check = |name: &str, files: &[(&str, &str)]| {
        let repo = Repo::new(name);
        let write = |added: &str| files.iter().for_each(|(path, text)| repo.write(path, &text.replace("ADDED", added)));
        write("");
        repo.commit();
        write(added);
        let (code, out, err) = repo.check("HEAD");
        assert_eq!(code, Some(1), "{name}: {err}");
        out
    };
    let title = "fn title(s: &str) -> El {\n    text(s)ADDED\n}\n";
    let view = "fn view() -> El {\n    col().child(title(\"Runs\"))\n}\n";
    assert_eq!(check("helper", &[("app/src/ui.rs", &format!("{title}{view}"))]), ["6:17: heading-without-level"]);

    let variable = "fn view() -> El {\n    let b = text(\"Runs\")ADDED;\n    let b = b.gap(1.0);\n    col().child(b)\n}\n";
    assert_eq!(check("variable", &[("app/src/ui.rs", variable)]), ["4:13: heading-without-level"]);

    // The finding is where the element begins, and the line in what goes on with it on some way.
    let repo = Repo::new("later");
    let later = |paint: &str| {
        let change = format!("    if on {{\n        b = b\n            .gap(1.0){paint};\n    }}\n");
        format!("fn view(on: bool) -> El {{\n    let mut b = el().key(\"a\");\n{change}    col().child(b)\n}}\n")
    };
    repo.write("app/src/ui.rs", &later(""));
    repo.commit();
    repo.write("app/src/ui.rs", &later("\n            .fill(RED)"));
    let (code, out, err) = repo.check("HEAD");
    assert_eq!((code, out), (Some(1), vec!["2:17: decoration-not-hidden".to_string()]), "{err}");
}

/// The added line is in the helper's file. The caller's changed too, but on another line.
#[test]
fn a_call_added_to_a_helper_in_another_file_counts() {
    let repo = Repo::new("helper-file");
    let title = |role: &str| format!("pub fn title(s: &str) -> El {{\n    text(s){role}\n}}\n");
    let view = "use crate::parts::title;\nfn view() -> El {\n    col().child(title(\"Runs\"))\n}\n";
    repo.write("app/src/parts.rs", &title(""));
    repo.write("app/src/ui.rs", view);
    repo.commit();
    repo.write("app/src/parts.rs", &title("\n        .role(\"heading\")"));
    repo.write("app/src/ui.rs", &format!("{view}// more\n"));
    let (code, out, err) = repo.check("HEAD");
    assert_eq!((code, out), (Some(1), vec!["3:17: heading-without-level".to_string()]), "{err}");
}

/// What says that a file is only for tests is in the file of a module around it, which didn't change.
#[test]
fn a_changed_file_that_is_only_for_tests_is_not_checked() {
    let repo = Repo::new("test-module");
    repo.write("app/src/lib.rs", "mod ui;\n#[cfg(test)]\nmod support;\n");
    repo.write("app/src/ui/mod.rs", "#[cfg(test)]\nmod fixtures;\nmod list;\n");
    repo.commit();
    repo.write("app/src/ui/fixtures.rs", OLD);
    repo.write("app/src/support/deep/views.rs", OLD);
    let (code, out, err) = repo.check("HEAD");
    assert_eq!((code, out), (Some(3), vec![]), "{err}");

    repo.write("app/src/ui/list.rs", OLD);
    let (code, out, _) = repo.check("HEAD");
    assert_eq!((code, out), (Some(1), vec!["3:16: unnamed-image".to_string()]));

    // Then it can't be told.
    repo.write("app/src/ui/mod.rs", "mod fixtures");
    repo.commit();
    repo.write("app/src/ui/fixtures.rs", NEW);
    let (code, _, err) = repo.check("HEAD");
    assert!(code == Some(2) && err.contains("mod.rs"), "{err}");
}

/// A font may be named in a file that wasn't read, so nothing is said about a glyph.
#[test]
fn what_other_files_may_say_is_out_of_sight() {
    let repo = Repo::new("out-of-sight");
    repo.write("app/src/ui.rs", "\n");
    repo.commit();
    let view = "fn view() -> El { col().child(text(\"\\u{f013}\")).child(el().role(\"switch\").label(\"On\")) }\n";
    repo.write("app/src/ui.rs", view);
    let (code, out, err) = repo.check("HEAD");
    assert_eq!((code, out), (Some(0), vec![]), "{err}");
    assert!(err.contains("weren't checked"), "{err}");
}

#[test]
fn a_change_without_a_view_is_not_a_pass() {
    let repo = Repo::new("no-view");
    repo.write("app/src/ui.rs", OLD);
    repo.commit();
    repo.write("README.md", "words");
    repo.write("app/src/lib.rs", "fn main() {}\n");
    repo.write("app/target/made.rs", OLD);
    let (code, out, err) = repo.check("HEAD");
    assert_eq!((code, out), (Some(3), vec![]), "{err}");
    assert!(err.contains("touches no view") && err.contains("nothing was checked"), "{err}");

    let (code, out, err) = repo.check("no-such-commit");
    assert_eq!((code, out), (Some(2), vec![]));
    assert!(err.contains("git: ") && err.contains("no-such-commit") && err.contains("nothing was checked"), "{err}");
    assert_eq!(repo.check_at("no-such-directory", "HEAD").0, Some(2));
}

/// An app for the scoreboard, read from a directory of its own, and the index of the chain that begins with `start`.
fn scoreboard_app(name: &str) -> (PathBuf, Tree, impl Fn(&str) -> usize + use<>) {
    let root = scratch(name);
    let source = "fn chip() -> El { row().focusable(true) }\n\
        fn view() -> El {\n    col()\n        .child(chip())\n        .child(canvas(draw).key(\"plot\"))\n        \
        .child(area().role(\"textbox\"))\n        .child(text(\"Total\").role(\"heading\"))\n}\n";
    std::fs::write(root.join("lib.rs"), source).expect("write a file");
    let tree = read(&root, &Names::default()).expect("it parses");
    let starts: Vec<String> = tree.chains.iter().map(|c| tree.text(&c.place).to_owned()).collect();
    let at = move |start: &str| starts.iter().position(|s| s.starts_with(start)).expect("a chain that begins so");
    (root, tree, at)
}

#[test]
fn the_scoreboard_marks_each_element_where_it_is_written() {
    let (root, tree, at) = scoreboard_app("scoreboard-mark");
    let [(path, text)] = &scoreboard::mark(&tree)[..] else { panic!("one file") };
    assert_eq!(path, &root.join("lib.rs"));
    let has = |s: String| assert!(text.contains(&s), "{s} in {text}");
    has(format!(".child(crate::a11y_site({}, true, chip()))", at("chip()")));
    // Not exposed by itself: a key of its own would put it in the tree.
    has(format!("crate::a11y_site({}, false, canvas(draw).key(\"plot\"))", at("canvas")));
    // The lines stay, so that the audit's build errors point at the app's.
    let whole = std::fs::read_to_string(path).expect("read it");
    assert_eq!(text.lines().count(), whole.lines().count());
    read_marked(&root, text);
}

/// The marked copy still parses.
fn read_marked(root: &Path, text: &str) {
    std::fs::write(root.join("lib.rs"), text).expect("write a file");
    read(root, &Names::default()).expect("the marked copy parses");
}

#[test]
fn the_scoreboard_says_which_findings_only_one_of_the_two_has() {
    let (_, tree, at) = scoreboard_app("scoreboard-score");
    let (chip, plot) = (at("chip()"), at("canvas"));
    let both = |line: &str| format!("{}\n{}\n", line.replace("PASS", "plain"), line.replace("PASS", "marked"));
    let scene = both("scene\tPASS\thome");
    let focus = both(&format!("issue\tPASS\thome\tfocus-role-mismatch\tgroup\t\tfocusable\t{chip}"));

    let image = both(&format!("issue\tPASS\thome\tunnamed-image\timage\tplot\tno name\t{plot}"));
    let all = scoreboard::score(&tree, &format!("{scene}{focus}{image}")).expect("an answer");
    assert_eq!(all.missing(), 0, "{}", all.show());

    // Drawn without a finding is a false positive; never drawn says nothing about it. Both are missing.
    let drawn = scoreboard::score(&tree, &format!("{scene}{focus}drawn\t{plot}\n")).expect("an answer");
    assert!(drawn.missing() == 1 && drawn.show().contains("lib.rs:5:16: drawn, but not reported"), "{}", drawn.show());
    let not = scoreboard::score(&tree, &format!("{scene}{focus}")).expect("an answer");
    assert!(not.missing() == 1 && not.show().contains("lib.rs:5:16: in no scene"), "{}", not.show());

    let other =
        both("issue\tPASS\thome\tunnamed-control\ttext-input\tnote\tno name\t") + &both("issue\tPASS\thome\tsmall-target\tlink\t\tsmall\t");
    let shown = scoreboard::score(&tree, &format!("{scene}{focus}{image}{other}")).expect("an answer").show();
    for line in [
        "| Together | 2 | 2 | 3 | 67% |",
        "1 scenes. With the audit's other rules: 2 of 4 places, 50%.",
        "not seen from source: unnamed-control: place unknown: the text-input \"note\"",
        "no such rule here: small-target: place unknown: a link without a key",
        "no such rule in the audit: heading-without-level: 1 findings",
    ] {
        assert!(shown.contains(line), "{line} in {shown}");
    }
}

#[test]
fn the_scoreboard_gives_no_answer_from_an_audit_it_cannot_trust() {
    let (_, tree, _) = scoreboard_app("scoreboard-refuses");
    let refuses = |audit: &str, why: &str| {
        let said = scoreboard::score(&tree, audit).map(|s| s.show()).expect_err("no answer");
        assert!(said.contains(why), "{said}");
    };
    refuses("", "no scene was drawn");
    refuses("scene\tplain\thome\n", "in the scene home");
    refuses("scene\tplain\thome\nscene\tmarked\thome\nissue\tmarked\thome\tsmall-target\tlink\t\tsmall\t\n", "in the scene home");
    refuses("drawn\t9999\n", "not a line of the audit");
}
