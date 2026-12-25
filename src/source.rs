//! From a directory to parsed files: which files are read, and why one can't be.

use std::collections::BTreeSet;
use std::fmt;
use std::path::{Path, PathBuf};

use proc_macro2::{Delimiter, Spacing, Span, TokenStream, TokenTree};

use crate::names::{Module, Names};
use crate::tree::{File, Tree};
use crate::walk;

/// Code nested deeper than this isn't read: the parser calls itself for each level.
const MAX_NESTING: usize = 2_000;
/// Enough for `MAX_NESTING` levels in a debug build. Only what is used takes memory.
const STACK: usize = 1 << 28;

/// Why there is no answer: every file or directory that couldn't be read, or that there was none.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Failure {
    /// The path, with `:line:column` when the place is known, and the reason.
    pub causes: Vec<String>,
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.causes.join("\n"))
    }
}

impl std::error::Error for Failure {}

impl Failure {
    fn one(cause: String) -> Failure {
        Failure { causes: vec![cause] }
    }
}

/// Reads every `.rs` file under `root`, or `root` itself when it is a file. Hidden directories, `node_modules`,
/// cargo's `target` and `vendor` are left out, and so are links to directories.
///
/// It is all or nothing: a file that can't be read or parsed is a [`Failure`] that names it.
pub fn read(root: &Path, names: &Names) -> Result<Tree, Failure> {
    let mut paths = Vec::new();
    let mut causes = Vec::new();
    match std::fs::metadata(root) {
        Ok(m) if m.is_file() => paths.push(root.to_path_buf()),
        Ok(_) => list(root, false, &mut paths, &mut causes),
        Err(e) => causes.push(format!("{}: {e}", root.display())),
    }
    paths.sort();
    load(root, paths, Vec::new(), causes, names)
}

/// [`read`] on only these files under `root`, for a caller that knows which ones matter. Those in a directory that
/// [`read`] leaves out are left out here too. What the others hold is out of sight: [`Tree::partial`]. Only the files
/// of the modules around these are read as well, for whether they declare one for tests: `#[cfg(test)] mod fixtures;`.
pub fn read_some(root: &Path, paths: Vec<PathBuf>, names: &Names) -> Result<Tree, Failure> {
    let mut paths = paths;
    paths.retain(|p| !in_skipped(p.strip_prefix(root).unwrap_or(p)));
    paths.sort();
    if paths.is_empty() {
        return Ok(Tree { partial: true, ..Tree::default() });
    }
    let around: BTreeSet<PathBuf> = paths.iter().flat_map(|p| declaring(root, p)).filter(|p| paths.binary_search(p).is_err()).collect();
    let mut causes = Vec::new();
    let around = texts(around.into_iter().filter(|p| p.is_file()), &mut causes);
    load(root, paths, around, causes, names).map(|tree| Tree { partial: true, ..tree })
}

/// The files that may declare the module of `path`, or one around it, whether or not they exist: for `src/ui/list.rs`
/// these are `src/ui.rs`, `src/ui/mod.rs`, and `lib.rs`, `main.rs` and `mod.rs` in `src`.
fn declaring(root: &Path, path: &Path) -> Vec<PathBuf> {
    let Ok(inside) = path.strip_prefix(root) else { return Vec::new() };
    let module = Module::of(inside);
    let mut dir = root.join(&module.root);
    let mut files: Vec<PathBuf> = ["lib.rs", "main.rs", "mod.rs"].iter().map(|f| dir.join(f)).collect();
    let above = module.path.split_last().map_or_default(|(_, above)| above);
    for name in above {
        files.push(dir.join(format!("{name}.rs")));
        dir.push(name);
        files.push(dir.join("mod.rs"));
    }
    files
}

/// Each of `paths` with its text. Why one can't be read goes to `causes`.
fn texts(paths: impl IntoIterator<Item = PathBuf>, causes: &mut Vec<String>) -> Vec<(PathBuf, String)> {
    let mut files = Vec::new();
    for path in paths {
        match std::fs::read(&path).map(String::from_utf8) {
            Ok(Ok(text)) => files.push((path, text)),
            Ok(Err(_)) => causes.push(format!("{}: isn't UTF-8 text", path.display())),
            Err(e) => causes.push(format!("{}: {e}", path.display())),
        }
    }
    files
}

/// `around` are files that are only asked which modules they declare for tests.
fn load(root: &Path, paths: Vec<PathBuf>, around: Vec<(PathBuf, String)>, mut causes: Vec<String>, names: &Names) -> Result<Tree, Failure> {
    let files = texts(paths, &mut causes);
    if !causes.is_empty() {
        return Err(Failure { causes });
    }
    if files.is_empty() {
        return Err(Failure::one(format!("{}: no .rs file", root.display())));
    }
    on_a_thread(root, files, around, names)
}

/// Whether the directory `name` is left out. Under `src`, these names are modules.
fn skipped(name: &str, in_src: bool) -> bool {
    name.starts_with('.') || (!in_src && matches!(name, "target" | "vendor" | "node_modules"))
}

/// Whether the file at `path`, from the tree's root, is in a directory that is left out.
fn in_skipped(path: &Path) -> bool {
    let mut in_src = false;
    path.parent().into_iter().flat_map(Path::iter).any(|dir| {
        let name = dir.to_string_lossy();
        let skip = skipped(&name, in_src);
        in_src |= name == "src";
        skip
    })
}

fn list(dir: &Path, in_src: bool, paths: &mut Vec<PathBuf>, causes: &mut Vec<String>) {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) => return causes.push(format!("{}: {e}", dir.display())),
    };
    for entry in entries {
        let (path, kind) = match entry.and_then(|e| Ok((e.path(), e.file_type()?))) {
            Ok(found) => found,
            Err(e) => {
                causes.push(format!("{}: {e}", dir.display()));
                continue;
            }
        };
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        if kind.is_dir() {
            if !skipped(&name, in_src) {
                list(&path, in_src || name == "src", paths, causes);
            }
        } else if path.extension().is_some_and(|e| e == "rs") && !(kind.is_symlink() && path.is_dir()) {
            paths.push(path);
        }
    }
}

/// [`read`] on files held in memory, each with its path from the tree's root (`src/ui.rs`).
pub fn read_files(files: Vec<(PathBuf, String)>, names: &Names) -> Result<Tree, Failure> {
    on_a_thread(Path::new(""), files, Vec::new(), names)
}

fn on_a_thread(root: &Path, files: Vec<(PathBuf, String)>, around: Vec<(PathBuf, String)>, names: &Names) -> Result<Tree, Failure> {
    // The parser and the walk call themselves for nested code, so they get a stack of their own. A panic in the
    // parser ends that thread, not the caller.
    std::thread::scope(|s| {
        let work =
            std::thread::Builder::new().name("reader".into()).stack_size(STACK).spawn_scoped(s, || parse_all(root, files, around, names));
        match work.map(std::thread::ScopedJoinHandle::join) {
            Ok(Ok(tree)) => tree,
            Ok(Err(_)) => Err(Failure::one("the parser panicked: nothing was read".into())),
            Err(e) => Err(Failure::one(format!("no thread to read on: {e}"))),
        }
    })
}

fn parse_all(root: &Path, files: Vec<(PathBuf, String)>, around: Vec<(PathBuf, String)>, names: &Names) -> Result<Tree, Failure> {
    let mut causes = Vec::new();
    let (kept, parsed) = parse_each(files, &mut causes);
    let (around, declaring) = parse_each(around, &mut causes);
    if !causes.is_empty() {
        return Err(Failure { causes });
    }
    let mut tests = walk::test_modules(root, &kept, &parsed);
    tests.extend(walk::test_modules(root, &around, &declaring));
    Ok(walk::walk(root, kept, &parsed, &tests, names))
}

/// The files, and those that could be parsed. Why one couldn't goes to `causes`.
fn parse_each(files: Vec<(PathBuf, String)>, causes: &mut Vec<String>) -> (Vec<File>, Vec<syn::File>) {
    let mut parsed = Vec::new();
    let mut kept = Vec::new();
    for (path, mut text) in files {
        if text.starts_with('\u{feff}') {
            text.remove(0);
        }
        match parse(&text) {
            Ok(file) => parsed.push(file),
            Err((at, why)) => causes.push(format!("{}{at}: {why}", path.display())),
        }
        kept.push(File { path, text });
    }
    (kept, parsed)
}

fn parse(text: &str) -> Result<syn::File, (String, String)> {
    let failed = |span: Span, why: String| {
        let at = span.start();
        // The end of the file has no place: its span is empty, at the start.
        (if span.byte_range() == (0..0) { String::new() } else { format!(":{}:{}", at.line, at.column + 1) }, why)
    };
    // A shebang is no token. As a comment of the same length it moves nothing.
    let shebang = text.strip_prefix("#!").filter(|rest| !rest.trim_start().starts_with('[')).map(|rest| format!("//{rest}"));
    let tokens: TokenStream = shebang.as_deref().unwrap_or(text).parse().map_err(|e: proc_macro2::LexError| {
        failed(e.span(), "no Rust from here: a bracket or quote without its other half, or a stray character".into())
    })?;
    if let Some(at) = too_deep(tokens.clone(), MAX_NESTING) {
        return Err(failed(at, format!("nested more than {MAX_NESTING} levels deep")));
    }
    syn::parse2(tokens).map_err(|e| failed(e.span(), e.to_string()))
}

/// One pair of brackets in [`too_deep`].
struct Level {
    tokens: proc_macro2::token_stream::IntoIter,
    /// The most levels there can be around these brackets.
    outside: usize,
    /// Tokens since something that ends an expression, a type and a pattern.
    run: usize,
    /// `<` and `|` still open: a `,` between them ends nothing.
    open: usize,
    attribute: bool,
    after_braces: bool,
    arrow: bool,
}

impl Level {
    fn new(tokens: TokenStream, outside: usize) -> Level {
        Level { tokens: tokens.into_iter(), outside, run: 0, open: 0, attribute: false, after_braces: false, arrow: false }
    }
}

/// The first place where `tokens` may nest more than `max` levels deep, found without recursion. Each token since
/// the last `;` or `,` counts as a level, because it may be one: `!!!!x`, `a.b().c()`, `if a {} else if b {}`.
fn too_deep(tokens: TokenStream, max: usize) -> Option<Span> {
    let mut levels = vec![Level::new(tokens, 0)];
    while let Some(level) = levels.last_mut() {
        let Some(token) = level.tokens.next() else {
            levels.pop();
            continue;
        };
        let (after_braces, arrow) = (std::mem::take(&mut level.after_braces), std::mem::take(&mut level.arrow));
        level.run += 1;
        let mut inner = None;
        match &token {
            TokenTree::Punct(p) => match p.as_char() {
                ';' => (level.run, level.open) = (0, 0),
                ',' => level.run = 0,
                '#' => {
                    level.attribute = true;
                    level.run -= 1;
                    if after_braces {
                        (level.run, level.open) = (0, 0);
                    }
                }
                '!' if level.attribute => level.run -= 1,
                '<' | '|' => level.open += 1,
                '>' if !arrow => level.open = level.open.saturating_sub(1),
                '-' | '=' => level.arrow = p.spacing() == Spacing::Joint,
                _ => {}
            },
            // After braces, a name, a literal or an attribute begins a new statement, item or arm, except these.
            TokenTree::Ident(i) if after_braces && i != "else" && i != "as" => (level.run, level.open) = (1, 0),
            TokenTree::Literal(_) if after_braces => (level.run, level.open) = (1, 0),
            TokenTree::Group(g) => {
                if std::mem::take(&mut level.attribute) {
                    level.run -= 1;
                } else {
                    level.after_braces = g.delimiter() == Delimiter::Brace;
                }
                inner = Some(g.stream());
            }
            _ => {}
        }
        let depth = level.outside + level.run + level.open;
        if depth > max {
            return Some(token.span());
        }
        if let Some(inner) = inner {
            levels.push(Level::new(inner, depth + 1));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read_one(text: &str) -> Result<Tree, Failure> {
        read_files(vec![(PathBuf::from("a.rs"), text.to_string())], &Names::default())
    }

    fn view(body: &str) -> String {
        format!("fn view() -> El {{ {body} }}")
    }

    #[test]
    fn a_failure_names_every_file_and_place() {
        let files = [("a.rs", "fn a() {\n    row(;\n}"), ("b.rs", "fn b() {}"), ("c.rs", "fn c() {"), ("d.rs", "fn"), ("e.rs", "let \"")];
        let files = files.map(|(p, t)| (PathBuf::from(p), t.to_string())).to_vec();
        let causes = read_files(files, &Names::default()).expect_err("four don't parse").causes;
        let places: Vec<&str> = causes.iter().filter_map(|c| c.split_once(": ")).map(|(at, _)| at).collect();
        assert_eq!(places.len(), 4, "{causes:?}");
        assert!(places[0].starts_with("a.rs:3:") && places[1].starts_with("c.rs:") && places[2] == "d.rs", "{causes:?}");
    }

    #[test]
    fn a_first_line_that_is_no_code_moves_nothing() {
        for start in ["#!/usr/bin/env run\n", "\u{feff}\n", "#![allow(unused)]\n", "\u{feff}#!/bin/x\n"] {
            let tree = read_one(&format!("{start}{}", view("row()"))).expect("it parses");
            assert_eq!(tree.show(&tree.chains[0].place), "a.rs:2:19", "{start:?}");
            assert_eq!(tree.text(&tree.chains[0].place), "row()", "{start:?}");
        }
    }

    /// Every way to nest without end, at the limit and far over it.
    #[test]
    fn deep_code_is_refused_before_it_overflows() {
        let around = |open: &str, middle: &str, close: &str, n: usize| view(&format!("{}{middle}{}", open.repeat(n), close.repeat(n)));
        let shapes: [&dyn Fn(usize) -> String; 14] = [
            &|n| around("(", "1", ")", n),
            &|n| around("{", "1", "}", n),
            &|n| around("[", "1", "]", n),
            &|n| around("!", "x", "", n),
            &|n| around("&", "x", "", n),
            &|n| around("|a, b| ", "x", "", n),
            &|n| around("x = ", "x", "", n),
            &|n| around("return ", "x", "", n),
            &|n| around("if a {} else ", "{}", "", n),
            &|n| around("row().child(", "el()", ")", n),
            &|n| around("vec![", "el()", "]", n),
            &|n| around("row()", "", ".gap(1.0)", n),
            &|n| around("1", "", " + 1", n),
            &|n| format!("type T = {}u8{};", "A<u8, ".repeat(n), ">".repeat(n)),
        ];
        for (i, shape) in shapes.iter().enumerate() {
            let error = read_one(&shape(100_000)).expect_err("far too deep");
            assert!(error.to_string().contains("levels deep"), "shape {i}: {error}");
            // The deepest that is let through is read, or is an error, but never overflows the stack.
            let (mut fits, mut over) = (100, 3_000);
            while over - fits > 1 {
                let middle = usize::midpoint(fits, over);
                let tokens = shape(middle).parse().expect("it is tokens");
                if too_deep(tokens, MAX_NESTING).is_some() { over = middle } else { fits = middle }
            }
            let _ = read_one(&shape(fits)).map(|t| t.chains.len());
        }
    }

    #[test]
    fn a_long_file_is_not_a_deep_one() {
        let item = "/// Words, and more.\n#[inline] pub fn f(a: Vec<u8>, b: u8) -> Vec<u8> { if a < b { x() } else { y() } }\n";
        let arms = "1 => {} A::B(_) => {} 'x' => {} ".repeat(3_000);
        let list = "Some(a), &b, c | d, ".repeat(900);
        let text = format!("{}fn g() {{ match x {{ {arms} }} }} static L: X = [{list}];", item.repeat(3_000));
        assert!(read_one(&text).is_ok_and(|t| t.functions.len() == 3_001));
    }

    /// Cuts and swaps in real shapes of code: each is read or refused, and never a panic.
    #[test]
    fn broken_source_never_panics() {
        let whole = concat!(
            "use rune::{El, row as r, ui::{self, *}};\n#[cfg(test)] mod t;\nimpl<'a> A<'a> { fn v(&self, (a, b): (u8, El)) -> El { ",
            "let mut c = r().key(\"\u{e9}\\n\").child(b); for x in 0..3 { c = c.child(if x > 1 { el() } else { self.v() }); } ",
            "let f = move |k: &str| row().key(k); match a { 1 | 2 if a > 0 => return c, _ => {} } ",
            "c.children(vec![f(\"a\"), text(format!(\"{a}\"))]).on_press(|s| s.go())? as El } }\n",
        );
        let cuts: Vec<usize> = whole.char_indices().map(|(i, _)| i).collect();
        let files = |text: String| read_one(&text).map(|t| t.chains.iter().map(|c| t.text(&c.place).len()).sum::<usize>());
        assert!(files(whole.into()).is_ok_and(|n| n > 0));
        for (n, &cut) in cuts.iter().enumerate() {
            let (before, after) = whole.split_at(cut);
            let _ = files(before.into());
            let _ = files(after.into());
            // Without one stretch, and with one twice.
            let end = cuts.get(n + 1 + n % 7).copied().unwrap_or(whole.len());
            let _ = files(format!("{before}{}", &whole[end..]));
            let _ = files(format!("{}{}", &whole[..end], after));
        }
    }
}
