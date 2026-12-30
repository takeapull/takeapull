use super::{fold::fold_within, says::Shows, *};
use crate::{graph, ink, path::check::is_smooth};
use clap::ValueEnum;
use form::Goes::{ByTheClipboard, InTheAddress};
use made_up::State;
use std::{collections::HashSet, time::Duration};
use takeapull_core::device::Refusal;
use takeapull_ride::check::{
    Brake, Check as Checked, Emulated, FASTER, FREE, HOLD, HOLD_AGAIN, HOLD_UP, Habit, Halt, LetGo,
    Now, RELINK, Rhythm, Ridden, Showed, Texts, Verdict, words::DOUBT,
};

const ASKS: [words::Question; 3] = [
    words::Question::Pedalled,
    words::Question::TurnsEasily,
    words::Question::ChangedGear,
];

/// Every moment that is not told apart by its load.
const EVERY: [Now; 14] = [
    Now::Linking,
    Now::StartPedalling,
    Now::PedalEasily,
    Now::Hold,
    Now::Faster { again: false },
    Now::Faster { again: true },
    Now::Unloading,
    Now::StopPedalling,
    Now::GoOn,
    Now::LinkDropped,
    Now::LinkLost,
    Now::LetGoNeedsLink,
    Now::LettingGo,
    Now::Over,
];
const WHYS: [Ridden; 7] = [
    Ridden::Well,
    Ridden::StoodStill,
    Ridden::TooSlow,
    Ridden::Unevenly,
    Ridden::NoCadence,
    Ridden::WithoutLink,
    Ridden::Slept,
];
/// How long the lines are of what is said and of the plate, as `ui/layout.slint` and `ui/tokens.slint` have it.
const SAID: f32 = 500. / 40.;
/// And of what a key does, beside "Testing": the helmet of the rider begins at 815 of the design, and the line at 190.
const WAY: f32 = 600. / 40.;
const PLATE: f32 = 460. / 40.;

fn shows(view: &View) -> Shows {
    says::shows(view, Window::Listens, false)
}

fn view(now: Now, brake: Brake) -> View {
    View {
        now,
        brake,
        part: 3,
        left: Some(Duration::from_millis(22_300)),
        second: 72,
        asked_w: Some(150),
        power_w: Some(149.),
        rhythm: Some(Rhythm::Cadence(85.4)),
        aim: None,
        simulated: false,
    }
}

#[test]
fn the_parts_are_as_long_as_the_check_makes_them() {
    let long = plan::BORDERS.windows(2).map(|own| own[1] - own[0]);
    let long: Vec<_> = long.map(|own| Duration::from_secs(own.into())).collect();
    assert_eq!(long[..4], [FREE, HOLD, HOLD_UP, HOLD_AGAIN + FASTER]);
    assert_eq!(long[5], RELINK);
    assert_eq!(plan::load(CheckPlan::default()).duration_s(), plan::LENGTH);
}

#[test]
fn whenever_the_brake_is_unknown_the_plate_is_there() {
    let again = WHYS.map(Now::Again);
    for now in EVERY.into_iter().chain(again) {
        let own = shows(&view(now, Brake::Unknown));
        assert_eq!(own.advice.doubt, DOUBT);
        let way = match now {
            Now::LettingGo | Now::Over => "",
            _ => "A key ends the test, not the brake",
        };
        assert_eq!(own.way, way, "{now:?}");
        let free = shows(&view(now, Brake::Free));
        assert_eq!(free.advice.doubt.is_empty(), now != Now::LetGoNeedsLink);
    }
}

#[test]
fn no_text_ends_with_a_full_stop() {
    let again = WHYS.map(Now::Again);
    let mut all = Vec::new();
    for now in EVERY.into_iter().chain(again) {
        for brake in [Brake::Free, Brake::Loaded, Brake::Unknown] {
            for part in 1..=6 {
                let view = View {
                    part,
                    ..view(now, brake)
                };
                all.push(says::shows(&view, Window::Woken, part == 1).advice);
            }
        }
    }
    for in_doubt in [false, true] {
        all.extend([true, false].map(|own| words::before(says::BY, own, in_doubt)));
    }
    all.extend(ASKS.map(|own| own.asks(true)));
    all.push(words::stop_pedalling());
    for own in all {
        let texts = [&*own.said, &own.more, own.doubt];
        assert!(!texts.iter().any(|own| own.ends_with('.')), "{own:?}");
    }
}

#[test]
fn a_key_says_what_it_does() {
    let hold = view(Now::Hold, Brake::Loaded);
    let way = |window| says::shows(&hold, window, false).way;
    assert_eq!(way(Window::Listens), "Any key or a click stops it");
    assert!(way(Window::Woken).starts_with("Press again"));
    // no key comes to a window that is not in front
    assert_eq!(way(Window::Behind), "A click here stops it");
    let lost = view(Now::LinkLost, Brake::Unknown);
    let way = says::shows(&lost, Window::Behind, false).way;
    assert_eq!(way, "A click ends the test, not the brake");
    let over = view(Now::Over, Brake::Free);
    assert_eq!(says::shows(&over, Window::Woken, false).way, "");
}

#[test]
fn what_a_key_does_ends_left_of_the_helmet() {
    for now in EVERY {
        for brake in [Brake::Free, Brake::Loaded, Brake::Unknown] {
            for window in [Window::Listens, Window::Woken, Window::Behind] {
                let way = says::shows(&view(now, brake), window, false).way;
                assert!(ink::width(&way, false) <= WAY, "{way}");
            }
        }
    }
}

#[test]
fn the_time_of_a_wait_is_not_shown_as_that_of_a_part() {
    // so long the app waits for the pedals, in whatever part
    for part in [1, 3] {
        let own = View {
            part,
            ..view(Now::StartPedalling, Brake::Free)
        };
        let own = shows(&own);
        assert_eq!(
            (own.part.as_str(), own.left.as_str()),
            ("Waiting for the pedals", "0:23")
        );
        let first = own.advice.said.starts_with("The first 30 seconds");
        assert_eq!(first, part == 1, "{}", own.advice.said);
    }
    // and so long it looks for the trainer, which is nothing to count down for the rider
    for now in [Now::Linking, Now::LinkLost, Now::LetGoNeedsLink] {
        let own = shows(&view(now, Brake::Unknown));
        assert_eq!((own.part.as_str(), own.left.as_str()), ("Part 3 of 6", ""));
    }
}

#[test]
fn on_the_simulator_nobody_stays_for_a_question() {
    let own = view(Now::LettingGo, Brake::Loaded);
    let said = |simulated| says::shows(&own, Window::Listens, simulated).advice.said;
    assert_eq!(said(true), "The load goes off");
    assert!(said(false).ends_with("Stay on the bike\nfor a moment"));
}

#[test]
fn the_ring_is_on_the_ruler_while_nothing_is_on_the_brake() {
    let own = CheckPlan::default();
    let load = plan::load(own);
    let axis = graph::tests::axis(&load);
    let place = |second, is_free| plan::place_of(own, second, is_free, &axis);
    let level = |second, is_free| (axis.ground - place(second, is_free).y).round();
    let [easy, up] = [40, 80].map(|second| level(second, false));
    assert!(0. < easy && easy < up);
    assert_eq!([12, 162].map(|second| level(second, false)), [0.; 2]);
    assert_eq!([12, 40, 65, 162, 185].map(|own| level(own, true)), [0.; 5]);
    assert_eq!(level(185, false), easy);
    // its upright does not go along a side of the highest load
    let from = |second| (axis.ground - plan::upright_from(own, second, &axis)).round();
    assert_eq!([40, 65, 80, 95, 160].map(from), [up, easy, up, easy, up]);
}

#[test]
fn no_watts_are_shown() {
    let own = shows(&view(Now::Hold, Brake::Loaded));
    assert_eq!(
        (own.part.as_str(), own.left.as_str()),
        ("Part 3 of 6", "0:23")
    );
    let all = format!("{own:?}");
    assert!(!all.contains("149") && !all.contains("150"), "{all}");
    let faster = View {
        aim: Some(Rhythm::Speed(36.6)),
        rhythm: Some(Rhythm::Speed(31.)),
        ..view(Now::Faster { again: false }, Brake::Loaded)
    };
    let own = shows(&faster);
    assert_eq!(
        (own.aim.as_str(), own.unit, own.rhythm),
        ("37", "km/h", "Speed")
    );
}

#[test]
fn a_text_is_folded_where_a_phrase_ends() {
    let own = |text| fold_sentences(text, false, SAID);
    let uneven = "The pedals turned unevenly. Try to keep one rhythm this time. The load is off";
    let uneven = own(uneven);
    assert_eq!(uneven[0], "The pedals turned unevenly.");
    assert_eq!(uneven.last().unwrap(), "The load is off");
    let works = made_up::tests::report_of(State::Works);
    let Page::Result(works) = works else {
        panic!("no result")
    };
    assert_eq!(
        fold(&works.own.why, false, 1240. / 40.),
        [
            "It changed the load each time the app asked,",
            "let go at the end, and came back after the app cut the link"
        ]
    );
}

#[test]
fn a_line_that_is_set_by_hand_has_room() {
    for now in EVERY {
        for part in 2..=6 {
            let view = View {
                part,
                ..view(now, Brake::Loaded)
            };
            let said = shows(&view).advice.said;
            let by_hand: Vec<_> = said.lines().collect();
            assert_eq!(fold_sentences(&said, false, SAID), by_hand);
        }
    }
    let plate: Vec<_> = DOUBT.lines().collect();
    assert_eq!(fold_sentences(DOUBT, true, PLATE), plate);
}

#[test]
fn under_the_plate_stands_what_is_to_be_done() {
    let last = |text: &str| fold_last(text, false, SAID, 2);
    let harder = "It brakes harder now,\non purpose.\nStay in this gear";
    assert_eq!(last(harder), ["Stay in this gear"]);
    let ends = "The load goes off.\nStay on the bike\nfor a moment";
    assert_eq!(last(ends), ["Stay on the bike", "for a moment"]);
    let both = "The trainer brakes now.\nStay in this gear";
    assert_eq!(last(both).len(), 2);
    // one sentence stays, however long it is, so none may be too long
    assert_eq!(fold_last("Click here first", false, 3., 1).len(), 3);
    let again = WHYS.map(Now::Again);
    for now in EVERY.into_iter().chain(again) {
        for part in 1..=6 {
            let view = View {
                part,
                ..view(now, Brake::Unknown)
            };
            let said = shows(&view).advice.said;
            assert!(last(&said).len() <= 2, "{now:?}");
        }
    }
}

#[test]
fn a_number_stays_with_its_unit() {
    let text = "held 99.4 +-9.8 W, within 5 % after 3.5 s, 4 times, at 86 rpm, 0.360 km/h per rpm";
    let units = ["W,", "%", "s,", "times,", "rpm,", "km/h"];
    for most in 1..40 {
        let lines = fold_within(text, false, [most as f32 / 2.; 2]);
        let begins = lines.iter().filter_map(|own| own.split(' ').next());
        assert!(begins.into_iter().all(|own| !units.contains(&own)));
        assert_eq!(lines.join(" "), text);
    }
}

#[test]
fn no_text_has_more_lines_than_it_needs_and_none_is_too_long() {
    let sends = |goes| form::sends(goes, BY[usize::from(goes == ByTheClipboard)], "model: D100");
    for (text, most) in [
        (sends(InTheAddress), 822. / 28.),
        (sends(ByTheClipboard), 856. / 28.),
        (
            "Your trainer may still brake. If it is heavy, stop.".into(),
            9.,
        ),
    ] {
        let (own, full) = (
            fold(&text, false, most),
            fold_within(&text, false, [most; 2]),
        );
        assert_eq!((own.len(), own.join(" ")), (full.len(), text));
        assert!(
            own.iter().all(|line| ink::width(line, false) <= most),
            "{own:?}"
        );
    }
    assert_eq!(fold("", true, 9.), Vec::<String>::new());
    assert_eq!(fold("Unbelievable", true, 1.), ["Unbelievable"]);
    assert_eq!(fold("So unbelievable", true, 1.), ["So", "unbelievable"]);
}

/// The keys that send.
const BY: [&str; 2] = ["“Open on GitHub”", "“Copy and open”"];

/// That of `ui/layout.slint`.
const ROOM: Room = Room {
    columns: 3,
    lines: 22,
    most: [476. / 20., 460. / 20.],
};

#[test]
fn a_report_is_whole_on_its_pages() {
    for (state, count) in [
        (State::Report, 1),
        (State::ReportSimulated, 1),
        (State::ReportModel, 1),
        (State::ReportLong, 2),
    ] {
        let Page::Report { text, .. } = made_up::tests::report_of(state) else {
            panic!("no report")
        };
        let pages = report::pages(&text, ROOM);
        assert_eq!(pages.len(), count, "{state:?}");
        // no entry goes on in another column
        for two in pages.iter().flat_map(|own| own.windows(2)) {
            assert!(!two[1].goes_on || two[0].column == two[1].column);
        }
        let lines = pages.concat();
        assert!(lines.iter().all(|own| own.column < 3 && own.row < 22));
        assert_eq!((lines[0].key.as_str(), lines[0].row), ("", 0));
        let verdict = lines.iter().find(|own| own.key == "verdict:");
        assert_eq!(verdict.unwrap().text, "works");
        // nothing is lost
        let words = |own: &str| own.split_whitespace().count();
        let shown = lines.iter().map(|own| words(&own.key) + words(&own.text));
        assert_eq!(shown.sum::<usize>(), words(&text));
    }
}

#[test]
fn a_trainer_without_a_model_has_a_line_of_its_own_over_the_key() {
    for (goes, most) in [(InTheAddress, 822. / 28.), (ByTheClipboard, 856. / 28.)] {
        let own = form::sends(goes, BY[0], "model: -");
        let first = own.lines().next().unwrap();
        assert!(first.starts_with(form::UNNAMED) && fold(first, false, most).len() == 1);
    }
}

#[test]
fn a_group_of_the_report_stays_together_as_long_as_there_is_room() {
    let places = |report: &str, columns| {
        let room = Room {
            columns,
            lines: 5,
            most: [40.; 2],
        };
        let pages = report::pages(report, room).into_iter().enumerate();
        let places = pages.flat_map(|(page, lines)| {
            let place = move |own: report::Line| (page * columns + own.column, own.row);
            lines.into_iter().map(place)
        });
        places.collect::<Vec<_>>()
    };
    let two = "a: 1\nb: 2\n\nc: 3\nd: 4\ne: 5";
    assert_eq!(places(two, 3), [(0, 0), (0, 1), (1, 0), (1, 1), (1, 2)]);
    // the next page is as good as the next column
    assert_eq!(places(two, 1), places(two, 3));
    // whole, all of it would need another page
    let three = "a\nb\n\nc\nd\ne\n\nf\ng";
    let split = [(0, 0), (0, 1), (0, 3), (0, 4), (1, 0), (1, 2), (1, 3)];
    assert_eq!(places(three, 1), split);
    // it is longer than any of them
    let long = "a\nb\n\n1\n2\n3\n4\n5\n6";
    assert_eq!(places(long, 3)[..5], split[..5]);
}

const CONFIRMED: LetGo = LetGo::Confirmed(Duration::ZERO);

#[test]
fn what_says_nothing_yet_leads_to_another_try() {
    let leads = |state, verdict, to: &[&str]| {
        let own = made_up::outcome(state);
        assert_eq!(own.own.verdict, verdict, "{state:?}");
        let keys: Vec<_> = own.keys().into_iter().map(|own| own.text).collect();
        assert_eq!(keys, to, "{state:?}");
    };
    leads(State::Works, Verdict::Works, &["Report", "Done"]);
    leads(State::WorksStop, Verdict::Works, &["Report", "Done"]);
    leads(State::InPart, Verdict::WorksInPart, &["Report", "Done"]);
    leads(
        State::DoesNotWork,
        Verdict::DoesNotWork,
        &["Report", "Done"],
    );
    leads(
        State::Unclear,
        Verdict::Unclear,
        &["Done", "Report", "Try again"],
    );
    leads(
        State::NotFinished,
        Verdict::NotFinished,
        &["Done", "Try again"],
    );
}

#[test]
fn a_trainer_that_was_not_reached_has_no_verdict_and_no_report() {
    let Page::Result(own) = made_up::tests::report_of(State::NotConnected) else {
        panic!("no result")
    };
    assert_eq!(own.own.heading, "Not connected");
    let keys = own.keys().into_iter().map(|own| own.text);
    assert_eq!(keys.collect::<Vec<_>>(), ["Done", "Try again"]);
    assert_eq!(own.note(false), "No report was made, and nothing was sent");
}

#[test]
fn the_note_says_why_there_is_a_report() {
    let own = made_up::outcome(State::Unclear);
    assert!(own.note(false).starts_with("A report helps riders"));
    assert!(own.note(false).ends_with("Nothing has been sent"));
    assert!(own.note(true).ends_with("cannot be sent"));
    let sent = Outcome {
        sent: true,
        ..own.clone()
    };
    assert!(sent.note(false).starts_with("The form was opened"));
    let none = made_up::outcome(State::NotFinished);
    for simulated in [true, false] {
        assert!(none.note(simulated).starts_with("No report was made"));
        for own in [&own, &sent, &none] {
            assert!(ink::width(own.note(simulated), false) * 28. <= 1512.);
        }
    }
}

/// How wide a part is, from its name to the next one, as `ui/layout.slint` has the plan.
fn width_of(part: usize) -> f32 {
    let seconds = plan::BORDERS[part + 1] - plan::BORDERS[part];
    1512. * seconds as f32 / plan::LENGTH as f32
}

#[test]
fn a_part_has_room_for_its_name_and_for_what_it_has_shown() {
    for i in 0..PARTS {
        let free = |text, bold, size| width_of(i) - ink::width(text, bold) * size;
        for own in Showed::ALL {
            let text = words::showed(i, own);
            assert!(free(text, false, 20.) >= 20., "{text}");
        }
        // behind the last one there is no other, which could be read as one with it
        let least = if i + 1 < PARTS { 60. } else { 20. };
        let name = words::PART_NAMES[i];
        assert!(free(name, true, 28.) >= least, "{name}");
    }
}

#[test]
fn every_part_of_a_result_has_a_word() {
    for state in State::value_variants() {
        if let Page::Result(own) = made_up::tests::report_of(*state) {
            let is_reached = own.own.heading != "Not connected";
            assert!((0..PARTS).all(|i| own.showed(i).0.is_empty() != is_reached));
        }
    }
}

#[test]
fn only_what_was_done_is_bright_and_only_what_failed_is_to_be_read() {
    use Showed::{AsLegsDo, Done, NotClear, NotDone, NotTried, TooHard};
    let mut own = made_up::outcome(State::InPart);
    own.own.parts = Some([Done, NotDone, TooHard, AsLegsDo, NotClear, NotTried]);
    let tells = |own: &Outcome| std::array::from_fn(|i| own.showed(i).1);
    // the name and the piece of the plan
    assert_eq!(own.did(), [true, false, false, false, false, false]);
    assert_eq!(tells(&own), [false, true, true, true, true, false]);
    assert_eq!(own.showed(PARTS - 1), ("Not tried", false));
    // there was no link, or nobody knows
    own.own.parts = None;
    assert_eq!(own.did(), [false; PARTS]);
    assert!((0..PARTS).all(|i| own.showed(i) == ("", false)));
}

#[test]
fn over_the_parts_there_is_room_for_the_longest_why() {
    let Page::Result(own) = made_up::tests::report_of(State::WorksStop) else {
        panic!("no result")
    };
    let why = fold(&own.own.why, false, 1240. / 40.);
    assert_eq!(why.len(), 3, "{why:?}");
    assert!(why[2].starts_with("After the stop"), "{why:?}");
}

/// Whatever a trainer did, whatever broke it off, and whatever the rider says to every question.
#[tokio::test(start_paused = true)]
async fn no_reason_has_more_than_three_lines_beside_the_plate_or_without_it() {
    let silent = Refusal::NoResponse;
    let halts = [
        Halt::Stopped,
        Halt::NoLink,
        Halt::NoPower,
        Halt::NothingCame,
        Halt::NotPedalled,
        Halt::NoTargets,
        Halt::NoControl(Refusal::NotPermitted),
        Halt::NoControl(silent),
        Halt::NoTarget(silent),
        Halt::LowestTooHigh,
        Halt::TooHard {
            asked_w: 100,
            got_w: 301,
        },
        Halt::LinkLost,
        Halt::DidNotLetGo,
        Halt::Failed,
    ];
    let let_gos = [
        LetGo::NothingAsked,
        LetGo::Confirmed(Duration::from_secs(1)),
        LetGo::NotConfirmed,
        LetGo::LinkGone,
    ];
    let says = [None, Some(false), Some(true)];
    let mut whys = HashSet::new();
    for habit in Habit::ALL {
        let trainer = Emulated::start(habit, Texts::default(), 1);
        let check = Checked::simulator(trainer, CheckPlan::default(), None);
        let found = check.end().await.unwrap();
        let ends = halts.map(Some).into_iter().chain([None, found.halt]);
        for (halt, let_go) in ends.flat_map(|halt| let_gos.map(|own| (halt, own))) {
            for (free, gear) in says.iter().flat_map(|free| says.map(|own| (*free, own))) {
                for in_one_gear in [false, true] {
                    let own = takeapull_ride::check::Findings {
                        halt,
                        let_go,
                        turns_easily: free,
                        changed_gear: gear,
                        in_one_gear,
                        // what is broken off does not come to the last part
                        relinked: found.relinked.filter(|_| halt == found.halt),
                        ..found.clone()
                    };
                    let own = flow::outcome(&own, "Direct 0417");
                    let beside = usize::from(!own.doubt().is_empty());
                    whys.insert((own.own.why_in_the_end(), beside));
                }
            }
        }
    }
    assert!(whys.len() > 40, "{}", whys.len());
    for (why, beside) in &whys {
        let lines = lines_of(why)[*beside];
        assert!(lines <= 3, "{lines} lines, {beside}: {why}");
        assert!(!why.contains("watts"), "{why}");
    }
}

#[test]
fn a_step_of_the_plan_belongs_to_the_part_that_begins_there() {
    let axis = graph::tests::axis(&plan::load(CheckPlan::default()));
    let [none, whole] = plan::by_parts(CheckPlan::default(), [true; PARTS], &axis);
    assert!(none.pieces().is_empty());
    is_smooth(&whole);
    let [easy, up] =
        [40, 80].map(|second| plan::place_of(CheckPlan::default(), second, false, &axis).y);
    let ground = axis.ground;
    let mut length = 0.;
    for (i, heights) in [
        [ground, ground],
        [easy, ground],
        [up, easy],
        [up, easy],
        [easy, easy],
        [easy, ground],
    ]
    .into_iter()
    .enumerate()
    {
        let [others, own] = plan::by_parts(
            CheckPlan::default(),
            std::array::from_fn(|part| part == i),
            &axis,
        );
        is_smooth(&own);
        let [low, high] = own.bounds();
        assert!((low.y - heights[0]).abs() < 0.01 && (high.y - heights[1]).abs() < 0.01);
        // it begins with the corner before its border, and leaves that of the next one
        let borders = [i, i + 1].map(|own| axis.x(plan::BORDERS[own] as f32));
        for (at, border) in [low.x, high.x].into_iter().zip(borders) {
            assert!(
                (-axis.pen.corner - 0.01..=0.01).contains(&(at - border)),
                "{i}"
            );
        }
        assert!((own.length() + others.length() - whole.length()).abs() < 0.1);
        length += own.length();
    }
    assert!((length - whole.length()).abs() < 0.1);
}

#[tokio::test(start_paused = true)]
async fn nobody_is_told_to_get_off_while_the_trainer_may_brake() {
    let trainer = Emulated::start(Habit::Good, Texts::default(), 1);
    let check = Checked::simulator(trainer, CheckPlan::default(), None);
    let good = check.end().await.unwrap();
    let after = |halt, let_go, turns_easily| {
        let found = takeapull_ride::check::Findings {
            halt,
            let_go,
            turns_easily,
            ..good.clone()
        };
        flow::outcome(&found, "")
    };
    for halt in [None, Some(Halt::Stopped)] {
        for (let_go, feels_free) in [
            (LetGo::NotConfirmed, None),
            (LetGo::LinkGone, Some(false)),
            (CONFIRMED, Some(false)),
        ] {
            let own = after(halt, let_go, feels_free);
            assert_eq!((own.doubt(), own.last_word()), (DOUBT, String::new()));
        }
        for (let_go, feels_free) in [
            (CONFIRMED, None),
            (LetGo::NothingAsked, None),
            (LetGo::NotConfirmed, Some(true)),
        ] {
            let own = after(halt, let_go, feels_free);
            assert!(own.last_word().ends_with("You can get off the bike"));
            assert_eq!(own.doubt(), "");
        }
    }
}

/// How many lines a reason takes on the result, without the plate beside it and with it, as `ui/layout.slint` has them.
pub fn lines_of(why: &str) -> [usize; 2] {
    [1240., 964.].map(|most| fold(why, false, most / 40.).len())
}
