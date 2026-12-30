//! What keeps the computer awake under a ride.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use takeapull_ride::awake::{Beat, Held, Keeps, Stays};
use tokio::time::Instant;

struct Counts(Arc<Mutex<Vec<Keeps>>>, Keeps);

impl Drop for Counts {
    fn drop(&mut self) {
        self.0.lock().unwrap().retain(|own| *own != self.1);
    }
}

#[tokio::test]
async fn the_display_sleeps_in_a_long_pause_and_the_ride_never() {
    let awake = Arc::new(Mutex::new(Vec::new()));
    let own = awake.clone();
    let holds = move |keeps| -> Held {
        own.lock().unwrap().push(keeps);
        Box::new(Counts(own.clone(), keeps))
    };
    let is_on = |what| awake.lock().unwrap().contains(&what);
    let begun = Instant::now();
    let mut stays = Stays::new(Arc::new(holds), begun);
    let ten_minutes = Duration::from_secs(600);
    assert_eq!(stays.dims(), Some(begun + ten_minutes));
    stays.go_on();
    assert_eq!(stays.dims(), None);
    let later = begun + Duration::from_secs(1000);
    stays.pause(later);
    assert_eq!(stays.dims(), Some(later + ten_minutes));
    assert!(is_on(Keeps::App) && is_on(Keeps::Display));
    stays.dim();
    assert_eq!(stays.dims(), None);
    assert!(is_on(Keeps::App) && !is_on(Keeps::Display));
    stays.go_on();
    assert!(is_on(Keeps::Display));
    drop(stays);
    assert!(awake.lock().unwrap().is_empty());
}

#[test]
fn a_computer_that_slept_is_noticed_once() {
    let wall = Arc::new(Mutex::new(Duration::ZERO));
    let own = wall.clone();
    let mut beat = Beat::by(move || *own.lock().unwrap());
    let slept = [1, 600, 1].map(|seconds| {
        *wall.lock().unwrap() += Duration::from_secs(seconds);
        beat.has_slept()
    });
    assert_eq!(slept, [false, true, false]);
}
