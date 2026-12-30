//! What the window says of a ride that cannot be written, and what is stored of it.
use super::{
    Live,
    beside::Beside,
    tests::{KEY, simulated},
};
use crate::scratch::store;
use std::{fs, path::Path};
use takeapull_store::{Store, read_rr, read_session, recorder::AGAIN_S};

/// A file is where the folder of the rides should be, and nothing can be recorded.
fn lock(store: &Store) {
    fs::remove_dir_all(store.sessions_dir()).unwrap();
    fs::write(store.sessions_dir(), "").unwrap();
}

fn unlock(store: &Store) {
    fs::remove_file(store.sessions_dir()).unwrap();
    fs::create_dir(store.sessions_dir()).unwrap();
}

fn ride(store: Option<&Store>, to: f64) -> Live {
    let workout = crate::feed::script::workout(KEY).unwrap();
    let mut live = simulated(workout, &[], false);
    live.begin(store.cloned(), Beside::default()).unwrap();
    live.go_to(to);
    live
}

/// What is told of the ride is what is in its files, and there is nothing else.
fn is_whole(store: &Store, dir: &Path, live: &mut Live) {
    let own = live.recorded().unwrap();
    assert!(!own.over.failed && own.over.dir.as_deref() == Some(dir));
    let files = read_session(dir).unwrap();
    assert!(files.session.is_finished());
    assert_eq!((files.samples, files.events), (own.rows, own.over.events));
    let rr = read_rr(dir).unwrap();
    assert!(!rr.is_empty() && rr == own.over.rr);
    // of two parts of one ride the store shows only one
    let all = fs::read_dir(store.sessions_dir()).unwrap().count();
    assert!(store.session_dirs().unwrap() == [dir] && all == 1);
}

#[test]
fn a_ride_that_nobody_could_write_at_first_is_written_as_soon_as_somebody_can() {
    let store = store("late");
    lock(&store);
    let mut live = ride(Some(&store), 100.);
    assert!(live.at().unsaved);
    unlock(&store);
    // it is not tried in every second
    live.go_to(101.);
    assert!(live.at().unsaved);
    live.go_to(101. + f64::from(AGAIN_S));
    assert!(!live.at().unsaved);
    let dirs = store.session_dirs().unwrap();
    assert_eq!(dirs.len(), 1);
    // from here on it is written second by second, so a crash would lose nothing of it
    live.go_to(1000.);
    let before = read_session(&dirs[0]).unwrap();
    assert!(!before.session.is_finished() && before.samples.len() >= 999);
    live.close();
    is_whole(&store, &dirs[0], &mut live);
}

#[test]
fn a_ride_that_nobody_could_write_to_its_end_is_written_with_its_end() {
    let store = store("end");
    lock(&store);
    let mut live = ride(Some(&store), 95.);
    unlock(&store);
    live.close();
    let dirs = store.session_dirs().unwrap();
    is_whole(&store, &dirs[0], &mut live);
    assert!(dirs[0].join("summary.json").is_file());
}

#[test]
fn a_ride_without_a_folder_says_so_from_its_first_second() {
    let mut live = ride(None, 0.);
    live.go_on(1.);
    assert!(live.at().waits && !live.at().unsaved);
    live.go_to(3.);
    assert!(!live.at().waits && live.at().unsaved);
    // and the next one begins without a word of it
    let store = store("next");
    live.end();
    live.go_on(1.);
    live.begin(Some(store.clone()), Beside::default()).unwrap();
    live.go_to(5.);
    assert!(!live.at().unsaved);
    // it writes to the end, and the folder goes after it
    drop(live);
}

/// By the clock of the computer, and with a file that nobody can open until somebody reads it.
#[cfg(unix)]
#[test]
fn a_window_that_closes_lets_the_trainer_go_before_the_folder_answers() {
    use crate::feed::script;
    use std::{
        process::Command,
        thread,
        time::{Duration, Instant},
    };
    use takeapull_ride::LinkState;
    const SOON: Duration = Duration::from_secs(3);

    let store = store("hangs");
    let workout = script::workout(KEY).unwrap();
    let mut live = simulated(workout, &[], true);
    let state = live.crew.state.clone();
    let is_linked = || state.borrow().trainer.link == LinkState::Connected;
    let wait = |is: &mut dyn FnMut() -> bool, limit| {
        let begins = Instant::now();
        while !is() {
            assert!(begins.elapsed() < limit, "it takes too long");
            thread::sleep(Duration::from_millis(5));
        }
    };
    wait(&mut || is_linked(), 5 * SOON);
    live.begin(Some(store.clone()), Beside::default()).unwrap();
    let mut rides = || {
        live.go_on(0.);
        live.at().ridden.len() >= 3
    };
    wait(&mut rides, 10 * SOON);
    let dir = store.session_dirs().unwrap().remove(0);
    let hangs = dir.join("summary.json.tmp");
    let made = Command::new("mkfifo").arg(&hangs).status().unwrap();
    assert!(made.success());
    let ends = Instant::now();
    thread::scope(|scope| {
        // somebody else sees when the trainer has let go, and only then the folder answers
        let gone = scope.spawn(|| {
            while state.has_changed().is_ok() && is_linked() && ends.elapsed() < 2 * SOON {
                thread::sleep(Duration::from_millis(5));
            }
            let gone = ends.elapsed();
            assert!(!read_session(&dir).unwrap().session.is_finished());
            fs::read(&hangs).unwrap();
            gone
        });
        assert!(live.close());
        let gone = gone.join().unwrap();
        assert!(gone < SOON, "{gone:?}");
    });
    // Linux syncs no pipe: there the summary has failed, and all of the ride was written once more, into a new folder
    let own = store.session_dirs().unwrap().remove(0);
    assert!(own == dir || own.join("summary.json").is_file());
    assert!(read_session(&own).unwrap().samples.len() >= 3);
    is_whole(&store, &own, &mut live);
}
