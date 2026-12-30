//! Text that somebody else wrote: the name of a device on the air, a workout
//! file. Shown in a terminal as it is, it could move the cursor, change what
//! was printed before or write from right to left.

use std::io::{self, Write};

/// Whether a character is not seen but does something: a control character, or
/// one that turns the direction of the text.
fn acts(c: char) -> bool {
    c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

/// `text` in one line: without the characters that do something, and with a
/// space for a line break or a tab.
pub fn plain(text: &str) -> String {
    text.chars()
        .map(|c| if matches!(c, '\n' | '\t') { ' ' } else { c })
        .filter(|c| !acts(*c))
        .collect()
}

/// The same with the line breaks and tabs as they are, for a whole text that
/// is about to be printed.
pub fn printable(text: &str) -> String {
    text.chars()
        .filter(|c| matches!(c, '\n' | '\t') || !acts(*c))
        .collect()
}

/// Prints a line on stderr, without the characters that do something. Nothing
/// comes of it when stderr leads nowhere any more, as after a terminal was
/// closed. `eprintln!` panics then.
pub fn note(text: impl AsRef<str>) {
    let _ = writeln!(io::stderr(), "{}", printable(text.as_ref()));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_can_be_seen_is_left() {
        let evil = "KICKR\u{1b}[2J\r\u{7f}\u{9b}1A\u{202e} 12\n3\0";
        assert_eq!(plain(evil), "KICKR[2J1A 12 3");
        assert_eq!(printable(evil), "KICKR[2J1A 12\n3");
        for own in ["Zwölf Minuten 90 %", "三本 – ×3", "e\u{301}"] {
            assert_eq!(plain(own), own);
            assert_eq!(printable(own), own);
        }
    }
}
