//! What the ride screen says of a trainer that does not hold the target, in pictures.
use super::picture::{Picture, ride};
use crate::headless::Paper;

/// Between the numbers and the rider, over the highest wire that there is.
const ROOM: [f32; 4] = [320., 90., 700., 200.];
/// These words stand 16 over the middle of the highest wire, as a figure over its own. That is less by the weight of the
/// wire and by the pixels at both ends, each of which is nearly 2 in the smallest window.
const AIR: f32 = 10.;

#[test]
fn what_is_said_of_the_trainer_is_clear_of_the_wire_wherever_that_runs() {
    // the usual window, the smallest, and that on the smallest screen
    for (size, scale) in [([1600, 1000], 1.), ([1000, 600], 1.), ([878, 408], 2.)] {
        // the platform of Slint belongs to a thread
        let look = move || {
            let (paper, ui) = Paper::by_processor(size, scale).unwrap();
            let picture = |events: &[&str]| {
                let mut stage = ride(&ui, events, &[], 1943.);
                Picture::of(&paper, &mut stage, size, scale)
            };
            let mut places = Vec::new();
            // the wire over the line of the target, on it and below it
            for wire in ["off:1900-1950:1.33", "off:1900-1950:1", "off:1900-1950:0.7"] {
                let without = picture(&[wire]);
                assert_eq!(without.within(ROOM), None, "{wire}");
                for brake in ["erg-off:1900-1950", "deaf:1900-"] {
                    let words = picture(&[wire, brake]).within(ROOM).unwrap();
                    let [left, top, right, bottom] = words;
                    let around = [left - AIR, top - AIR, right + AIR, bottom + AIR];
                    assert_eq!(without.within(around), None, "{wire} {brake} {words:?}");
                    places.push(words);
                }
            }
            // each sentence has its own length, and neither moves with the wire
            let [refuses, silent] = [places[0], places[1]];
            assert!(refuses[2] < silent[2] - 5., "{places:?}");
            assert!(places.chunks(2).all(|own| own == [refuses, silent]));
        };
        std::thread::spawn(look).join().unwrap();
    }
}
