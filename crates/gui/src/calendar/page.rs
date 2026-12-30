//! Which days are on the page and which one is in hand.
use crate::diary::{Diary, Entry, Ride, monday};
use chrono::{Days, NaiveDate};
use std::rc::Rc;
use takeapull_store::Scheduled;

/// The weeks on the page, and how many of them are before this one.
pub const WEEKS: u64 = 5;
const BEFORE: u64 = 3;
/// So many weeks go when the page is turned, and one of them stays.
const TURN: i32 = WEEKS as i32 - 1;

/// What can be asked for on the calendar.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ask {
    /// The day at this place on the page. Once more, and it is the next thing on that day, or if there is only one what Enter
    /// does with it.
    Pick(usize),
    /// So many days further, through everything that is on a day.
    Days(i32),
    /// The day so many weeks further.
    Weeks(i32),
    /// So many pages further.
    Page(i32),
    /// The page goes on by a part of a week, or as much as the window is scrolled.
    Scroll(f32),
    Today,
    Enter,
    /// Takes the workout off its day, or puts it back.
    Remove,
}

/// Where the calendar leads to.
#[derive(Clone, Debug)]
pub enum Door {
    Ride(Rc<Ride>),
    /// Looking for a workout for this day, with this one in front if there is one.
    Library(NaiveDate),
}

#[derive(Default)]
pub struct Page {
    /// The first day on the page.
    pub from: NaiveDate,
    pub chosen: NaiveDate,
    /// Which of the things on that day is in hand.
    pub place: usize,
    /// What was planned before something was taken off the chosen day or put on it: the days and what was on them. The day
    /// that was in hand then is the first.
    undo: Vec<(NaiveDate, Option<Scheduled>)>,
    /// How far the page has been moved toward the next week, in weeks.
    scrolled: f32,
}

impl Page {
    /// Opens on the next day for which something is planned, or on today.
    pub fn open(&mut self, diary: &mut Diary, ftp: u32) {
        diary.refresh();
        self.from = home(diary);
        let next = diary.next(ftp).map(|own| own.0);
        self.choose(next.unwrap_or(diary.today()), diary);
        // it may stand after a ride of this day
        self.place = planned(&diary.on(self.chosen, ftp)).unwrap_or(0);
    }

    /// Something else is on the days than before.
    pub fn renew(&mut self) {
        self.undo.clear();
    }

    /// Whether the plan of the day in hand has just been changed, and can be what it was.
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    /// Nothing lies before this page.
    pub fn is_first(&self, diary: &Diary) -> bool {
        self.from <= least(diary)
    }

    pub fn ask(&mut self, ask: Ask, diary: &mut Diary, ftp: u32) -> Option<Door> {
        if !matches!(ask, Ask::Scroll(_)) {
            self.scrolled = 0.;
        }
        let entries = diary.on(self.chosen, ftp);
        match ask {
            Ask::Pick(place) => {
                let day = self.from + Days::new(place as u64);
                if day != self.chosen {
                    self.choose(day, diary);
                } else if entries.len() > 1 {
                    self.place = (self.place + 1) % entries.len();
                } else {
                    return self.door(&entries, diary);
                }
            }
            Ask::Days(by) => {
                let place = self.place as i32 + by.signum();
                if (0..entries.len() as i32).contains(&place) {
                    self.place = place as usize;
                    return None;
                }
                self.choose(later(self.chosen, by), diary);
                // from the one side the first of them comes first, and from the other the last
                let last = diary.on(self.chosen, ftp).len().saturating_sub(1);
                self.place = if by < 0 { last } else { 0 };
            }
            Ask::Weeks(by) => self.choose(later(self.chosen, 7 * by), diary),
            Ask::Page(by) => self.go_on(TURN * by, diary),
            Ask::Scroll(by) => {
                self.scrolled += by;
                let weeks = self.scrolled.trunc();
                self.scrolled -= weeks;
                self.go_on(weeks as i32, diary);
            }
            Ask::Today => {
                self.from = home(diary);
                self.choose(diary.today(), diary);
            }
            Ask::Enter if self.is_missed(&entries, diary) => {
                let (day, today) = (self.chosen, diary.today());
                let own = diary.put(day, None);
                let before = diary.put(today, own.clone());
                self.choose(today, diary);
                self.undo = vec![(day, own), (today, before)];
                self.place = planned(&diary.on(today, ftp)).unwrap_or(0);
            }
            Ask::Enter => return self.door(&entries, diary),
            Ask::Remove if self.can_undo() => {
                let before = std::mem::take(&mut self.undo);
                self.choose(before[0].0, diary);
                for (day, own) in before {
                    diary.put(day, own);
                }
                self.place = planned(&diary.on(self.chosen, ftp)).unwrap_or(0);
            }
            Ask::Remove => {
                if matches!(entries.get(self.place), Some(Entry::Planned(_))) {
                    self.undo = vec![(self.chosen, diary.put(self.chosen, None))];
                    self.place = 0;
                }
            }
        }
        None
    }

    /// Whether what is in hand was planned for a day that is over.
    pub fn is_missed(&self, entries: &[Entry], diary: &Diary) -> bool {
        let planned = matches!(entries.get(self.place), Some(Entry::Planned(_)));
        planned && self.chosen < diary.today()
    }

    /// The name of what is planned for today and would go if what was missed came there.
    pub fn replaces(&self, entries: &[Entry], diary: &mut Diary, ftp: u32) -> Option<String> {
        if !self.is_missed(entries, diary) {
            return None;
        }
        let today = diary.on(diary.today(), ftp);
        match today.get(planned(&today)?)? {
            Entry::Planned(offer) => Some(offer.name.to_string()),
            Entry::Ridden(_) => None,
        }
    }

    /// Where Enter leads to from the day in hand.
    fn door(&self, entries: &[Entry], diary: &Diary) -> Option<Door> {
        match entries.get(self.place) {
            Some(Entry::Ridden(ride)) => Some(Door::Ride(ride.clone())),
            _ if self.chosen >= diary.today() => Some(Door::Library(self.chosen)),
            _ => None,
        }
    }

    /// Takes a day in hand, and the first thing on it. The page goes no further than it must for it to be there.
    fn choose(&mut self, day: NaiveDate, diary: &Diary) {
        let day = day.max(least(diary));
        if day != self.chosen {
            self.undo.clear();
        }
        (self.chosen, self.place) = (day, 0);
        let last = Days::new(7 * (WEEKS - 1));
        self.from = self.from.clamp(monday(day) - last, monday(day));
    }

    /// The day in hand stays on the page, and goes on with it if it has to.
    fn go_on(&mut self, by: i32, diary: &Diary) {
        self.from = later(self.from, 7 * by).max(least(diary));
        let mut day = self.chosen;
        while day < self.from {
            day = day + Days::new(7);
        }
        while day >= self.from + Days::new(7 * WEEKS) {
            day = day - Days::new(7);
        }
        if day != self.chosen {
            self.choose(day, diary);
        }
    }
}

/// Which of the things on a day is still planned.
fn planned(entries: &[Entry]) -> Option<usize> {
    let mut entries = entries.iter();
    entries.position(|own| matches!(own, Entry::Planned(_)))
}

/// The hardest thing on a day is the one that its cell shows.
pub fn hardest(entries: &[Entry]) -> usize {
    let ridden = |own: &Entry| matches!(own, Entry::Ridden(_));
    let harder = |a: &Entry, b: &Entry| {
        let same = ridden(a).cmp(&ridden(b));
        same.then(a.load().total_cmp(&b.load()))
    };
    // the first of several that are equally hard
    let all = entries.iter().enumerate().rev();
    all.max_by(|a, b| harder(a.1, b.1)).map_or(0, |own| own.0)
}

/// The first Monday of the page on which this week is: before the first entry nothing lies behind.
fn home(diary: &Diary) -> NaiveDate {
    let back = monday(diary.today()) - Days::new(7 * BEFORE);
    back.max(least(diary))
}

/// The first Monday there is.
fn least(diary: &Diary) -> NaiveDate {
    let today = diary.today();
    monday(diary.first_day().map_or(today, |day| day.min(today)))
}

fn later(day: NaiveDate, by: i32) -> NaiveDate {
    let days = Days::new(by.unsigned_abs().into());
    let other = if by < 0 {
        day.checked_sub_days(days)
    } else {
        day.checked_add_days(days)
    };
    other.unwrap_or(day)
}
