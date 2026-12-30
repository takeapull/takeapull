//! Looking for another workout: what is asked for, what has been found, and which one is in front.
use crate::feed::today::{KINDS, Offer};
use std::rc::Rc;
use takeapull_core::workout::Category;

/// The lengths that can be asked for. A workout is so long if it is by less than half of the way to the next one. The last
/// one takes all that are longer.
const LONGEST: u32 = 90;
const MINUTES: [u32; 5] = [30, 45, 60, 75, LONGEST];
const NEAR_S: u32 = 15 * 60 / 2;

/// A word in the row over the cards.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Word {
    Minutes(u32),
    /// What the numbers before it are. It cannot be chosen.
    Unit,
    /// Those from the rider's own files.
    Yours,
    Kind(Category),
}

impl Word {
    pub fn all() -> impl Iterator<Item = Self> {
        let minutes = MINUTES.into_iter().map(Self::Minutes);
        minutes
            .chain([Self::Unit, Self::Yours])
            .chain(KINDS.into_iter().map(Self::Kind))
    }

    pub fn text(self) -> String {
        match self {
            Self::Minutes(LONGEST) => format!("{LONGEST}+"),
            Self::Minutes(minutes) => minutes.to_string(),
            Self::Unit => "min".into(),
            Self::Yours => "Yours".into(),
            Self::Kind(kind) => kind.word().unwrap_or_default().into(),
        }
    }

    fn takes(self, offer: &Offer) -> bool {
        match self {
            Self::Minutes(LONGEST) => offer.duration_s + NEAR_S > 60 * LONGEST,
            Self::Minutes(minutes) => offer.duration_s.abs_diff(60 * minutes) < NEAR_S,
            Self::Unit => true,
            Self::Yours => offer.yours,
            Self::Kind(kind) => offer.kind == Some(kind),
        }
    }
}

pub struct Search {
    all: Rc<[Offer]>,
    minutes: Option<Word>,
    kind: Option<Word>,
    /// By their places among all. There is always one.
    found: Vec<usize>,
    /// The one in front, and its place among those found.
    own: Offer,
    front: Option<usize>,
    /// How many cards have gone out on the left, and how many there is room for.
    gone: f32,
    room: usize,
}

impl Search {
    /// Everything is there, and what was in front stays there.
    pub fn new(all: Rc<[Offer]>, front: &Offer, room: usize) -> Self {
        let same = |own: &Offer| same(own, front);
        let mut own = Self {
            found: (0..all.len()).collect(),
            front: all.iter().position(same),
            own: front.clone(),
            all,
            minutes: None,
            kind: None,
            gone: 0.,
            room,
        };
        own.centre();
        own
    }

    /// The words of the row. "Yours" is there only if there is one.
    pub fn words(&self) -> impl Iterator<Item = Word> {
        let has_own = self.all.iter().any(|own| own.yours);
        Word::all().filter(move |own| has_own || *own != Word::Yours)
    }

    /// How many there are to look through.
    pub fn whole(&self) -> usize {
        self.all.len()
    }

    /// How many have been found.
    pub fn count(&self) -> usize {
        self.found.len()
    }

    pub fn get(&self, place: usize) -> Option<&Offer> {
        self.all.get(*self.found.get(place)?)
    }

    pub fn own(&self) -> &Offer {
        &self.own
    }

    pub fn front(&self) -> Option<usize> {
        self.front
    }

    pub fn gone(&self) -> f32 {
        self.gone
    }

    pub fn chosen(&self, word: Word) -> bool {
        [self.minutes, self.kind].contains(&Some(word))
    }

    /// Only one kind is there, so nobody has to say which.
    pub fn one_kind(&self) -> bool {
        self.kind.is_some()
    }

    /// What is asked for after this word has been pressed. A length takes the place of another one, and so does a kind.
    fn asked(&self, word: Word) -> [Option<Word>; 2] {
        let mut asked = [self.minutes, self.kind];
        let own = match word {
            Word::Minutes(_) => &mut asked[0],
            Word::Kind(_) | Word::Yours => &mut asked[1],
            Word::Unit => return asked,
        };
        *own = (*own != Some(word)).then_some(word);
        asked
    }

    /// The places of all that are what is asked for.
    fn find(&self, asked: [Option<Word>; 2]) -> impl Iterator<Item = usize> {
        let is = move |i: &usize| {
            let mut asked = asked.iter().flatten();
            asked.all(|word| word.takes(&self.all[*i]))
        };
        (0..self.all.len()).filter(is)
    }

    /// Whether there is anything to see after this word has been pressed.
    pub fn can_choose(&self, word: Word) -> bool {
        self.find(self.asked(word)).next().is_some()
    }

    /// Asks for this, or no longer. What would leave nothing cannot be asked for.
    pub fn choose(&mut self, word: Word) {
        if !self.can_choose(word) {
            return;
        }
        let asked = self.asked(word);
        [self.minutes, self.kind] = asked;
        self.found = self.find(asked).collect();
        let same = |i: &usize| same(&self.all[*i], &self.own);
        self.front = self.found.iter().position(same);
        match self.front {
            None => self.pick(0),
            Some(_) => self.centre(),
        }
    }

    /// The same search among others. This one is in front if it is there, or else what stands in its place now. None if
    /// nothing is left of what was asked for.
    pub fn renewed(mut self, all: Rc<[Offer]>, front: Option<&Offer>) -> Option<Self> {
        self.all = all;
        self.found = self.find([self.minutes, self.kind]).collect();
        let last = self.found.len().checked_sub(1)?;
        let is_front = |i: &usize| front.is_some_and(|own| same(own, &self.all[*i]));
        let own = self.found.iter().position(is_front);
        self.pick(own.unwrap_or(self.front.unwrap_or(0).min(last)));
        Some(self)
    }

    /// The next one, or the one before.
    pub fn go(&mut self, by: i32) {
        let last = self.found.len().saturating_sub(1);
        let next = |own: usize| own.saturating_add_signed(by as isize).min(last);
        self.pick(self.front.map_or(0, next));
    }

    /// So many rows of cards further. The one in front keeps its place in the row as long as there are others.
    pub fn page(&mut self, by: i32) {
        self.gone += (by * self.room as i32) as f32;
        self.go(by * self.room as i32);
    }

    /// This one comes in front. The row moves no farther than it must for it to be seen.
    pub fn pick(&mut self, place: usize) {
        let Some(own) = self.get(place) else {
            return self.scroll(0.);
        };
        (self.own, self.front) = (own.clone(), Some(place));
        let first = (place + 1).saturating_sub(self.room);
        // whole cards from the left again, however far they have been moved
        self.gone = self.gone.round().clamp(first as f32, place as f32);
        self.scroll(0.);
    }

    /// The row goes to the left by so many cards.
    pub fn scroll(&mut self, by: f32) {
        let most = self.found.len().saturating_sub(self.room);
        self.gone = (self.gone + by).clamp(0., most as f32);
    }

    /// The one in front has others on both sides, if there are any.
    fn centre(&mut self) {
        self.gone = self.front.unwrap_or(0).saturating_sub(self.room / 2) as f32;
        self.scroll(0.);
    }
}

fn same(a: &Offer, b: &Offer) -> bool {
    a.workout == b.workout
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::feed::{script::workout, today};
    use takeapull_core::workout::{Origin, Scaling, Step, StepRole, TargetKind, Workout};

    fn search() -> Search {
        search_in(library())
    }

    fn library() -> Rc<[Offer]> {
        let library = takeapull_store::open_library_workouts();
        today::all(&library, false, Scaling::new(270))
    }

    fn search_in(all: Rc<[Offer]>) -> Search {
        let today = workout("th-delta-60-3x9").unwrap();
        Search::new(all, &Offer::new(&today, Scaling::new(270), ""), 5)
    }

    fn name(own: &Search) -> String {
        own.own().name.to_string()
    }

    fn place(own: &Search) -> usize {
        let place = own.front().unwrap();
        assert_eq!(own.get(place).unwrap().name, own.own().name);
        place
    }

    #[test]
    fn it_begins_with_everything_around_what_was_in_front() {
        let own = search();
        let all = takeapull_store::open_library_workouts().len();
        assert_eq!((own.count(), own.whole()), (all, all));
        assert_eq!(name(&own), "Threshold 3 \u{d7} 9 min");
        assert_eq!(own.gone(), place(&own) as f32 - 2.);
    }

    #[test]
    fn it_finds_what_is_asked_for_and_nothing_else() {
        let mut own = search();
        let sweet = Word::Kind(Category::SweetSpot);
        own.choose(sweet);
        assert_eq!((own.count(), place(&own), own.gone()), (30, 0, 0.));
        own.choose(Word::Minutes(45));
        assert_eq!(own.count(), 8);
        assert!((0..8).all(|i| own.get(i).unwrap().duration_s == 2700));
        // no sweet spot is as short as that, and then it cannot be asked for
        let half = Word::Minutes(30);
        assert!(!own.can_choose(half) && own.can_choose(Word::Minutes(60)));
        own.choose(half);
        assert!(own.count() == 8 && !own.chosen(half));
        // once more, and it is not asked for
        own.choose(Word::Minutes(45));
        assert_eq!((own.count(), own.chosen(sweet)), (30, true));
        assert!(!own.can_choose(half));
        own.choose(sweet);
        assert_eq!(own.count(), own.whole());
        // the last length has no end
        let lengths = MINUTES.map(|minutes| {
            let mut own = search();
            own.choose(Word::Minutes(minutes));
            own.count()
        });
        assert_eq!(lengths, [2, 66, 72, 41, 51]);
    }

    /// The library with some of the rider's own, of so many minutes.
    fn with_own(minutes: &[u32]) -> Rc<[Offer]> {
        let mut all = library().to_vec();
        for (i, minutes) in minutes.iter().enumerate() {
            let mut own = Workout::new(Origin::ImportedZwo);
            own.name = Some(format!("Own {i}"));
            own.push(Step::steady(
                StepRole::Work,
                60 * minutes,
                TargetKind::PctFtp,
                60.,
            ));
            let own = Offer::new(&own, Scaling::new(270), "");
            all.insert(i, Offer { yours: true, ..own });
        }
        all.into()
    }

    #[test]
    fn yours_is_the_first_kind_and_only_there_if_it_holds_something() {
        let words = |own: &Search| own.words().map(Word::text).collect::<Vec<_>>();
        let own = search();
        assert!(!words(&own).contains(&"Yours".into()) && !own.can_choose(Word::Yours));
        let mut own = search_in(with_own(&[30, 45, 61]));
        assert_eq!(words(&own)[5..8], ["min", "Yours", "Recovery"]);
        assert_eq!(words(&own).len(), words(&search()).len() + 1);
        own.choose(Word::Yours);
        assert_eq!(
            (own.count(), place(&own), name(&own)),
            (3, 0, "Own 0".into())
        );
        // a length finds them like all others, and another kind takes the place of this one
        own.choose(Word::Minutes(60));
        assert_eq!((own.count(), name(&own)), (1, "Own 2".into()));
        own.choose(Word::Minutes(60));
        own.choose(Word::Kind(Category::Tempo));
        assert!(!own.own().yours && !own.chosen(Word::Yours));
        own.choose(Word::Minutes(30));
        own.choose(Word::Kind(Category::Tempo));
        assert_eq!(own.count(), 3);
    }

    #[test]
    fn a_search_goes_on_when_something_comes_or_goes() {
        let mut own = search_in(with_own(&[30, 45, 60]));
        own.choose(Word::Yours);
        own.go(1);
        assert_eq!(name(&own), "Own 1");
        let gone = own.own().clone();
        let less = |place: usize| {
            let mut all = with_own(&[30, 45, 60]).to_vec();
            all.remove(place);
            Rc::from(all)
        };
        // the next one comes in its place, and that is the one before if it was the last
        let mut own = own.renewed(less(1), None).unwrap();
        assert_eq!((own.count(), name(&own)), (2, "Own 2".into()));
        assert!(own.chosen(Word::Yours));
        own.pick(1);
        let own = own.renewed(with_own(&[30]), None).unwrap();
        assert_eq!((own.count(), name(&own)), (1, "Own 0".into()));
        let own = own.renewed(with_own(&[30, 45, 60]), Some(&gone)).unwrap();
        assert_eq!((own.count(), name(&own)), (3, "Own 1".into()));
        assert!(own.renewed(library(), None).is_none());
    }

    #[test]
    fn no_word_ever_leaves_an_empty_row() {
        let all = library();
        for first in Word::all() {
            for second in Word::all() {
                let mut own = search_in(all.clone());
                own.choose(first);
                let (can, before) = (own.can_choose(second), own.count());
                own.choose(second);
                assert!(own.count() > 0 && own.front().is_some());
                assert!(can || own.count() == before, "{second:?} after {first:?}");
            }
        }
    }

    #[test]
    fn a_page_is_a_row_of_cards_and_ends_at_the_ends() {
        let mut own = search();
        let (before, gone) = (place(&own), own.gone());
        own.page(1);
        assert_eq!((place(&own), own.gone()), (before + 5, gone + 5.));
        own.page(-1);
        assert_eq!((place(&own), own.gone()), (before, gone));
        let last = own.count() - 1;
        for _ in 0..60 {
            own.page(1);
            assert!((own.gone()..=own.gone() + 4.).contains(&(place(&own) as f32)));
        }
        assert_eq!((place(&own), own.gone()), (last, last as f32 - 4.));
        for _ in 0..60 {
            own.page(-1);
        }
        assert_eq!((place(&own), own.gone()), (0, 0.));
    }

    #[test]
    fn what_is_in_front_stays_there_if_it_is_what_is_asked_for() {
        let mut own = search();
        own.choose(Word::Minutes(60));
        assert_eq!(name(&own), "Threshold 3 \u{d7} 9 min");
    }

    #[test]
    fn the_one_in_front_can_always_be_seen() {
        let mut own = search();
        own.choose(Word::Minutes(45));
        let count = own.count();
        let seen = |own: &Search| (own.gone()..=own.gone() + 4.).contains(&(place(own) as f32));
        own.pick(0);
        assert_eq!(own.gone(), 0.);
        for i in 0..count + 3 {
            assert!(place(&own) == i.min(count - 1) && seen(&own));
            own.go(1);
        }
        assert_eq!(own.gone(), count as f32 - 5.);
        own.go(-1);
        assert_eq!((place(&own), own.gone()), (count - 2, count as f32 - 5.));
        // moved away by hand, and back with the next key
        own.scroll(-7.3);
        assert!(!seen(&own));
        own.go(-1);
        assert!(place(&own) == count - 3 && seen(&own) && own.gone().fract() == 0.);
        own.scroll(1e6);
        assert_eq!(own.gone(), count as f32 - 5.);
        own.go(-1000);
        assert_eq!((place(&own), own.gone()), (0, 0.));
    }
}
