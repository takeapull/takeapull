//! The row of cards on the first screen, and the row of words over it when somebody looks for something.
use super::{
    places::FirstPlaces,
    search::{Search, Word},
};
use crate::{
    feed::today::Offer,
    graph::{self, Axis, Look},
    ink,
    places::{Fit, Places},
    rows::update,
    ui,
};
use slint::{ModelRc, SharedString, VecModel};
use std::rc::Rc;

/// The rows stay the same ones, so that what has the keyboard keeps it and only what changes is made anew.
#[derive(Default)]
pub struct Strip {
    cards: Rc<VecModel<ui::Card>>,
    words: Rc<VecModel<ui::SearchWord>>,
}

/// The cards there are, and how the row stands.
pub struct Cards<'a> {
    pub get: &'a dyn Fn(usize) -> Option<&'a Offer>,
    pub count: usize,
    pub front: Option<usize>,
    /// How many cards have gone out on the left.
    pub gone: f32,
    /// Whether they say what kind of work they are.
    pub kinds: bool,
    /// They are those of the library, and say how it is ridden and how much it asks.
    pub library: bool,
}

/// `Rising · load 99`, and `Load 99` where the name says how it is ridden.
fn way(offer: &Offer) -> String {
    let load = offer.load.map(|own| format!("load {own:.0}"));
    match (offer.name.way, load) {
        (Some(way), Some(load)) => format!("{way} \u{b7} {load}"),
        (Some(way), None) => way.into(),
        (None, Some(load)) => load.replacen('l', "L", 1),
        (None, None) => String::new(),
    }
}

impl Strip {
    pub fn new(first: &ui::First<'_>) -> Self {
        let own = Self::default();
        first.set_cards(ModelRc::from(own.cards.clone()));
        first.set_words(ModelRc::from(own.words.clone()));
        own
    }

    /// `beside`: how much more of the window there is on either side of the design.
    pub fn show(&self, own: &FirstPlaces, p: &Places, fit: Fit, beside: f32, cards: &Cards<'_>) {
        let look = Look {
            pen: p.thin,
            column: graph::NARROW,
            stand: 1.,
            over: 0.,
            head: 0.,
            free: p.thin.weight / 2.,
        };
        // only as many as can be seen, each always in the same row of the model
        let rows = ((own.width + 2. * beside) / own.pitch) as usize + 2;
        let rows = rows.min(cards.count);
        let first = cards.gone - 1. - (own.card.x + beside) / own.pitch;
        let first = (first.ceil().max(0.) as usize).min(cards.count - rows);
        let mut shown = vec![ui::Card::default(); rows];
        for place in first..first + rows {
            let Some(offer) = (cards.get)(place) else {
                continue;
            };
            let front = cards.front == Some(place);
            let name = if cards.kinds {
                offer.name.to_string()
            } else {
                offer.name.rest.clone()
            };
            // as wide as it is in front, so that this does not change its size
            let (name, size) = ink::fitted(&name, true, own.card_name_most, own.card_name_sizes);
            let area = if cards.library {
                own.card_there
            } else {
                own.card
            };
            let axis = Axis::new(area, own.card_percent, &offer.plan, look);
            let line = graph::planned(&offer.plan, &axis).line(&axis);
            let left = (place as f32 - cards.gone) * own.pitch;
            let ends = [own.card.x + left, own.card.x + left + own.card.width];
            shown[place % rows] = ui::Card {
                line: fit.stroke(&line, p.thin.weight),
                left: left * fit.px,
                place: place as i32,
                reason: offer.reason.into(),
                time: slint::format!("{} min", offer.minutes()),
                name: name.into(),
                size: size * fit.px,
                way: if cards.library {
                    way(offer)
                } else {
                    String::new()
                }
                .into(),
                front,
                held: cards.front.unwrap_or(0) == place,
                // it goes on beyond the edge, and so does the row
                cut: ends[0] < own.edges[0] - 0.5 || ends[1] > own.edges[1] + 0.5,
            };
        }
        update(&self.cards, shown);
    }

    /// From edge to edge, with equal distances between the words.
    pub fn show_words(&self, own: &FirstPlaces, fit: Fit, search: &Search) {
        let words: Vec<_> = search
            .words()
            .map(|word| (word, word.text(), search.chosen(word)))
            .collect();
        let width = |text: &str, bold| ink::width(text, bold) * own.word;
        let widths: Vec<_> = words.iter().map(|(_, text, on)| width(text, *on)).collect();
        // before every word but the first
        let gaps: Vec<_> = words
            .windows(2)
            .map(|pair| match (pair[0].0, pair[1].0) {
                (_, Word::Unit) => own.words.unit_gap,
                (Word::Unit, _) => own.words.kinds_gap,
                _ => 1.,
            })
            .collect();
        // the unit is so near that it keeps its distance from the plate before it
        let plates = words.windows(2).map(|pair| match (pair[0].2, pair[1].0) {
            (true, Word::Unit) => own.words.beside,
            _ => 0.,
        });
        let plates: Vec<_> = plates.collect();
        let taken = widths.iter().chain(&plates).sum::<f32>();
        let gap = (own.words.right - own.words.left - taken) / gaps.iter().sum::<f32>();
        let mut left = own.words.left;
        let gaps = gaps.iter().zip(&plates);
        let gaps = gaps.map(|(share, plate)| gap * share + plate).chain([0.]);
        let shown = words.iter().zip(&widths).zip(gaps);
        let shown = shown.map(|(((word, text, on), width), after)| {
            let shown = ui::SearchWord {
                choice: ui::Choice {
                    text: SharedString::from(text),
                    left: left * fit.px,
                    width: width * fit.px,
                    chosen: *on,
                },
                unit: *word == Word::Unit,
                waits: !search.can_choose(*word),
            };
            left += width + after;
            shown
        });
        update(&self.words, shown.collect());
    }
}
