//! Text shaping for the transcript: normalising decoder output and joining the
//! live segments into one document without double spaces or glued punctuation.

/// Collapses every run of whitespace into a single space and trims the ends.
/// Newlines the decoder emits become spaces so the transcript is one paragraph.
pub fn normalize(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Characters that must not be preceded by a space when two segments are joined.
const NO_LEADING_SPACE: &[char] = &[
    '.', ',', '!', '?', ';', ':', ')', ']', '}', '%', '…', '\u{2019}', '\u{201D}',
];

/// Appends a freshly decoded segment to the committed transcript.
///
/// The live loop re-decodes the *growing* segment, so `fresh` may start with
/// words that `base` already contains; here we only handle whitespace and
/// punctuation glue, not de-duplication (the caller replaces the tail instead).
pub fn join(base: &str, fresh: &str) -> String {
    let base = normalize(base);
    let fresh = normalize(fresh);
    match (base.is_empty(), fresh.is_empty()) {
        (true, true) => String::new(),
        (true, false) => fresh,
        (false, true) => base,
        (false, false) => {
            let needs_space = !fresh
                .chars()
                .next()
                .is_some_and(|c| NO_LEADING_SPACE.contains(&c));
            if needs_space {
                format!("{base} {fresh}")
            } else {
                format!("{base}{fresh}")
            }
        }
    }
}

/// Commits the current live segment: replaces whatever the previous live decode
/// produced (`previous_live`) with the final `fresh` text.
///
/// `committed` is everything that was fixed before the current segment started.
/// The caller keeps `committed` and `previous_live` apart so a re-decode can
/// shrink or grow without leaving stale words behind.
pub fn commit(committed: &str, fresh: &str) -> String {
    join(committed, fresh)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_collapses_whitespace() {
        assert_eq!(
            normalize("  hallo   welt\n\n wie   geht's  "),
            "hallo welt wie geht's"
        );
        assert_eq!(normalize(""), "");
        assert_eq!(normalize("   "), "");
    }

    #[test]
    fn join_handles_empties() {
        assert_eq!(join("", ""), "");
        assert_eq!(join("", "hallo"), "hallo");
        assert_eq!(join("hallo", ""), "hallo");
    }

    #[test]
    fn join_adds_a_single_space() {
        assert_eq!(join("hallo", "welt"), "hallo welt");
    }

    #[test]
    fn join_does_not_space_before_punctuation() {
        assert_eq!(join("hallo", ", welt"), "hallo, welt");
        assert_eq!(join("hallo", "!"), "hallo!");
        assert_eq!(join("sag was", "?"), "sag was?");
    }

    #[test]
    fn join_is_idempotent_when_fresh_is_empty() {
        assert_eq!(join("hallo welt", ""), "hallo welt");
    }

    #[test]
    fn commit_appends_to_committed_text() {
        assert_eq!(commit("", "hallo welt"), "hallo welt");
        assert_eq!(commit("hallo", "welt"), "hallo welt");
    }

    #[test]
    fn join_trims_both_sides() {
        assert_eq!(join("  hallo  ", "  welt  "), "hallo welt");
    }
}
