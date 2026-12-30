//! What the rider asks for with a key or the pointer. It is noted down and granted before the next picture.
use super::{Launch, Shown, Stage};
use crate::{
    calendar, check,
    feed::{Command, event::Sensor, today::all},
    first, launch, progress, settings,
    summary::Summary,
    ui,
};
use slint::ComponentHandle;
use std::path::PathBuf;
use takeapull_core::{device::AdapterState, workout::Scaling};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Wish {
    /// Enough of the title.
    EndTitle,
    First(first::Ask),
    Start,
    /// The ride, now that the trainer is awake; or something else than wait for it.
    Begin,
    LookAround,
    Ride(Command),
    End,
    /// It was so hard, from 1 to 10.
    Effort(usize),
    /// Why the ride did not go to plan: a place in the row of the words.
    Why(usize),
    Done,
    ShowFile,
    Calendar(calendar::Ask),
    Progress(progress::Ask),
    /// Another place of the app.
    Go(ui::Room),
    Settings(settings::Ask),
    /// Out of what was opened on the settings, or out of them.
    Back,
    ShowRides,
    ShowBluetooth,
    /// The page of the newer version.
    ShowNewer,
    /// No more of that version.
    SkipNewer,
    /// Whether the app may look for one.
    AnswerNewer(bool),
    /// The check of the trainer.
    Check(check::Ask),
    /// The list of the trainers nearby.
    ChooseTrainer,
    /// Files of the rider's own.
    ChooseFiles,
    /// The workout of such a file goes out of the library, or comes back.
    Remove,
    /// The window fills the screen, or does not any more.
    FillScreen(bool),
    /// The other one of the two.
    ChangeFilling,
    Quit,
    /// The app anew in another window: on the simulator, or from there on the rider's own trainer.
    Anew,
}

/// What another program is to show. A picture has nobody to show it to.
#[derive(Clone, Debug, PartialEq)]
pub enum Outside {
    Folder(PathBuf),
    /// A file in its folder.
    File(PathBuf),
    /// The page of the system on which Bluetooth is switched on, or that on which an app is allowed to use it.
    Bluetooth,
    Permission,
    /// The page of the latest version of the app.
    Newer,
    /// The form for the report of a trainer, filled in. GitHub has what is in the address as soon as it is opened, so this is
    /// here only if somebody has pressed the key for it.
    Form(String),
}

impl Stage {
    /// Listens to the keys and the pointer. `heard`: there is something new to do.
    pub fn listen(&self, heard: impl Fn() + Clone + 'static) {
        let wish = |wish: Wish| {
            let (wishes, heard) = (self.wishes.clone(), heard.clone());
            move || {
                wishes.borrow_mut().push(wish);
                heard();
            }
        };
        let place = |own: i32| own.max(0) as usize;
        let pause = self.ui.global::<ui::Pause>();
        self.ui
            .global::<ui::Riding>()
            .on_pause(wish(Wish::Ride(Command::TogglePause)));
        pause.on_go_on(wish(Wish::Ride(Command::TogglePause)));
        pause.on_skip(wish(Wish::Ride(Command::SkipStep)));
        pause.on_end(wish(Wish::End));
        let ask = self.asking(&heard, |percent| Wish::Ride(Command::Scale(percent)));
        pause.on_make_harder(ask);

        let first = self.ui.global::<ui::First>();
        self.ui.global::<ui::Title>().on_end(wish(Wish::EndTitle));
        first.on_start(wish(Wish::Start));
        first.on_look(wish(Wish::First(first::Ask::Look)));
        first.on_home(wish(Wish::First(first::Ask::Home)));
        let ask = |to: fn(usize) -> first::Ask| {
            self.asking(&heard, move |own| Wish::First(to(place(own))))
        };
        first.on_pick(ask(first::Ask::Pick));
        first.on_choose(ask(first::Ask::Choose));
        first.on_go(self.asking(&heard, |by| Wish::First(first::Ask::Go(by))));
        first.on_page(self.asking(&heard, |by| Wish::First(first::Ask::Page(by))));
        first.on_to_end(self.asking(&heard, |last| Wish::First(first::Ask::End(last))));
        first.on_open(wish(Wish::ChooseFiles));
        first.on_remove(wish(Wish::Remove));
        first.on_scroll(self.asking(&heard, |by| Wish::First(first::Ask::Scroll(by))));

        let launch = self.ui.global::<ui::Launch>();
        launch.on_begin(wish(Wish::Begin));
        launch.on_look_around(wish(Wish::LookAround));
        launch.on_show_system(wish(Wish::ShowBluetooth));
        launch.on_choose(wish(Wish::ChooseTrainer));
        launch.on_check(wish(Wish::Check(check::Ask::Begin)));

        let check = self.ui.global::<ui::Check>();
        check.on_press(self.asking(&heard, move |own| {
            Wish::Check(check::Ask::Press(place(own)))
        }));
        check.on_by_key(self.asking(&heard, |own| Wish::Check(check::Ask::Key(own))));
        check.on_stop(wish(Wish::Check(check::Ask::Stop)));
        check.on_copy(wish(Wish::Check(check::Ask::Copy)));
        check.on_turn_back(wish(Wish::Check(check::Ask::TurnBack)));

        self.ui.global::<ui::Anew>().on_open(wish(Wish::Anew));

        let full_screen = self.ui.global::<ui::FullScreen>();
        full_screen.on_choose(self.asking(&heard, |own| Wish::FillScreen(own == 0)));
        full_screen.on_change(wish(Wish::ChangeFilling));
        full_screen.on_quit(wish(Wish::Quit));

        let summary = self.ui.global::<ui::Summary>();
        summary.on_done(wish(Wish::Done));
        summary.on_show_file(wish(Wish::ShowFile));
        summary.on_choose(self.asking(&heard, move |own| Wish::Effort(place(own))));
        summary.on_say_why(self.asking(&heard, move |own| Wish::Why(place(own))));
        self.ui
            .global::<ui::Rooms>()
            .on_go(self.asking(&heard, Wish::Go));

        let calendar = self.ui.global::<ui::Calendar>();
        calendar.on_enter(wish(Wish::Calendar(calendar::Ask::Enter)));
        calendar.on_remove(wish(Wish::Calendar(calendar::Ask::Remove)));
        calendar.on_today(wish(Wish::Calendar(calendar::Ask::Today)));
        let ask =
            |to: fn(i32) -> calendar::Ask| self.asking(&heard, move |own| Wish::Calendar(to(own)));
        calendar.on_pick(ask(|own| calendar::Ask::Pick(own.max(0) as usize)));
        calendar.on_go(ask(calendar::Ask::Days));
        calendar.on_weeks(ask(calendar::Ask::Weeks));
        calendar.on_page(ask(calendar::Ask::Page));
        calendar.on_scroll(self.asking(&heard, |by| Wish::Calendar(calendar::Ask::Scroll(by))));

        let progress = self.ui.global::<ui::Progress>();
        progress.on_go(self.asking(&heard, |by| Wish::Progress(progress::Ask::Go(by))));
        progress.on_pick(self.asking(&heard, |x| Wish::Progress(progress::Ask::Pick(x))));

        let settings = self.ui.global::<ui::Settings>();
        let ask = |to: fn(usize) -> settings::Ask| {
            self.asking(&heard, move |own| Wish::Settings(to(place(own))))
        };
        settings.on_take(ask(settings::Ask::Take));
        settings.on_choose_rider(ask(settings::Ask::Rider));
        settings.on_choose_tones(ask(settings::Ask::Tones));
        settings.on_choose_motion(ask(settings::Ask::Motion));
        let news = self.ui.global::<ui::News>();
        news.on_choose(ask(settings::Ask::Newer));
        news.on_open(wish(Wish::ShowNewer));
        news.on_skip(wish(Wish::SkipNewer));
        news.on_answer(self.asking(&heard, Wish::AnswerNewer));
        settings.on_open(self.asking(&heard, |source| {
            Wish::Settings(settings::Ask::Open(match source {
                ui::Source::Trainer => Sensor::Power,
                ui::Source::Heart => Sensor::Heart,
            }))
        }));
        settings.on_close(wish(Wish::Settings(settings::Ask::Close)));
        settings.on_forget(wish(Wish::Settings(settings::Ask::Forget)));
        settings.on_check(wish(Wish::Check(check::Ask::Begin)));
        settings.on_back(wish(Wish::Back));
        settings.on_show_files(wish(Wish::ShowRides));
        settings.on_show_system(wish(Wish::ShowBluetooth));
        let (wishes, listens) = (self.wishes.clone(), heard.clone());
        let numbers = self.ui.global::<ui::Numbers>();
        numbers.on_by(move |number, by| {
            wishes.borrow_mut().push(match number {
                ui::Number::Easy => Wish::Check(check::Ask::Easier(launch::STEP * by)),
                _ => Wish::Settings(settings::Ask::By(number, by)),
            });
            listens();
        });
        let wishes = self.wishes.clone();
        numbers.on_set(move |number, to| {
            wishes.borrow_mut().push(match number {
                ui::Number::Easy => Wish::Check(check::Ask::Easy(to)),
                _ => Wish::Settings(settings::Ask::Set(number, to)),
            });
            heard();
        });
    }

    /// Notes down what is asked for with a number or a name.
    fn asking<T>(
        &self,
        heard: &(impl Fn() + Clone + 'static),
        wish: impl Fn(T) -> Wish + 'static,
    ) -> impl Fn(T) + 'static {
        let (wishes, heard) = (self.wishes.clone(), heard.clone());
        move |own| {
            wishes.borrow_mut().push(wish(own));
            heard();
        }
    }

    pub(super) fn grant(&mut self, wish: Wish) {
        match (wish, self.shown) {
            (Wish::Anew, _) => self.ask_for_other_window(),
            (Wish::FillScreen(on), _) => self.want_filling(on),
            (Wish::ChangeFilling, _) => self.want_filling(!self.filling.on),
            (Wish::Quit, _) => self.want_to_quit(),
            (Wish::AnswerNewer(yes), _) => self.answer_newer(yes),
            (Wish::SkipNewer, _) => self.skip_news(),
            // no ride begins in a window that is about to go
            (Wish::Start | Wish::Begin | Wish::Check(check::Ask::Begin), _)
                if self.waits_for_other_window() => {}
            (Wish::Check(ask), _) => self.ask_check(ask),
            // that of the first launch goes on to where the trainer wakes up
            (Wish::EndTitle, Shown::Title(_)) if self.launch.is_some() => self.wait_for_trainer(),
            (Wish::EndTitle, Shown::Title(_)) => self.shown = Shown::First,
            (Wish::First(first::Ask::Look | first::Ask::Home), Shown::First)
                if self.first.is_for_day() =>
            {
                self.back_to_calendar();
            }
            (Wish::First(ask), Shown::First) => self.ask_first(ask),
            (Wish::ChooseFiles, _) => self.wish_for_files(),
            (Wish::Remove, Shown::First) => self.remove(),
            (Wish::Start, Shown::First) if self.first.is_for_day() => self.put(),
            (Wish::Start, Shown::First) => self.start(),
            (Wish::Begin, Shown::Launch) if self.launch.as_ref().is_some_and(Launch::is_ready) => {
                if self.begin() {
                    self.shown = Shown::Ride;
                }
            }
            (Wish::LookAround, Shown::Launch) => self.look_around(),
            (Wish::ChooseTrainer, Shown::Launch) => self.choose_trainer(),
            (Wish::Settings(settings::Ask::By(ui::Number::Ftp, by)), Shown::Launch) => {
                self.change_ftp(settings::Ask::By(ui::Number::Ftp, launch::STEP * by));
            }
            (Wish::Settings(ask @ settings::Ask::Set(ui::Number::Ftp, _)), Shown::Launch) => {
                self.change_ftp(ask);
            }
            (Wish::Ride(command), Shown::Ride) => {
                self.feed.command(command, self.now);
            }
            (Wish::End, Shown::Ride) => self.end(),
            (Wish::Effort(effort), Shown::Summary) => self.say(|own| own.choose(effort)),
            (Wish::Why(place), Shown::Summary) => self.say(|own| own.say_why(place)),
            (
                Wish::Settings(
                    ask @ (settings::Ask::By(ui::Number::MaxHeart, _)
                    | settings::Ask::Set(ui::Number::MaxHeart, _)),
                ),
                Shown::Summary,
            ) if self.summary.as_ref().is_some_and(Summary::asks_max_heart) => {
                self.panel.ask(ask, &mut self.own, &mut self.devices);
                self.heed_settings();
            }
            (Wish::ShowFile, Shown::Summary) => self.show_file(),
            (Wish::Done, Shown::Summary) if std::mem::take(&mut self.from_calendar) => {
                (self.summary, self.told) = (None, None);
                self.shown = Shown::Calendar;
            }
            (Wish::Done, Shown::Summary) => self.done(),
            (Wish::Calendar(ask), Shown::Calendar) => self.ask_calendar(ask),
            (Wish::Progress(ask), Shown::Progress) => self.progress.ask(ask, self.fit),
            (
                Wish::Go(room),
                Shown::First | Shown::Calendar | Shown::Progress | Shown::Settings,
            ) => self.go(room),
            (Wish::Settings(ask), Shown::Settings) => {
                let had_tones = self.own.has_tones();
                let trainer = self.panel.looks_for(Sensor::Power);
                let took = self.panel.ask(ask, &mut self.own, &mut self.devices);
                self.try_tones(had_tones);
                self.heed_settings();
                // whoever came here only for that wants to ride
                if self.launch.is_some() && (ask == settings::Ask::Close || took && trainer) {
                    self.back_to_trainer();
                }
            }
            (Wish::Back, Shown::Settings) if self.panel.is_open() => {
                self.grant(Wish::Settings(settings::Ask::Close));
            }
            (Wish::Back, Shown::Settings) if self.launch.is_some() => self.back_to_trainer(),
            (Wish::Back, Shown::Settings) => self.go(ui::Room::Today),
            (Wish::ShowRides, Shown::Settings) => {
                self.outside.extend(self.own.rides().map(Outside::Folder));
            }
            (Wish::ShowBluetooth, Shown::Settings | Shown::Launch) => {
                let refused = self.devices.bluetooth() == AdapterState::NotAllowed;
                let page = match refused {
                    true => Outside::Permission,
                    false => Outside::Bluetooth,
                };
                self.outside.push(page);
            }
            (
                Wish::ShowNewer,
                Shown::First | Shown::Calendar | Shown::Progress | Shown::Settings,
            ) => self.read_news(),
            // too late
            _ => {}
        }
    }

    fn ask_first(&mut self, ask: first::Ask) {
        let (shows, scaling) = (self.is_simulated(), Scaling::new(self.own.ftp()));
        let all = || all(self.diary.library(), shows, scaling);
        self.first.ask(ask, all, self.fit);
    }

    pub(super) fn go(&mut self, room: ui::Room) {
        let for_day = self.shown == Shown::First && self.first.is_for_day();
        if self.shown == Shown::Settings && room != ui::Room::Settings {
            self.leave_settings();
            if self.launch.is_some() {
                self.look_around();
            }
        }
        match room {
            ui::Room::Today if self.shown == Shown::First && !for_day => {
                self.ask_first(first::Ask::Home);
            }
            ui::Room::Today => {
                self.renew_first();
                self.shown = Shown::First;
            }
            ui::Room::Calendar if for_day => self.back_to_calendar(),
            ui::Room::Calendar => self.open_calendar(),
            ui::Room::Settings => {
                if for_day {
                    self.renew_first();
                }
                self.own.look();
                self.shown = Shown::Settings;
                self.moved = true;
                // whoever comes here may have just switched something on
                self.devices.hurry();
            }
            ui::Room::Progress => {
                if for_day {
                    self.renew_first();
                }
                self.progress.open(&mut self.diary);
                self.shown = Shown::Progress;
            }
        }
    }
}
