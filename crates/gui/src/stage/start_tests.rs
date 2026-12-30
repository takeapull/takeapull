//! What stands where the workout is, on the way from a screen into the ride. The processor draws the window.
use super::{
    offer_tests::stage,
    ride_tests::{store, until},
    *,
};
use crate::{feed::Command, headless::Paper};

/// The ground of the workout, and the place of the keys with the room over them, both in pixels of the design.
const GROUND: f32 = 928.;
const SHELF: f32 = 824.;

/// Where the feet of the blocks are, if there are any.
fn foot(blocks: &ui::Stroke) -> Option<f32> {
    (!blocks.commands.is_empty()).then_some(blocks.y + blocks.height)
}

fn is(foot: Option<f32>, there: f32) -> bool {
    // what is drawn has a pixel around it
    foot.is_some_and(|own| (own - there).abs() < 1.5)
}

#[test]
fn from_start_on_the_workout_is_a_row_of_blocks() {
    let (_paper, ui) = Paper::by_processor([1600, 1000], 1.).unwrap();
    let store = store("blocks");
    // nobody has said what his threshold power is, so the way leads over the screen that waits for the trainer
    store.update_settings(|own| own.ftp_w = None).unwrap();
    let mut stage = stage(&ui, &store, "tp-pull-30-3x4", false);
    let (first, riding) = (ui.global::<ui::First>(), ui.global::<ui::Riding>());
    stage.grant(Wish::LookAround);
    stage.go_on(FRAME);
    assert!(stage.shown == Shown::First && first.get_gone() == 0.);
    stage.grant(Wish::Start);
    let mut gone = 0.;
    let mut feet = 0.;
    let mut pictures = 0;
    loop {
        stage.go_on(FRAME);
        if stage.shown == Shown::Launch {
            break;
        }
        assert!(matches!(stage.shown, Shown::Leaving(_)));
        // the line goes, and the blocks come and move to where they stay
        let now = first.get_gone();
        assert!(now > gone, "{gone} {now}");
        let own = foot(&first.get_blocks()).unwrap();
        assert!(own > feet && own < SHELF, "{feet} {own}");
        (gone, feet) = (now, own);
        pictures += 1;
    }
    assert!(pictures >= 5 && gone > 0.9, "{pictures} {gone}");
    // the next picture is that of the screen that waits
    assert!(SHELF - feet < 15., "{feet}");
    for blocks in [riding.get_blocks(), riding.get_present()] {
        assert!(is(foot(&blocks), SHELF), "{:?}", foot(&blocks));
    }
    until(&mut stage, FRAME, |own| {
        assert!(is(foot(&riding.get_blocks()), SHELF));
        own.launch.as_ref().is_some_and(Launch::is_ready)
    });
    // on the ride there are no keys
    stage.grant(Wish::Begin);
    stage.go_on(FRAME);
    assert!(stage.shown == Shown::Ride);
    for blocks in [riding.get_blocks(), riding.get_present()] {
        assert!(is(foot(&blocks), GROUND), "{:?}", foot(&blocks));
    }
}

#[test]
fn where_nothing_is_to_be_asked_the_blocks_stay_on_the_ground() {
    let (_paper, ui) = Paper::by_processor([1600, 1000], 1.).unwrap();
    let store = store("straight");
    let mut stage = stage(&ui, &store, "tp-pull-30-3x4", false);
    let first = ui.global::<ui::First>();
    // the simulated trainer is there after a moment
    until(&mut stage, FRAME, |own| own.connected()[0]);
    assert!(stage.shown == Shown::First);
    stage.grant(Wish::Start);
    let mut feet = None;
    while stage.shown != Shown::Ride {
        stage.go_on(FRAME);
        if matches!(stage.shown, Shown::Leaving(_)) {
            feet = foot(&first.get_blocks());
        }
    }
    assert!((GROUND - 15.0..GROUND).contains(&feet.unwrap()), "{feet:?}");
    let blocks = ui.global::<ui::Riding>().get_blocks();
    assert!(is(foot(&blocks), GROUND), "{:?}", foot(&blocks));
}

#[test]
fn on_a_pause_the_whole_graph_is_lower_and_not_cut_off() {
    let (_paper, ui) = Paper::by_processor([1600, 1000], 1.).unwrap();
    let store = store("lower");
    let mut stage = stage(&ui, &store, "tp-pull-30-3x4", false);
    let (riding, summary) = (ui.global::<ui::Riding>(), ui.global::<ui::Summary>());
    until(&mut stage, FRAME, |own| own.connected()[0]);
    stage.grant(Wish::Start);
    until(&mut stage, 0.25, |own| own.tick.ridden.len() > 70);
    stage.go_on(1.);
    // how high the highest block and "now" are over the ground
    let heights = |ground: f32| [riding.get_blocks().y, riding.get_now().y].map(|y| ground - y);
    let before = heights(GROUND);
    let ruler = riding.get_minutes().base;
    stage.grant(Wish::Ride(Command::TogglePause));
    until(&mut stage, FRAME, |own| own.tick.paused);
    assert!(is(foot(&riding.get_blocks()), SHELF) && is(foot(&riding.get_present()), SHELF));
    // everything is lower by the same share. The last second is not quite the number that was on the screen
    let after = heights(SHELF);
    for i in [0, 1] {
        let share = after[i] / before[i];
        assert!((share - 176. / 280.).abs() < 0.04, "{before:?} {after:?}");
    }
    // the ruler has room under the keys
    assert_eq!(riding.get_minutes().base, ruler);
    // the way into the summary begins with this picture
    let paused = riding.get_blocks().height;
    stage.grant(Wish::End);
    until(&mut stage, FRAME, |own| {
        matches!(own.shown, Shown::Rising(_))
    });
    let first = summary.get_blocks();
    assert!(
        (first.height - paused).abs() < 12.,
        "{} {paused}",
        first.height
    );
}
