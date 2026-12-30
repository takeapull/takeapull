//! Pictures of the summary, for what is asked beside the effort. The processor draws them, so they need no graphics card.
use super::{
    Shown, Stage,
    picture::{Picture, ride},
    wishes::Wish,
};
use crate::{feed::Command, headless::Paper, input::Input, ui};
use slint::{
    ComponentHandle, SharedString,
    platform::{Key, WindowEvent},
};
use takeapull_core::session::StopReason;

/// To the right of the last number of the effort and its ring.
const SCALE: f32 = 568.;

/// The summary of such a ride that ends at this second.
fn summary(ui: &ui::App, events: &[&str], does: &[Command], ends: f64) -> Stage {
    let mut stage = ride(ui, events, does, ends);
    if stage.shown == Shown::Ride {
        stage.grant(Wish::End);
    }
    (0..200).for_each(|_| stage.go_on(0.05));
    assert!(stage.shown == Shown::Summary);
    stage
}

#[test]
fn a_ride_that_went_well_has_nothing_beside_the_effort() {
    let size = [1600, 1000];
    let (paper, ui) = Paper::by_processor(size, 1.).unwrap();
    // to its end, and ended in the cool-down
    for ends in [3600., 3400.] {
        let mut stage = summary(&ui, &[], &[], ends);
        let picture = Picture::of(&paper, &mut stage, size, 1.);
        // only what the numbers mean is there
        assert_eq!(picture.beside(840.), None);
        assert!(picture.beside(SCALE).is_some());
        // and there is nothing to answer
        stage.grant(Wish::Why(0));
        let survey = stage.summary.as_ref().unwrap().survey();
        assert_eq!(survey.stop_reason, None);
    }
}

/// Cmd and 4 opens the settings on other screens, and here it was an effort of 4 that nobody had said.
#[test]
fn a_shortcut_with_a_digit_is_no_answer() {
    let (_paper, ui) = Paper::by_processor([1600, 1000], 1.).unwrap();
    let mut stage = summary(&ui, &[], &[], 3600.);
    stage.listen(|| {});
    let mut effort = |with: Option<Key>, digit: &str| {
        let own = with.map(SharedString::from).into_iter();
        let own: Vec<_> = own.chain([SharedString::from(digit)]).collect();
        for text in own.clone() {
            ui.window().dispatch_event(WindowEvent::KeyPressed { text });
        }
        for text in own.into_iter().rev() {
            ui.window()
                .dispatch_event(WindowEvent::KeyReleased { text });
        }
        stage.go_on(0.05);
        assert!(stage.shown == Shown::Summary && stage.outside().is_empty());
        stage.summary.as_ref().unwrap().effort()
    };
    for with in [Key::Control, Key::Meta] {
        assert_eq!(effort(Some(with), "4"), None);
        assert_eq!(effort(Some(with), "f"), None);
    }
    assert_eq!(effort(None, "4"), Some(4));
    assert_eq!(effort(Some(Key::Control), "7"), Some(4));
    assert_eq!(effort(None, "7"), Some(7));
}

#[test]
fn a_ride_that_did_not_go_to_plan_has_a_question_and_nothing_makes_room_for_it() {
    let size = [1600, 1000];
    let (paper, ui) = Paper::by_processor(size, 1.).unwrap();
    let asked: [(&[&str], &[Command], f64); 3] = [
        (&[], &[], 1700.),
        (&["off:1900-2300:0.5"], &[], 3600.),
        (&[], &[Command::Scale(-10)], 3600.),
    ];
    for (events, does, ends) in asked {
        let mut stage = summary(&ui, events, does, ends);
        let own = Picture::of(&paper, &mut stage, size, 1.);
        let place @ [left, top, right, bottom] = own.beside(SCALE).unwrap();
        // clear of the numbers of the effort, on their row, and up to the margin
        assert!(
            left > SCALE + 100. && (right - 1556.).abs() < 1.5,
            "{place:?}"
        );
        assert!(top > 740. && bottom < 770., "{place:?}");
        // as long as a hand is on the numbers it is said what they mean, and the answers stay where they are
        let mut hand = |events: &str| {
            let input: Input = format!("0:{events}").parse().unwrap();
            for event in input.events {
                ui.window().dispatch_event(event);
            }
            Picture::of(&paper, &mut stage, size, 1.)
        };
        let [first, .., last, _] = hand("move:480,750").changed(&own).unwrap();
        assert!(first > 440. && last < 1100., "{first}, {last}");
        let hint = ui.global::<ui::Summary>().get_effort_word();
        assert_eq!(hint, "1 very easy, 10 all out");
        assert_eq!(hand("move:480,600").changed(&own), None);
    }
}

#[test]
fn an_answer_changes_its_own_word_and_nothing_else() {
    for (size, scale) in [([1600, 1000], 1.), ([1000, 600], 1.5)] {
        // the platform of Slint belongs to a thread
        let look = move || {
            let (paper, ui) = Paper::by_processor(size, scale).unwrap();
            let mut stage = summary(&ui, &[], &[], 1700.);
            let before = Picture::of(&paper, &mut stage, size, scale);
            let said = |own: &Stage| own.summary.as_ref().unwrap().survey().stop_reason;

            stage.grant(Wish::Why(2));
            assert_eq!(said(&stage), Some(StopReason::Time));
            let answered = Picture::of(&paper, &mut stage, size, scale);
            let [left, top, right, bottom] = answered.changed(&before).unwrap();
            assert!((117. ..127.).contains(&(right - left)), "{left}, {right}");
            assert!((38. ..42.).contains(&(bottom - top)), "{top}, {bottom}");

            // another one instead, and the same once more takes it back
            stage.grant(Wish::Why(5));
            assert_eq!(said(&stage), Some(StopReason::Other));
            stage.grant(Wish::Why(5));
            assert_eq!(said(&stage), None);
            let after = Picture::of(&paper, &mut stage, size, scale);
            assert_eq!(after.changed(&before), None);
        };
        std::thread::spawn(look).join().unwrap();
    }
}
