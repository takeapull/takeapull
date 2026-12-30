//! The calendar on the screen.
use super::{
    Calendar,
    page::{WEEKS, hardest},
};
use crate::{
    diary::{Diary, Entry},
    feed::{Plan, past::Past},
    graph::{self, Axis, Look},
    ink,
    places::{Box, Fit, Places},
    rows::update,
    summary::headline,
    ui,
    words::{day_name, figure, hours},
};
use chrono::{Datelike, Days, NaiveDate};
use slint::ComponentHandle;
use takeapull_store::Copy;

/// The seconds that a cell is wide.
const WIDE: u32 = 2 * 3600;

/// The date in a cell: with its month where that begins and on the `first` day of a page, and with the year on the first of
/// January and on the first day of a page in another year.
pub(super) fn date(day: NaiveDate, first: bool, today: NaiveDate) -> String {
    let form = match (first, day.day()) {
        _ if day.ordinal() == 1 => "%-d %b %Y",
        (true, _) if day.year() != today.year() => "%-d %b %Y",
        (true, _) | (_, 1) => "%-d %b",
        _ => "%-d",
    };
    day.format(form).to_string()
}

/// `replaces Tempo 3 × 4 min`, behind what is `said` in the same row. The name of a file of one's own may be too long for it.
pub(super) fn replaces(name: &str, said: &[&str], most: f32, [note, gap]: [f32; 2]) -> String {
    let width = |text: &str| ink::width(text, false) * note;
    let before = said
        .iter()
        .map(|own| width(own) + 2. * gap + width("\u{b7}"));
    // a letter stands for the space, which has no ink
    let room = most - before.sum::<f32>() - width("replacesn");
    format!("replaces {}", ink::cut(name, false, room / note))
}

/// What stands after the date: how many things are on that day, or how long it is where the line does not say it.
pub(super) fn beside(entries: &[Entry], duration_s: u32) -> String {
    let ridden = |own: &Entry| matches!(own, Entry::Ridden(_));
    match entries.len() {
        2.. if entries.iter().all(ridden) => format!("{} rides", entries.len()),
        2.. => entries.len().to_string(),
        _ if duration_s > WIDE => hours(duration_s),
        _ => String::new(),
    }
}

impl Calendar {
    pub fn show(&mut self, ui: &ui::App, p: &Places, fit: Fit, diary: &mut Diary, ftp: u32) {
        if self.shown == Some(fit) {
            return;
        }
        self.shown = Some(fit);
        let days = self.page.from..self.page.from + Days::new(7 * WEEKS);
        diary.look_at(days.start..=days.end - Days::new(1), ftp);
        let days = days.start.iter_days().take(7 * WEEKS as usize);
        let days = days.enumerate();
        let cells = days.map(|(i, day)| self.cell(i, day, p, fit, diary, ftp));
        update(&self.cells, cells.collect());
        self.say(&ui.global::<ui::Calendar>(), fit, diary, ftp);
    }

    fn cell(
        &self,
        i: usize,
        day: NaiveDate,
        p: &Places,
        fit: Fit,
        diary: &mut Diary,
        ftp: u32,
    ) -> ui::CalendarDay {
        let mut cell = ui::CalendarDay {
            date: date(day, i == 0, diary.today()).into(),
            today: day == diary.today(),
            chosen: day == self.page.chosen,
            ..Default::default()
        };
        let entries = diary.on(day, ftp);
        let Some(entry) = entries.get(hardest(&entries)) else {
            return cell;
        };
        let (plan, past): (&Plan, Option<&Past>) = match entry {
            Entry::Ridden(ride) => (&ride.past.plan, Some(&ride.past)),
            Entry::Planned(offer) => (&offer.plan, None),
        };
        let duration = plan.duration_s();
        cell.beside = beside(&entries, duration).into();
        let own = &self.places;
        let share = duration.min(WIDE) as f32 / WIDE as f32;
        let area = Box {
            x: own.line.x + (i % 7) as f32 * own.pitch,
            y: own.line.y + (i / 7) as f32 * own.row,
            width: own.line.width * share,
            ..own.line
        };
        let look = Look {
            pen: p.thin,
            column: graph::NARROW,
            stand: own.stand,
            over: 0.,
            head: 0.,
            free: p.thin.weight / 2.,
        };
        let axis = Axis::new(area, own.percent, plan, look);
        let planned = graph::planned(plan, &axis);
        cell.plan = fit.stroke(&planned.line(&axis), p.thin.weight);
        cell.kind = match past {
            Some(past) => {
                let levels = graph::means(&axis, &planned, &past.ridden);
                let line = graph::ridden_line(&levels, &axis, [true, past.ended_s.is_none()]);
                cell.ridden = fit.stroke(&line, p.thin.weight + 2. * p.moat);
                cell.ridden_to = axis.x(past.ridden.len() as f32) * fit.px;
                ui::Traced::Ridden
            }
            None if day < diary.today() => ui::Traced::Missed,
            None => ui::Traced::Planned,
        };
        cell
    }

    /// The day in hand at the foot of the page.
    fn say(&self, calendar: &ui::Calendar<'_>, fit: Fit, diary: &mut Diary, ftp: u32) {
        calendar.set_first(self.page.is_first(diary));
        let entries = diary.on(self.page.chosen, ftp);
        let to_come = self.page.chosen >= diary.today();
        let entry = entries.get(self.page.place);
        let (mut said, mut lost) = (String::new(), "");
        let (name, main) = match entry {
            Some(Entry::Ridden(ride)) => {
                said = headline(&ride.past);
                // it goes on in the middle of a row
                said = said.replacen("Ended", "ended", 1);
                let copy = diary.store().map(|store| ride.copy(store));
                if let Some(Copy::Gone(_)) = copy {
                    lost = "file not found";
                }
                (ride.past.name.clone(), "Open")
            }
            Some(Entry::Planned(offer)) => {
                calendar.set_intensity(figure(offer.intensity, 2));
                calendar.set_load(figure(offer.load, 0));
                calendar.set_minutes(slint::format!("{}", offer.minutes()));
                if !to_come {
                    said = "not ridden".into();
                }
                let main = if to_come { "Change" } else { "Put on today" };
                (offer.name.to_string(), main)
            }
            None => {
                if diary.first_day().is_none() {
                    said = "your rides come here by themselves".into();
                }
                match to_come {
                    true => ("Nothing planned".into(), "Add workout"),
                    false => ("No ride".into(), ""),
                }
            }
        };
        let planned = matches!(entry, Some(Entry::Planned(_)));
        let own = &self.places;
        let day = day_name(self.page.chosen);
        let replaced = self.page.replaces(&entries, diary, ftp);
        let replaced = replaced.map(|name| {
            let sizes = [own.note, own.gap];
            replaces(&name, &[&day, &said], own.headline_most, sizes)
        });
        calendar.set_replaces(replaced.unwrap_or_default().into());
        calendar.set_day(day.into());
        calendar.set_has_facts(planned && to_come);
        calendar.set_said(said.into());
        calendar.set_lost(lost.into());
        calendar.set_count(if entries.len() > 1 {
            slint::format!("{} of {}", self.page.place + 1, entries.len())
        } else {
            Default::default()
        });
        // a wide key leaves less room for the name
        let most = own.headline_most + own.key.width - own.key.width(main);
        let (name, size) = ink::fitted(&name, true, most, own.headline_sizes);
        calendar.set_headline(name.into());
        calendar.set_headline_size(size * fit.px);
        calendar.set_nothing(entry.is_none());
        calendar.set_main(main.into());
        calendar.set_other(if self.page.can_undo() {
            "Undo".into()
        } else if planned {
            "Remove".into()
        } else {
            Default::default()
        });
    }
}
