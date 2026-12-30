//! Where the ink of a word begins and ends in its box. Slint places a text by its box and does not say this.
//!
//! Everything on the screen stands on one edge, figures of all sizes and lines alike, so words are placed by their ink.
use crate::ui;
use glam::{Vec2, vec2};
use skrifa::{
    FontRef, MetadataProvider,
    instance::{LocationRef, Size},
    outline::{DrawSettings, OutlinePen},
};
use slint::{ComponentHandle, SharedString};
use std::fmt::Write;

const BOLD: &[u8] = include_bytes!("../fonts/SofiaSansSemiCondensedTab-700.ttf");
const BOOK: &[u8] = include_bytes!("../fonts/SofiaSansSemiCondensedTab-500.ttf");

/// Lets the markup ask.
pub fn tell(ui: &ui::App) {
    ui.global::<ui::Type>()
        .on_ink(|text: SharedString, weight| {
            let [left, right, width] = ink(&text, weight >= 600).unwrap_or_default();
            ui::Ink { left, right, width }
        });
}

/// What the first letter leaves free on its left and the last one on its right, and the width of all without kerning, in
/// sizes of the font.
pub fn ink(text: &str, bold: bool) -> Option<[f32; 3]> {
    let font = FontRef::new(if bold { BOLD } else { BOOK }).ok()?;
    let (size, place) = (Size::new(1.), LocationRef::default());
    let (letters, metrics) = (font.charmap(), font.glyph_metrics(size, place));
    // from the beginning of its ink to the end of that, and how wide it is
    let of = |letter: char| {
        let Some(glyph) = letters.map(letter) else {
            let width = elsewhere(letter);
            return Some((0., width, width));
        };
        let bounds = metrics.bounds(glyph)?;
        Some((bounds.x_min, bounds.x_max, metrics.advance_width(glyph)?))
    };
    let (first, ..) = of(text.chars().next()?)?;
    let (_, last, advance) = of(text.chars().next_back()?)?;
    let width = text.chars().filter_map(|letter| Some(of(letter)?.2)).sum();
    Some([first, advance - last, width])
}

/// How wide a letter may be that is not in the font and comes from another one, in sizes of that. The name of a file can
/// have any letter there is.
fn elsewhere(letter: char) -> f32 {
    // from here on they are as wide as high
    if letter < '\u{1100}' { 0.7 } else { 1.2 }
}

/// The edges of the letters of a text, from the beginning of its box and its baseline, Y down.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Outline {
    /// What a command of an SVG path is called, and its places.
    pieces: Vec<(char, Vec<Vec2>)>,
    pub low: Vec2,
    pub high: Vec2,
    /// Where the letter begins that is being drawn.
    letter: f32,
}

impl Outline {
    fn put(&mut self, command: char, places: &[f32]) {
        let places = places.as_chunks().0.iter();
        let places: Vec<_> = places.map(|[x, y]| vec2(x + self.letter, -y)).collect();
        for own in &places {
            (self.low, self.high) = (self.low.min(*own), self.high.max(*own));
        }
        self.pieces.push((command, places));
    }

    /// For Slint: moved by so much, and then scaled.
    pub fn commands(&self, by: Vec2, scale: f32) -> String {
        let mut out = String::new();
        for (command, places) in &self.pieces {
            out.push(*command);
            for own in places {
                let own = (*own + by) * scale;
                let _ = write!(out, " {:.3} {:.3}", own.x, own.y);
            }
        }
        out
    }
}

impl OutlinePen for Outline {
    fn move_to(&mut self, x: f32, y: f32) {
        self.put('M', &[x, y]);
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.put('L', &[x, y]);
    }

    fn quad_to(&mut self, a: f32, b: f32, x: f32, y: f32) {
        self.put('Q', &[a, b, x, y]);
    }

    fn curve_to(&mut self, a: f32, b: f32, c: f32, d: f32, x: f32, y: f32) {
        self.put('C', &[a, b, c, d, x, y]);
    }

    fn close(&mut self) {
        self.put('Z', &[]);
    }
}

/// A bold text of this size. No pairs of letters are drawn together, and among figures there are none.
pub fn outline(text: &str, size: f32) -> Outline {
    let mut out = Outline {
        low: Vec2::INFINITY,
        high: Vec2::NEG_INFINITY,
        ..Outline::default()
    };
    let Ok(font) = FontRef::new(BOLD) else {
        return Outline::default();
    };
    let (size, place) = (Size::new(size), LocationRef::default());
    let (letters, metrics) = (font.charmap(), font.glyph_metrics(size, place));
    let glyphs = font.outline_glyphs();
    for glyph in text.chars().filter_map(|letter| letters.map(letter)) {
        if let Some(own) = glyphs.get(glyph) {
            let _ = own.draw(DrawSettings::unhinted(size, place), &mut out);
        }
        out.letter += metrics.advance_width(glyph).unwrap_or(0.);
    }
    out
}

/// From the beginning of the ink to its end, in sizes of the font.
pub fn width(text: &str, bold: bool) -> f32 {
    ink(text, bold).map_or(0., |[left, right, width]| width - left - right)
}

/// From the left of its box to the end of its ink, in sizes of the font: how far a text goes that follows another one.
pub fn reach(text: &str, bold: bool) -> f32 {
    ink(text, bold).map_or(0., |[_, right, width]| width - right)
}

/// A text that is no wider than `most`, and its size: the first of these at which it has room. What has none at the last is
/// cut.
pub fn fitted(text: &str, bold: bool, most: f32, sizes: [f32; 2]) -> (String, f32) {
    let size = sizes
        .into_iter()
        .find(|size| width(text, bold) * size <= most);
    let size = size.unwrap_or(sizes[1]);
    (cut(text, bold, most / size), size)
}

/// So many letters at the end of a name stay when it is cut: two devices of one make differ only there.
const TAIL: usize = 6;

/// A name that is no wider than so many sizes of the font. It need not have words, so it is cut at any letter, and in the
/// middle.
pub fn short(text: &str, bold: bool, most: f32) -> String {
    if width(text, bold) <= most {
        return text.to_owned();
    }
    let mut last = text.char_indices().rev();
    let (begin, end) = text.split_at(last.nth(TAIL - 1).map_or(0, |(at, _)| at));
    let end = end.trim_start();
    let ends = begin.char_indices().rev().map(|(at, _)| at);
    let mut shorter = ends.map(|at| format!("{}\u{2026}{end}", begin[..at].trim_end()));
    let fits = shorter.find(|own| width(own, bold) <= most);
    fits.unwrap_or_else(|| "\u{2026}".into())
}

/// A text that is no wider than so many sizes of the font. What is too much of it is cut at a word, and "…" says so. Only if
/// the first word alone is too long it is cut at a letter.
pub fn cut(text: &str, bold: bool, most: f32) -> String {
    let fits = |text: &str| width(text, bold) <= most;
    if fits(text) {
        return text.to_owned();
    }
    let ends = |at_word: bool| {
        let ends = text.char_indices().rev();
        let ends = ends.filter(move |(_, letter)| !at_word || *letter == ' ');
        ends.map(|(end, _)| {
            // nothing hangs at the end that wants to go on
            let begin = text[..end].trim_end_matches(|own: char| !own.is_alphanumeric());
            (!begin.is_empty()).then(|| format!("{begin}\u{2026}"))
        })
    };
    let mut shorter = ends(true).chain(ends(false)).flatten();
    shorter
        .find(|own| fits(own))
        .unwrap_or_else(|| "\u{2026}".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_leave_little_free_and_figures_more() {
        let own = |text| ink(text, true).unwrap();
        let [left, right, width] = own("1:37");
        assert!(
            (0. ..0.12).contains(&left) && (0. ..0.12).contains(&right),
            "{left} {right}"
        );
        assert!((width - 3. * own("0")[2] - own(":")[2]).abs() < 1e-4);
        // all figures are equally wide, so a narrow one leaves more
        assert!(own("1")[0] > own("0")[0]);
        assert_eq!(own("Power")[0], own("P")[0]);
        assert!(ink("Power", false).unwrap()[0] > 0.);
        assert_eq!(ink("", true), None);
    }

    #[test]
    fn a_name_that_is_too_long_is_cut_at_a_word() {
        let name = "VO2 Max Mix 4 \u{d7} 3 + 2 \u{d7} 8 \u{d7} 30/30";
        assert_eq!(cut(name, true, 100.), name);
        assert_eq!(cut(name, true, 10.), "VO2 Max Mix 4 \u{d7} 3 + 2\u{2026}");
        assert_eq!(cut(name, true, 6.6), "VO2 Max Mix\u{2026}");
        assert_eq!(cut("Unbelievable", true, 0.1), "\u{2026}");
        // one word alone is cut at a letter, and what follows it does not matter
        for name in ["Unbelievable", "Unbelievable_2x20_v3 again"] {
            let own = cut(name, true, 3.);
            assert!(
                own.starts_with("Unbe") && own.ends_with('\u{2026}'),
                "{own}"
            );
            assert!(width(&own, true) <= 3.);
        }
    }

    #[test]
    fn letters_from_another_font_have_their_width() {
        // Greek, Polish and Japanese are not in this one
        for name in [
            "\u{3b1}\u{3bb}\u{3c6}\u{3b1}",
            "\u{142}\u{f3}d\u{17a}",
            "\u{5c71}\u{9053}",
        ] {
            assert!(width(name, true) >= 1.5, "{name}");
            let long = name.repeat(20);
            let own = cut(&long, true, 9.);
            assert!(
                own.ends_with('\u{2026}') && width(&own, true) <= 9.,
                "{own}"
            );
            assert!(own.chars().count() > 5);
        }
    }

    #[test]
    fn every_name_of_the_library_fits_without_a_cut() {
        for own in takeapull_store::open_library_workouts() {
            let name = own.shown_name();
            for (name, bold, most, sizes) in [
                (name.to_string(), true, 964., [104., 64.]),
                (name.to_string(), true, 278., [28., 20.]),
                (name.rest.clone(), true, 278., [28., 28.]),
            ] {
                assert_eq!(fitted(&name, bold, most, sizes).0, name, "{most}");
            }
        }
        let own = "Long Winter Tuesdays With The Club And Then Some More";
        let (cut, size) = fitted(own, false, 278., [28., 20.]);
        assert!(size == 20. && cut.ends_with('\u{2026}'), "{cut}");
    }

    #[test]
    fn a_name_that_is_too_long_keeps_its_end() {
        assert_eq!(short("Strap 2741", true, 20.), "Strap 2741");
        let cut = short("CYCLETRAINER-0123456789", true, 6.5);
        assert!(cut.starts_with("CYCL") && cut.ends_with("\u{2026}456789"));
        assert!(width(&cut, true) <= 6.5 && width(&cut, true) > 5.5);
        // two of one make stay two, and there is no space beside the dots
        let [one, other] = ["Direct Trainer 20 1A2B", "Direct Trainer 20 1A2C"];
        assert_ne!(short(one, true, 6.), short(other, true, 6.));
        assert!(!short(one, true, 6.).contains(" \u{2026}"));
        assert!(short("\u{e9}t\u{e9} \u{e0} v\u{e9}lo n\u{b0} 4", true, 4.).ends_with("n\u{b0} 4"));
        assert_eq!(short("Trainer", true, 0.1), "\u{2026}");
    }
}
