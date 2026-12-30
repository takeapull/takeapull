//! Workout files on their way into the window: dropped on it, or chosen in the dialog of the system. Under Wayland nothing
//! can be dropped, because winit does not hear of it there.
use super::App;
use crate::{chooser, input::Files as Made, stage::Stage};
use slint::{ComponentHandle, Timer, winit_030::winit::event::WindowEvent};
use std::{
    cell::{Cell, RefCell},
    path::PathBuf,
    rc::Rc,
    time::Duration,
};

/// Every file that is dropped comes by itself. Those that come within so long were dropped together.
const TOGETHER: Duration = Duration::from_millis(50);

#[derive(Default)]
pub struct Files {
    /// Held over the window, and whether that has changed since the last picture.
    over: RefCell<Vec<PathBuf>>,
    changed: Cell<bool>,
    /// Dropped just now, and those of which all are there.
    dropped: RefCell<Vec<PathBuf>>,
    whole: RefCell<Vec<PathBuf>>,
    /// The dialog stands there.
    pub(super) choosing: Cell<bool>,
}

impl App {
    /// The system tells of files over the window.
    pub(super) fn notice_files(self: &Rc<Self>, event: &WindowEvent) {
        let own = &self.files;
        match event {
            WindowEvent::HoveredFile(file) => own.over.borrow_mut().push(file.clone()),
            WindowEvent::HoveredFileCancelled => own.over.borrow_mut().clear(),
            WindowEvent::DroppedFile(file) => {
                own.over.borrow_mut().clear();
                own.dropped.borrow_mut().push(file.clone());
                if own.dropped.borrow().len() == 1 {
                    let app = Rc::downgrade(self);
                    Timer::single_shot(TOGETHER, move || {
                        if let Some(app) = app.upgrade() {
                            app.take_files(app.files.dropped.take());
                        }
                    });
                }
            }
            _ => return,
        }
        own.changed.set(true);
        self.look_soon();
    }

    /// Files that nobody holds, as a system tells of real ones.
    pub(super) fn make_up_files(self: &Rc<Self>, own: Made) {
        let (files, event) = match own {
            Made::Held(files) => (
                files,
                WindowEvent::HoveredFile as fn(PathBuf) -> WindowEvent,
            ),
            Made::Dropped(files) => (files, WindowEvent::DroppedFile as _),
        };
        let events = files.into_iter().map(event);
        events.for_each(|event| self.notice_files(&event));
    }

    fn take_files(self: &Rc<Self>, files: Vec<PathBuf>) {
        self.files.whole.borrow_mut().extend(files);
        self.look_soon();
    }

    /// The system is still in the middle of something, so the next picture comes after that.
    fn look_soon(self: &Rc<Self>) {
        let app = Rc::downgrade(self);
        Timer::single_shot(Duration::ZERO, move || {
            app.upgrade().iter().for_each(App::frame);
        });
    }

    /// Gives the stage what has come since the last picture.
    pub(super) fn hand_files(&self, stage: &mut Stage) {
        if self.files.changed.take() {
            stage.hold_over(&self.files.over.borrow());
        }
        let files = self.files.whole.take();
        if !files.is_empty() {
            stage.open_files(&files);
        }
    }

    /// Lets somebody choose files. The window goes on meanwhile, so nobody may hold the stage.
    pub(super) fn choose(self: &Rc<Self>) {
        if self.files.choosing.replace(true) {
            return;
        }
        self.step_aside();
        let (app, ui) = (Rc::downgrade(self), self.ui.upgrade());
        let over = ui.as_ref().map(ComponentHandle::window);
        chooser::choose(over, move |files| {
            let Some(app) = app.upgrade() else { return };
            app.files.choosing.set(false);
            app.step_back();
            match files {
                Some(files) => app.take_files(files),
                None => app.stage.borrow_mut().cannot_choose(),
            }
            app.look_soon();
        });
    }

    /// The window goes, and nobody would open what is chosen now.
    pub(super) fn put_files_away(&self) {
        if self.files.choosing.replace(false) {
            chooser::put_away();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        super::tests::{pictures, world},
        *,
    };
    use crate::{headless::Paper, scratch::Folder, ui};
    use std::fs;
    use takeapull_formats::LARGEST_FILE;

    fn workout(seconds: usize) -> String {
        let step = format!(r#"<SteadyState Duration="{seconds}" Power="0.6"/>"#);
        format!("<workout_file><workout>{step}</workout></workout_file>")
    }

    #[test]
    fn files_that_are_dropped_together_open_together() {
        let dir = Folder::new("dropped");
        let file = |(i, name): (usize, &str)| {
            let path = dir.join(format!("{name}.zwo"));
            fs::write(&path, workout(600 + 60 * i)).unwrap();
            path
        };
        let files: Vec<_> = ["one", "two", "three"]
            .into_iter()
            .enumerate()
            .map(file)
            .collect();
        let (paper, ui) = Paper::by_processor([1000, 600], 1.).unwrap();
        let app = App::new(&ui, world(), None, None);
        ui.show().unwrap();
        pictures(&paper, 0.2);
        // the system tells of one after the other
        let over = ui.global::<ui::Files>();
        for own in &files {
            app.notice(&WindowEvent::HoveredFile(own.clone()));
        }
        pictures(&paper, 0.2);
        assert!(over.get_over() && over.get_opens());
        app.notice(&WindowEvent::HoveredFileCancelled);
        pictures(&paper, 0.2);
        assert!(!over.get_over());
        app.make_up_files(Made::Held(files.clone()));
        app.make_up_files(Made::Dropped(files));
        pictures(&paper, 0.4);
        let first = ui.global::<ui::First>();
        assert!(!over.get_over() && first.get_looking());
        assert_eq!(first.get_found(), "3");
        // and those that come later by themselves
        app.make_up_files(Made::Dropped(vec![dir.join("one.zwo")]));
        pictures(&paper, 0.4);
        assert!(!first.get_looking());
        assert_eq!(first.get_reason(), "You have this one already");
    }
    #[test]
    fn a_file_that_is_too_large_is_refused_whether_it_is_chosen_or_dropped() {
        let dir = Folder::new("too-large");
        // workouts like any other, but for the spaces at the end of one
        let (small, large) = (dir.join("small.zwo"), dir.join("large.zwo"));
        fs::write(&small, workout(900)).unwrap();
        let spaces = " ".repeat(LARGEST_FILE as usize);
        fs::write(&large, workout(660) + &spaces).unwrap();
        let (paper, ui) = Paper::by_processor([1000, 600], 1.).unwrap();
        let app = App::new(&ui, world(), None, None);
        ui.show().unwrap();
        pictures(&paper, 0.2);
        let first = ui.global::<ui::First>();
        let ways: [fn(&Rc<App>, &PathBuf); 2] = [
            |app, own| app.take_files(vec![own.clone()]),
            |app, own| _ = app.notice(&WindowEvent::DroppedFile(own.clone())),
        ];
        for comes in ways {
            let before = first.get_name();
            comes(&app, &large);
            pictures(&paper, 0.4);
            let sentence = "large.zwo is too large for a workout. Files up to 1 MB open";
            assert_eq!(first.get_said(), sentence);
            assert_eq!(first.get_name(), before);
            // the other one opens in the same way
            comes(&app, &small);
            pictures(&paper, 0.4);
            assert_eq!(
                (first.get_name().as_str(), first.get_said().as_str()),
                ("small", "")
            );
        }
    }
}
