//! What a name must avoid to be taken on every system: the characters
//! Windows refuses, each with the full-width lookalike that stands for
//! it, the names it keeps for devices, and the characters that reorder
//! the text around them. A song's path in the library (`naming.rs`) and
//! a torrent's files in the store ([`crate::torrent`]) are both spelled
//! by these.
//!
//! Every name muman makes in the library is spelled one way, whatever
//! gives its text, a tag, the template or a setting ([`spelled`]): in
//! NFC, so a name written is the name recorded, and without what
//! [`left_out`] leaves out, which would make a name read as another.

use icu_properties::props::{BidiControl, DefaultIgnorableCodePoint, GraphemeClusterBreak};
use icu_properties::{CodePointMapData, CodePointSetData};
use unicode_normalization::UnicodeNormalization;

/// Each character Windows refuses in a name, besides control
/// characters, and its full-width lookalike.
pub const LOOKALIKES: [(&str, &str); 9] = [
    ("/", "⧸"),
    ("\\", "⧹"),
    (":", "："),
    ("*", "＊"),
    ("?", "？"),
    ("\"", "＂"),
    ("<", "＜"),
    (">", "＞"),
    ("|", "｜"),
];

/// Whether `c` reorders the text around it, as `U+202E` makes a name
/// ending in `gpj.exe` read as one ending in `exe.jpg`: Unicode's
/// `Bidi_Control` set, the marks, embeddings, overrides and isolates.
#[must_use]
pub fn reorders(c: char) -> bool {
    CodePointSetData::new::<BidiControl>().contains(c)
}

/// Whether `c` draws nothing of its own, by Unicode's
/// `Default_Ignorable_Code_Point`: a zero-width or formatting character, a
/// variation selector, a soft hyphen, a Hangul filler, and each one that
/// [`reorders`] text.
#[must_use]
pub fn ignorable(c: char) -> bool {
    CodePointSetData::new::<DefaultIgnorableCodePoint>().contains(c)
}

/// Whether `c` is left out of every name muman makes: a control
/// character, one that [`reorders`] the text around it, or a format
/// character that is [`ignorable`] and joins no character to another,
/// as the zero-width space, the word joiner, the soft hyphen and the
/// byte order mark. Kept, each makes a name that reads as another but
/// sorts and compares apart from it. The joiners and the variation
/// selectors, which make one character a reader sees of several, stay.
#[must_use]
pub fn left_out(c: char) -> bool {
    c.is_control()
        || reorders(c)
        || (ignorable(c)
            && CodePointMapData::<GraphemeClusterBreak>::new().get(c)
                == GraphemeClusterBreak::Control)
}

/// `text` as a name spells it: without what [`left_out`] leaves out, then
/// in NFC, as a mark the one left out stood between composes anew.
#[must_use]
pub fn spelled(text: &str) -> String {
    text.chars().filter(|c| !left_out(*c)).nfc().collect()
}

/// The full-width lookalike of a character Windows refuses in a name.
pub(crate) fn lookalike(c: char) -> Option<char> {
    LOOKALIKES
        .iter()
        .find(|(from, _)| from.starts_with(c))
        .and_then(|(_, to)| to.chars().next())
}

/// A name Windows keeps for a device, extension or not: `CON`, `nul.txt`.
#[must_use]
pub fn reserved(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or_default().trim_end();
    let upper = stem.to_ascii_uppercase();
    matches!(upper.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || ((upper.starts_with("COM") || upper.starts_with("LPT"))
            && stem.chars().count() == 4
            && stem
                .chars()
                .nth(3)
                .is_some_and(|c| c.is_ascii_digit() || "¹²³".contains(c)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reserved_device_names_get_an_underscore() {
        assert!(reserved("CON") && reserved("nul.txt") && reserved("COM1") && reserved("lpt²"));
        assert!(!reserved("CONTACT") && !reserved("COM") && !reserved("Console.opus"));
    }

    #[test]
    fn every_bidi_control_reorders() {
        for c in [
            '\u{61C}', '\u{200E}', '\u{200F}', '\u{202A}', '\u{202E}', '\u{2066}', '\u{2069}',
        ] {
            assert!(reorders(c), "{c:?}");
        }
        assert!(!reorders('a') && !reorders('\u{200B}') && !reorders('\u{3000}'));
    }

    #[test]
    fn what_draws_nothing_is_ignorable() {
        for c in [
            '\u{AD}', '\u{200B}', '\u{2060}', '\u{3164}', '\u{FE0F}', '\u{202E}',
        ] {
            assert!(ignorable(c), "{c:?}");
        }
        assert!(!ignorable('a') && !ignorable(' ') && !ignorable('\u{2800}'));
    }

    #[test]
    fn what_shows_nothing_and_joins_nothing_is_left_out() {
        for c in [
            '\u{7}', '\u{AD}', '\u{200B}', '\u{200F}', '\u{202E}', '\u{2060}', '\u{FEFF}',
        ] {
            assert!(left_out(c), "{c:?}");
        }
        for c in [
            'a',
            ' ',
            '\u{200C}',
            '\u{200D}',
            '\u{FE0F}',
            '\u{E0067}',
            '\u{301}',
        ] {
            assert!(!left_out(c), "{c:?}");
        }
        assert_eq!(spelled("Cafe\u{200B}\u{301}"), "Caf\u{E9}");
        assert_eq!(spelled("\u{FEFF}Lantern"), "Lantern");
    }
}
