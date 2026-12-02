//! Textarbeit für das Live-Transkript.

/// Satzzeichen, vor die beim Zusammensetzen kein Leerzeichen gehört.
const OHNE_LEERZEICHEN: &[char] = &['.', ',', '!', '?', ';', ':', ')', ']', '%', '…', '’', '”'];

/// Hängt ein frisch erkanntes Stück an den festen Text.
pub fn verbinden(fest: &str, neu: &str) -> String {
    let fest = fest.split_whitespace().collect::<Vec<_>>().join(" ");
    let neu = neu.split_whitespace().collect::<Vec<_>>().join(" ");
    match (fest.is_empty(), neu.is_empty()) {
        (_, true) => fest,
        (true, false) => neu,
        (false, false) if neu.starts_with(OHNE_LEERZEICHEN) => format!("{fest}{neu}"),
        (false, false) => format!("{fest} {neu}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verbinden_setzt_leerzeichen_richtig() {
        assert_eq!(verbinden("Hallo", "Welt"), "Hallo Welt");
        assert_eq!(verbinden("Hallo", ", Welt"), "Hallo, Welt");
        assert_eq!(verbinden("", "  a  b "), "a b");
        assert_eq!(verbinden("a", ""), "a");
    }
}
