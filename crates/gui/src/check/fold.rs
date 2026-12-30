//! Text in lines: Slint draws one line and breaks none.
use crate::ink;

/// With one of these at its end a line stops in the middle of a phrase.
const LEANS: [&str; 19] = [
    "a", "an", "the", "to", "of", "and", "or", "but", "in", "on", "at", "for", "it", "its", "is",
    "your", "this", "that", "let",
];
/// How good it is for a line to end after a comma, a colon, a full stop or a question mark, and how bad after one of the
/// words above: shares of the length that a line may have.
const RESTS: f32 = 0.15;
const HANGS: f32 = 0.1;
/// They stay on the line of their number.
const UNITS: [&str; 7] = ["W", "%", "s", "ms", "rpm", "km/h", "times"];

/// The words of a text. A number and its unit are one.
fn words(text: &str) -> Vec<String> {
    let mut words: Vec<String> = Vec::new();
    for word in text.split_whitespace() {
        let is_unit = UNITS.contains(&word.trim_end_matches(','));
        match words.last_mut() {
            Some(number) if is_unit && number.ends_with(|own: char| own.is_ascii_digit()) => {
                *number = format!("{number} {word}");
            }
            _ => words.push(word.into()),
        }
    }
    words
}

/// The words in lines that are no longer than so many sizes of the font, in as few as there can be. Of all ways to do that it
/// is the one with the shortest longest line, where a pause in the sentence is worth a little length and a torn phrase costs
/// some. A word that is longer than a line has one of its own.
pub fn fold(text: &str, bold: bool, most: f32) -> Vec<String> {
    let words = words(text);
    // how long the lines are that begin with each word, from those of one word on
    let begins = (0..words.len()).map(|from| {
        let mut long = Vec::new();
        for to in from + 1..=words.len() {
            let own = ink::width(&words[from..to].join(" "), bold);
            if own > most && to > from + 1 {
                break;
            }
            long.push(own);
        }
        long
    });
    let long: Vec<_> = begins.collect();
    let mut needs = vec![0; words.len() + 1];
    for from in (0..words.len()).rev() {
        needs[from] = 1 + needs[from + long[from].len()];
    }
    let ways = Ways {
        words,
        long,
        needs,
        most,
    };
    let ends = ways
        .best(0, ways.needs[0], 0.)
        .map_or(Vec::new(), |own| own.1);
    let begins = std::iter::once(0).chain(ends.iter().copied());
    let lines = begins.zip(&ends);
    lines
        .map(|(from, to)| ways.words[from..*to].join(" "))
        .collect()
}

struct Ways {
    words: Vec<String>,
    long: Vec<Vec<f32>>,
    /// So many lines the words from each one on need at least.
    needs: Vec<usize>,
    most: f32,
}

impl Ways {
    /// What the words from this one on cost in exactly so many lines, and where these end. `longest`: of the lines before it.
    fn best(&self, from: usize, lines: usize, longest: f32) -> Option<(f32, Vec<usize>)> {
        if lines == 0 {
            return (from == self.words.len()).then_some((longest, Vec::new()));
        }
        let mut best: Option<(f32, Vec<usize>)> = None;
        for (i, long) in self.long.get(from)?.iter().enumerate() {
            let to = from + i + 1;
            if self.needs[to] >= lines {
                continue;
            }
            let Some((cost, mut ends)) = self.best(to, lines - 1, longest.max(*long)) else {
                continue;
            };
            let cost = cost + if lines > 1 { self.end(to - 1) } else { 0. };
            if best.as_ref().is_none_or(|own| cost < own.0) {
                ends.insert(0, to);
                best = Some((cost, ends));
            }
        }
        best
    }

    /// What it costs that a line ends with this word.
    fn end(&self, word: usize) -> f32 {
        let own = &self.words[word];
        if own.ends_with([',', ':', '.', '?']) {
            -RESTS * self.most
        } else if LEANS.contains(&own.to_lowercase().as_str()) {
            HANGS * self.most
        } else {
            0.
        }
    }
}

/// The same, where every sentence begins on a line of its own, and what follows a line break too.
pub fn fold_sentences(text: &str, bold: bool, most: f32) -> Vec<String> {
    sentences(text, bold, most).concat()
}

/// The last sentences of it, as many as so many lines have room for. What there is to do stands at the end.
pub fn fold_last(text: &str, bold: bool, most: f32, lines: usize) -> Vec<String> {
    let mut own = sentences(text, bold, most);
    while own.len() > 1 && own.iter().map(Vec::len).sum::<usize>() > lines {
        own.remove(0);
    }
    own.concat()
}

/// The lines of every sentence.
fn sentences(text: &str, bold: bool, most: f32) -> Vec<Vec<String>> {
    let mut out: Vec<Vec<String>> = Vec::new();
    for own in text.lines().flat_map(|own| own.split_inclusive(". ")) {
        let lines = fold(own, bold, most);
        match out.last_mut() {
            Some(before) if !before.last().is_some_and(|own| own.ends_with('.')) => {
                before.extend(lines);
            }
            _ => out.push(lines),
        }
    }
    out
}

/// In lines that are as full as they can be. All but the first may have another length.
pub fn fold_within(text: &str, bold: bool, [first, rest]: [f32; 2]) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for word in words(text) {
        let most = if lines.len() > 1 { rest } else { first };
        if let Some(line) = lines.last_mut() {
            let longer = format!("{line} {word}");
            if ink::width(&longer, bold) <= most {
                *line = longer;
                continue;
            }
        }
        lines.push(word);
    }
    lines
}
