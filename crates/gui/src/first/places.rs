//! What `ui/layout.slint` says of the first screen, in pixels of the design.
use crate::{ink, places::Box, ui};
use slint::ComponentHandle;

/// The row of words over the cards.
#[derive(Clone, Copy, Debug)]
pub struct Row {
    pub left: f32,
    pub right: f32,
    /// Between the numbers and what they are, and between that and the kinds, in distances between two words.
    pub unit_gap: f32,
    pub kinds_gap: f32,
    /// How much wider on either side a word is with its plate.
    pub beside: f32,
}

/// How wide a key is. One with a long word is wider than the others.
#[derive(Clone, Copy, Debug)]
pub struct Key {
    pub width: f32,
    /// The longest word for that width, and the room beside a longer one.
    pub most: f32,
    pub beside: f32,
    pub size: f32,
}

impl Key {
    pub fn read(ui: &ui::App) -> Self {
        let (keys, tokens) = (ui.global::<ui::Layout>(), ui.global::<ui::Tokens>());
        let px = tokens.get_px();
        Self {
            width: keys.get_key_width() / px,
            most: keys.get_key_most() / px,
            beside: tokens.get_key() / px,
            size: tokens.get_word() / px,
        }
    }

    pub fn width(&self, text: &str) -> f32 {
        let word = ink::width(text, true) * self.size;
        if word <= self.most {
            self.width
        } else {
            word + 2. * self.beside
        }
    }
}

#[derive(Clone, Debug)]
pub struct FirstPlaces {
    pub width: f32,
    pub workout: Box,
    pub percent: f32,
    /// How long a name may be, and its sizes.
    pub name_most: f32,
    pub name_sizes: [f32; 2],
    pub key: Key,

    /// The line of the first card, how far it is to the next one, and the edges between which a card is whole.
    pub card: Box,
    /// The same in the library, where it has less room under the words.
    pub card_there: Box,
    pub pitch: f32,
    pub edges: [f32; 2],
    pub card_percent: f32,
    pub card_name_most: f32,
    pub card_name_sizes: [f32; 2],
    pub words: Row,
    pub word: f32,

    /// The size of a line, how far it may go under the ruler and at the foot, and what lies on either side of a point in it.
    pub note: f32,
    pub reason_most: f32,
    pub said_most: f32,
    pub name_gap: f32,
}

impl FirstPlaces {
    pub fn read(ui: &ui::App) -> Self {
        let (layout, tokens) = (ui.global::<ui::FirstLayout>(), ui.global::<ui::Tokens>());
        let px = tokens.get_px();
        let [large, mid, note, small] = [
            tokens.get_large(),
            tokens.get_mid(),
            tokens.get_note(),
            tokens.get_small(),
        ]
        .map(|size| size / px);
        let workout = Box::read(layout.get_workout(), px);
        let words = Box::read(layout.get_words(), px);
        let card = Box::read(layout.get_card_line(), px);
        let peak = layout.get_card_peak() / px;
        Self {
            width: ui.global::<ui::Layout>().get_width() / px,
            workout,
            percent: layout.get_workout_percent() / px,
            name_most: layout.get_name_most() / px,
            name_sizes: [large, mid],
            key: Key::read(ui),
            card,
            card_there: Box {
                y: peak,
                height: card.y + card.height - peak,
                ..card
            },
            pitch: layout.get_card() / px,
            edges: [workout.x, workout.x + workout.width],
            card_percent: layout.get_card_percent() / px,
            card_name_most: layout.get_card_name_most() / px,
            card_name_sizes: [note, small],
            words: Row {
                left: words.x,
                right: words.x + words.width,
                unit_gap: layout.get_unit_gap(),
                kinds_gap: layout.get_kinds_gap(),
                beside: ui.global::<ui::Layout>().get_choice_beside() / px,
            },
            word: note,
            note,
            reason_most: layout.get_reason_most() / px,
            said_most: layout.get_said_most() / px,
            name_gap: ui.global::<ui::Layout>().get_name_gap() / px,
        }
    }

    /// How many cards are there as a whole.
    pub fn room(&self) -> usize {
        let last = self.edges[1] - self.card.x - self.card.width;
        (last / self.pitch) as usize + 1
    }
}
