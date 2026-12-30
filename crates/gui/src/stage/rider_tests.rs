//! The rider in a window that becomes another one.
use super::{
    ride_tests::{stage, store, until},
    tests::world,
    *,
};
use crate::{
    feed::{
        Command, LetGo,
        script::{self, Script},
    },
    headless::Paper,
};
use slint::{Image, SharedPixelBuffer};
use takeapull_figure::change::Position;

/// Everything else fits the window at once, and a slow computer needs a second to draw him.
#[test]
fn the_rider_stands_in_his_place_before_he_is_drawn_for_a_larger_window() {
    let store = store("refit");
    let (paper, ui) = Paper::by_processor([800, 500], 1.).unwrap();
    let mut stage = stage(&ui, &store, &[]);
    let riding = ui.global::<ui::Riding>();
    stage.go_on(FRAME);
    // there is nobody yet
    assert_eq!(riding.get_rider_grown(), 1.);
    let [width, height] = stage.view().frame().size;
    let drawn = SharedPixelBuffer::new(width, height);
    riding.set_rider(Image::from_rgba8_premultiplied(drawn));
    paper.resize(&ui, [1600, 1000]);
    stage.go_on(FRAME);
    let frame = stage.view().frame();
    assert!(frame.size[0] > width * 19 / 10);
    let at = riding.get_rider_at();
    assert_eq!([at.x, at.y], frame.at.to_array());
    for (own, was) in frame.size.into_iter().zip([width, height]) {
        let shown = was as f32 * riding.get_rider_grown();
        assert!((shown - own as f32).abs() < 3., "{shown} of {own}");
    }
}

/// On an easy step, which nobody rides standing. And in the saddle again on a pause, or once the legs have let go: a trainer
/// may go on with its cadence after that.
#[test]
fn the_rider_on_the_screen_stands_up_when_the_cranks_go_slowly() {
    let (_paper, ui) = Paper::by_processor([800, 500], 1.).unwrap();
    for pauses in [true, false] {
        let cadence = |second: u32| if second < 315 { 85. } else { 40. };
        let measured: Vec<_> = (0..340).map(|own| [150., cadence(own), 120.]).collect();
        let workout = script::workout("th-delta-60-3x9").unwrap();
        let script = Script::new(workout, measured, None, Vec::new());
        let world = World {
            feed: Feed::Script(Box::new(script)),
            ..world()
        };
        let mut stage = Stage::new(ui.clone_strong(), world, Some(300.));
        stage.ride_to(300.);
        let mut after = |seconds: f64| {
            frames(seconds).for_each(|own| stage.go_on(own));
            (stage.tick.pose, stage.ride.position())
        };
        let (planned, sits) = after(14.);
        assert_eq!(planned, sits);
        assert!(![Position::Standing, Position::Climb].contains(&planned));
        // the second that says so ends at 316, and he does not wait for the mean of three
        assert_eq!(after(3.5), (planned, Position::Standing));
        if pauses {
            stage.grant(Wish::Ride(Command::TogglePause));
            frames(1.).for_each(|own| stage.go_on(own));
        } else {
            let (from, share) = (317, 0.6);
            stage.tick.let_go = Some(LetGo { from, share });
            stage.pedal(FRAME);
        }
        assert_eq!(stage.ride.position(), stage.tick.pose, "{pauses}");
    }
}

/// It would be put where he was, over what is there now. And only one is on its way: a card made of software worked off all
/// that were ordered while the window was dragged, and the memory was full.
#[test]
#[ignore = "needs a graphics card"]
fn a_picture_that_was_on_its_way_for_a_smaller_window_is_not_shown() {
    let store = store("refit-late");
    let (paper, ui) = Paper::by_processor([800, 500], 1.).unwrap();
    let mut stage = stage(&ui, &store, &[]);
    let riding = ui.global::<ui::Riding>();
    let card = paper.card();
    assert!(card.apart);
    stage.read_rider(Who::Her, card.clone());
    stage.await_rider().unwrap();
    stage.grant(Wish::Start);
    until(&mut stage, FRAME, |own| own.shown == Shown::Ride);
    let draws = |stage: &mut Stage| {
        stage.moved = true;
        stage.draw_rider(card).unwrap();
        stage.await_picture().unwrap()
    };
    assert!(draws(&mut stage));
    let fits = |stage: &Stage| {
        let (own, size) = (riding.get_rider().size(), stage.view().frame().size);
        [own.width, own.height] == size && riding.get_rider_grown() == 1.
    };
    assert!(fits(&stage));
    stage.moved = true;
    stage.draw_rider(card).unwrap();
    stage.fetch.as_mut().unwrap().picture.hold_back();
    // somebody drags the window by its corner
    for width in [1000, 1200, 1400, 1600] {
        paper.resize(&ui, [width, width * 5 / 8]);
        stage.go_on(FRAME);
        stage.draw_rider(card).unwrap();
        // no other one was ordered as long as the card is at the first
        assert!(stage.layer.texture().is_none() && stage.moved);
        assert!(!stage.rests() && riding.get_rider_grown() > 1.2);
    }
    stage.fetch.as_mut().unwrap().picture.let_come();
    stage.draw_rider(card).unwrap();
    // the first is not shown, and now there is one for the window as it is
    assert!(riding.get_rider_grown() > 1.9);
    assert!(stage.fetch.as_ref().is_some_and(|own| !own.is_late));
    assert!(stage.await_picture().unwrap() && fits(&stage));
    // whoever waits for a picture gets one that fits
    stage.moved = true;
    stage.draw_rider(card).unwrap();
    paper.resize(&ui, [800, 500]);
    stage.go_on(FRAME);
    assert!(!fits(&stage) && stage.await_picture().unwrap() && fits(&stage));
}
