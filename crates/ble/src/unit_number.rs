//! Whether a text may tell one unit of a model from the next: a serial number,
//! an address, or the number in what a device calls itself on the air. The rule
//! stands here once, for what a device says of itself and for what a rider types.
//!
//! Names on the air are like "Van Rysel D500 1234": the model, then the number
//! that tells one unit from the next.

/// The words of `text`: letters and digits, without what is between them.
pub fn words(text: &str) -> impl Iterator<Item = &str> {
    let words = text.split(|c: char| !c.is_alphanumeric());
    words.filter(|own| !own.is_empty())
}

/// The number at the end of `name`, if its last word may be one.
pub fn number_of(name: &str) -> Option<&str> {
    let is_hex = |own: &str| own.len() >= 4 && own.chars().all(|c| c.is_ascii_hexdigit());
    let last = words(name).last();
    last.filter(|own| may_be_a_number(own) || is_hex(own))
}

/// Whether a word may tell one unit from the next: four characters or more
/// with a digit. Letters and up to three digits, as in "HRM200", are a model,
/// unless all of them can be hexadecimal, as in "D500".
pub fn may_be_a_number(word: &str) -> bool {
    let letters = word.trim_end_matches(|c: char| c.is_ascii_digit());
    let is_model = word.len() - letters.len() <= 3
        && letters.chars().all(char::is_alphabetic)
        && !letters.chars().all(|c| c.is_ascii_hexdigit());
    word.chars().count() >= 4 && word.contains(|c: char| c.is_ascii_digit()) && !is_model
}

/// Whether there is a number in `text` that is too long for a model, whatever
/// the device is called: five digits in a row, or six hexadecimal ones with a
/// digit among them. In groups they are one number from six and eight on.
pub fn has_number(text: &str) -> bool {
    let has_digit = |own: &str| own.contains(|c: char| c.is_ascii_digit());
    let runs = |text: &str, decimal: usize, hex: usize| {
        let mut digits = text.split(|c: char| !c.is_ascii_digit());
        let mut hexes = text.split(|c: char| !c.is_ascii_hexdigit());
        digits.any(|own| own.len() >= decimal)
            || hexes.any(|own| own.len() >= hex && has_digit(own))
    };
    let separates = |c: char| c.is_whitespace() || matches!(c, '-' | ':' | '_');
    // In groups of one length, as addresses are written, also between dots: the
    // parts of a version seldom are.
    let groups: Vec<&str> = text.split(|c| separates(c) || c == '.').collect();
    let is_hex = |own: &str| own.len() >= 2 && own.chars().all(|c| c.is_ascii_hexdigit());
    let mut alike = groups.chunk_by(|a, b| a.len() == b.len() && is_hex(a) && is_hex(b));
    runs(text, 5, 6)
        || runs(&text.replace(separates, ""), 6, 8)
        || alike.any(|own| own.len() > 1 && own.concat().len() >= 8)
}
