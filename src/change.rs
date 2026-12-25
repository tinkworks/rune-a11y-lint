//! What a change adds, as git tells it: the Rust files it touches and the lines that are new in them.

use std::collections::BTreeMap;
use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The new lines of a file, 1-based. One that only lost lines has none.
pub(crate) type Lines = Vec<RangeInclusive<usize>>;

/// The files under the root that the change touches and leaves there.
pub(crate) type Change = BTreeMap<PathBuf, Lines>;

/// What the working tree under `root` adds to the commit where it left `rev`: committed, staged or neither, and files
/// that git doesn't know yet, unless it ignores them.
pub(crate) fn since(root: &Path, rev: &str) -> Result<Change, String> {
    let kind = std::fs::metadata(root).map_err(|e| format!("{}: {e}", root.display()))?;
    // Paths come back relative to `dir`, and what is outside it is left out.
    let (dir, only) = match (kind.is_file(), root.file_name()) {
        (true, Some(name)) => (root.parent().unwrap_or(Path::new("")), format!(":(literal){}", name.to_string_lossy())),
        _ => (root, "*.rs".into()),
    };
    // Every setting of the user's that changes the output is overruled.
    let diff = [
        "-c",
        "core.quotePath=false",
        "diff",
        "--merge-base",
        "--unified=0",
        "--inter-hunk-context=0",
        "--relative",
        "--find-renames",
        "--src-prefix=a/",
        "--dst-prefix=b/",
        "--no-color",
        "--no-ext-diff",
        "--no-textconv",
        "--text",
        "--ignore-submodules",
        "--end-of-options",
        rev,
        "--",
        &only,
    ];
    let mut change = Change::new();
    for (path, lines) in added(&git(dir, &diff)?)? {
        change.insert(dir.join(path), lines);
    }
    let new = git(dir, &["ls-files", "--others", "--exclude-standard", "-z", "--", &only])?;
    for path in new.split(|b| *b == 0).filter(|p| !p.is_empty()) {
        let path = std::str::from_utf8(path).map_err(|_| "git: a new file's name isn't UTF-8 text".to_string())?;
        change.insert(dir.join(path), std::iter::once(1..=usize::MAX).collect());
    }
    Ok(change)
}

fn git(dir: &Path, args: &[&str]) -> Result<Vec<u8>, String> {
    let dir = if dir.as_os_str().is_empty() { Path::new(".") } else { dir };
    let out = Command::new("git").args(args).current_dir(dir).output().map_err(|e| format!("git: {e}"))?;
    if out.status.success() { Ok(out.stdout) } else { Err(format!("git: {}", String::from_utf8_lossy(&out.stderr).trim())) }
}

/// The files of a diff without context, each with its added lines.
fn added(diff: &[u8]) -> Result<Vec<(String, Lines)>, String> {
    let mut files: Vec<(String, Lines)> = Vec::new();
    // Lines left of the hunk: they may look like a header.
    let mut inside = 0;
    let mut gone = false;
    for line in diff.split(|b| *b == b'\n') {
        if inside > 0 {
            // `\ No newline at end of file` isn't counted.
            inside -= usize::from(!line.starts_with(b"\\"));
        } else if let Some(name) = line.strip_prefix(b"+++ ") {
            let name = String::from_utf8_lossy(name);
            gone = name == "/dev/null";
            if !gone {
                // Git ends a name that has a space in it with a tab, and quotes one with a quote or a tab in it.
                let path = name.strip_suffix('\t').unwrap_or(&name).strip_prefix("b/");
                let path = path.ok_or_else(|| format!("git: can't read the file name {name}"))?;
                files.push((path.to_string(), Vec::new()));
            }
        } else if line.starts_with(b"@@ ") {
            let header = String::from_utf8_lossy(line);
            let (removed, new) = hunk(&header).ok_or_else(|| format!("git: can't read `{header}`"))?;
            inside = removed + new.1;
            if let (false, Some((_, lines)), 1..) = (gone, files.last_mut(), new.1) {
                lines.push(new.0..=new.0 + (new.1 - 1));
            }
        }
    }
    Ok(files)
}

/// How many lines `@@ -4,2 +5,3 @@` removes, and the first and the number of those it adds.
fn hunk(header: &str) -> Option<(usize, (usize, usize))> {
    let mut words = header.split(' ').skip(1);
    let mut side = |sign: char| {
        let word = words.next()?.strip_prefix(sign)?;
        let (from, count) = word.split_once(',').unwrap_or((word, "1"));
        Some((from.parse::<usize>().ok()?, count.parse::<usize>().ok()?))
    };
    let (_, removed) = side('-')?;
    Some((removed, side('+')?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_that_looks_like_a_header_is_none() {
        let diff = "\
diff --git a/a b.rs b/a b.rs
--- a/a b.rs\t
+++ b/a b.rs\t
@@ -1,2 +1 @@ fn a()
--- a/x.rs
-@@ -1 +1 @@
+++ b/y.rs
@@ -9,0 +9,3 @@
+@@ -1 +70 @@
+
+x
\\ No newline at end of file
diff --git a/gone.rs b/gone.rs
--- a/gone.rs
+++ /dev/null
@@ -1 +0,0 @@
-x
diff --git a/less.rs b/less.rs
--- a/less.rs
+++ b/less.rs
@@ -3 +2,0 @@
-x
";
        let expected = vec![("a b.rs".to_string(), vec![1..=1, 9..=11]), ("less.rs".to_string(), vec![])];
        assert_eq!(added(diff.as_bytes()), Ok(expected));
    }

    #[test]
    fn what_cannot_be_read_is_an_error() {
        for diff in ["+++ \"b/a\\\"b.rs\"\n", "@@ what @@\n", "@@ -1 +x @@\n"] {
            assert!(added(diff.as_bytes()).is_err(), "{diff:?}");
        }
    }
}
