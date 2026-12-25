//! The config file: the app's own names for Rune's methods.
//!
//! ```toml
//! [methods]
//! label = ["named"]
//! ```

use std::path::Path;

use rune_a11y_lint::{Names, rules};
use toml::Spanned;
use toml::de::{DeTable, DeValue};

/// Rune's names, with those that the file at `path` adds. The error says where and why.
pub(crate) fn read(path: &Path) -> Result<Names, String> {
    let show = |why: String| format!("{}{why}", path.display());
    let text = std::fs::read_to_string(path).map_err(|e| show(format!(": {e}")))?;
    parse(&text).map_err(|(at, why)| show(format!(":{}: {why}", line(&text, at))))
}

/// The 1-based line of the byte `at`.
fn line(text: &str, at: usize) -> usize {
    text.bytes().take(at).filter(|b| *b == b'\n').count() + 1
}

/// The error has the byte it is about.
fn parse(text: &str) -> Result<Names, (usize, String)> {
    let file = DeTable::parse(text).map_err(|e| (e.span().map_or(0, |s| s.start), e.message().to_string()))?;
    let mut names = Names::default();
    for (key, value) in file.get_ref() {
        let at = key.span().start;
        if key.get_ref() != "methods" {
            return Err((at, format!("`{}` is no setting: there is only `[methods]`", key.get_ref())));
        }
        let DeValue::Table(methods) = value.get_ref() else { return Err((at, "`methods` must be a table".into())) };
        for (method, given) in methods {
            add(&mut names, method.get_ref(), method.span().start, given)?;
        }
    }
    // A config that sets nothing is a mistake, not Rune's names.
    if names.renamed.is_empty() { Err((0, "names no method: expected `[methods]` with `label = [\"named\"]`".into())) } else { Ok(names) }
}

fn add(names: &mut Names, method: &str, at: usize, given: &Spanned<DeValue<'_>>) -> Result<(), (usize, String)> {
    if !rules::METHODS.contains(&method) {
        return Err((at, format!("no rule reads a method `{method}`: expected one of {}", rules::METHODS.join(", "))));
    }
    let DeValue::Array(given) = given.get_ref() else {
        return Err((at, format!("`{method}` must be a list of names: `{method} = [\"name\"]`")));
    };
    for name in given {
        let at = name.span().start;
        let DeValue::String(name) = name.get_ref() else { return Err((at, format!("a name for `{method}` must be a string"))) };
        if name.is_empty() || !name.chars().all(|c| c.is_alphanumeric() || c == '_') {
            return Err((at, format!("`{name}` is no method's name: write it without `.` and `()`")));
        }
        if rules::METHODS.contains(&name.as_ref()) {
            return Err((at, format!("`{name}` is Rune's own name, and always read as that")));
        }
        if let Some(before) = names.renamed.insert(name.to_string(), method.to_string())
            && before != method
        {
            return Err((at, format!("`{name}` can't stand for both `{before}` and `{method}`")));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_stands_for_runes() {
        let names = parse("# ours\n[methods]\nlabel = [\"named\", \"titled\"]\nrole = [\"kind\"]\n").expect("it is right");
        let pairs: Vec<(&str, &str)> = names.renamed.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
        assert_eq!(pairs, [("kind", "role"), ("named", "label"), ("titled", "label")]);
    }

    /// Each would otherwise be passed over, and the check would run as if it had been read.
    #[test]
    fn a_mistake_is_an_error_with_its_line() {
        for (text, at, why) in [
            ("", 1, "names no method"),
            ("[methods]\nlabel = []", 1, "names no method"),
            ("[methods]\nlabel = [", 2, ""),
            ("[method]\nlabel = [\"a\"]", 1, "`method` is no setting"),
            ("methods = 1", 1, "must be a table"),
            ("[methods]\nlabl = [\"a\"]", 2, "no rule reads a method `labl`"),
            ("[methods]\nlabel = \"a\"", 2, "must be a list"),
            ("[methods]\nlabel = [1]", 2, "must be a string"),
            ("[methods]\nlabel = [\".a()\"]", 2, "is no method's name"),
            ("[methods]\nlabel = [\n\"role\"]", 3, "Rune's own name"),
            ("[methods]\nlabel = [\"a\"]\nrole = [\"a\"]", 3, "can't stand for both"),
        ] {
            let (place, said) = parse(text).expect_err(text);
            assert!(line(text, place) == at && said.contains(why), "{text:?}: {}: {said}", line(text, place));
        }
    }
}
