//! Rows of things on the screen that are all alike.
use crate::{ink, places::Fit, ui};
use slint::{Model, VecModel};

/// Changes only the rows that are not as they should be: what has the keyboard keeps it, and only what changes is made
/// anew.
pub fn update<T: Clone + PartialEq + 'static>(model: &VecModel<T>, rows: Vec<T>) {
    while model.row_count() > rows.len() {
        model.remove(model.row_count() - 1);
    }
    for (i, row) in rows.into_iter().enumerate() {
        match model.row_data(i) {
            Some(own) if own == row => {}
            Some(_) => model.set_row_data(i, row),
            None => model.push(row),
        }
    }
}

/// How some words stand in a row, of which one can be chosen.
#[derive(Clone, Copy, Debug)]
pub struct Row {
    /// Where the ink of the first one begins, and how much is between two of them.
    pub left: f32,
    pub gap: f32,
    pub size: f32,
}

impl Row {
    pub fn choices(self, words: &[&str], chosen: Option<usize>, fit: Fit) -> Vec<ui::Choice> {
        let mut left = self.left;
        let choices = words.iter().enumerate().map(|(i, word)| {
            let chosen = chosen == Some(i);
            let width = ink::width(word, chosen) * self.size;
            let own = left;
            left += width + self.gap;
            ui::Choice {
                text: (*word).into(),
                left: own * fit.px,
                width: width * fit.px,
                chosen,
            }
        });
        choices.collect()
    }

    /// The same around a middle.
    pub fn centred(self, words: &[&str], chosen: usize, fit: Fit) -> Vec<ui::Choice> {
        let widths = words.iter().enumerate();
        let widths = widths.map(|(i, word)| ink::width(word, i == chosen) * self.size);
        let whole = widths.sum::<f32>() + self.gap * (words.len() as f32 - 1.);
        let left = self.left - whole / 2.;
        Self { left, ..self }.choices(words, Some(chosen), fit)
    }
}
