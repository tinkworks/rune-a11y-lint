
// Added by rune-a11y-lint's scripts/scoreboard.sh.
#[cfg(test)]
thread_local! {
    /// Whether elements are marked, and the marks of those that were built.
    pub(crate) static A11Y_SITES: std::cell::RefCell<Option<std::collections::BTreeSet<usize>>> = const { std::cell::RefCell::new(None) };
}

/// Marks an element with the place it is written at. Its test id says it, which the audit doesn't read. The audit names
/// an element by its key alone, so an exposed one without a key gets the mark as its key too.
#[cfg(test)]
pub(crate) fn a11y_site(site: usize, exposed: bool, e: rune::El) -> rune::El {
    let marking = A11Y_SITES.with_borrow_mut(|sites| sites.as_mut().map(|s| s.insert(site)).is_some());
    if !marking {
        return e;
    }
    let mark = format!("a11y-site:{site}");
    let free = e.key.as_deref().is_none_or(|k| k.starts_with("a11y-site:"));
    let e = if exposed && free { e.key(mark.clone()) } else { e };
    e.test_id(mark)
}
