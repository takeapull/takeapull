//! The app in its window.
mod anew;
#[cfg(test)]
mod anew_tests;
pub mod closing;
#[cfg(test)]
mod closing_tests;
mod files;
mod filling;
#[cfg(test)]
mod filling_tests;
mod front;
mod keys;
#[cfg(test)]
mod keys_tests;
mod opening;
mod pictures;
mod pointer;
#[cfg(all(test, target_os = "macos"))]
mod slow_tests;
#[cfg(test)]
mod tests;

use crate::{
    alert::{self, Says},
    anew::{Frame, Way},
    args::{Args, Fills},
    card::{self, Card},
    fault,
    feed::live::{WayOut, beside::Beside},
    input::Inputs,
    leave::{By, Ended, Ways, heed_signals},
    outside,
    rider::Who,
    stage::{Outside, Stage, World},
    title::Kind,
    tones::speaker::Speaker,
    ui,
};
use anyhow::{Context, Result};
pub use filling::frame;
use opening::{Opening, Screen};
use pictures::Pictures;
use slint::{
    CloseRequestResponse, ComponentHandle, GraphicsAPI, LogicalSize, RenderingState, Timer,
    TimerMode,
    winit_030::{
        EventResult, WinitWindowAccessor,
        winit::{
            event::WindowEvent, event_loop::ActiveEventLoop, monitor::MonitorHandle,
            window::WindowAttributes,
        },
    },
};
use std::{
    cell::{Cell, OnceCell, RefCell},
    rc::{Rc, Weak},
    sync::Arc,
    time::{Duration, Instant},
};
use takeapull_core::text;
use takeapull_ride::{
    Connections, Kept, Known, TraceSender,
    awake::{self, Beat},
};
use takeapull_store::WindowFrame;
use tokio::sync::Notify;

/// The app has a window. Only [`run`] says so, and without it nobody comes near Bluetooth: no picture and no test. It hears when
/// the window is in front of the rider.
pub struct Open(
    #[cfg_attr(test, expect(dead_code, reason = "a test never comes near Bluetooth"))] Arc<Notify>,
);

impl Open {
    /// The trainer and the strap around this computer. The first time the system asks the rider whether the app may, and that
    /// belongs over a window that is there: a question that comes before it takes the front away from it.
    #[cfg(not(test))]
    #[expect(clippy::disallowed_methods, reason = "this is the one place")]
    pub fn connect(&self, known: Known, kept: Kept, trace: Option<TraceSender>) -> Connections {
        let seen = self.0.clone();
        Connections::bluetooth(known, kept, trace, async move { seen.notified().await })
    }

    #[cfg(test)]
    pub fn connect(&self, _: Known, _: Kept, _: Option<TraceSender>) -> Connections {
        unreachable!("a test never comes near Bluetooth")
    }
}

/// What a desktop of Linux knows the app by: the file with this name in `linux/` has its icon and what else there is to say.
/// macOS knows it by the same one, see `macos/Info.plist`.
const NAME: &str = "io.github.takeapull.takeapull";
/// How often a screen on which nothing moves is looked at.
const LOOKS: Duration = Duration::from_millis(250);
/// The same where the card is still at the last picture, and while a window that somebody has closed waits for the trainer.
const NEAR: Duration = Duration::from_millis(8);

/// How far the window has come since it was asked for. Every step is made once, mostly in this order.
#[derive(Default)]
struct Birth {
    /// The system has said something of it.
    is_known: Cell<bool>,
    /// There is what draws it.
    can_be_seen: Cell<bool>,
    /// It stands before the other windows, and does so by itself never again.
    is_forward: Cell<bool>,
    /// It has had the keys of the keyboard.
    has_had_keys: Cell<bool>,
    /// There is a picture in it.
    has_picture: Cell<bool>,
    /// Another window has waited for that, and knows it.
    is_told: Cell<bool>,
}

/// What the stage wants of its window. It says each of them once.
enum Wants {
    Question,
    Files,
    ToQuit,
    /// The whole screen, or not any more.
    Filling(bool),
    OtherWindow(Way),
}

impl Wants {
    fn of(stage: &mut Stage) -> Vec<Self> {
        let all = [
            stage.asks().then_some(Self::Question),
            stage.chooses().then_some(Self::Files),
            stage.wants_to_quit().then_some(Self::ToQuit),
            stage.wants_filling().map(Self::Filling),
            stage.wants_other_window().map(Self::OtherWindow),
        ];
        all.into_iter().flatten().collect()
    }
}

/// What moves the ride on in time.
struct App {
    ui: slint::Weak<ui::App>,
    stage: RefCell<Stage>,
    card: RefCell<Option<Card>>,
    /// The processor draws the window.
    alone: Cell<bool>,
    birth: Birth,
    pictures: Pictures,
    /// Something covers the whole window, or it is minimised.
    covered: Cell<bool>,
    minimised: Cell<bool>,
    /// Another window has the keys.
    behind: Cell<bool>,
    /// When somebody has looked for that last.
    looked: Cell<Duration>,
    /// A question stands beside the window.
    asking: Cell<bool>,
    files: files::Files,
    filling: filling::Filling,
    front: front::Front,
    modifiers: keys::Modifiers,
    pointer: pointer::Pointer,
    anew: anew::Anew,
    way_out: WayOut,
    ended: Ended,
    /// Runs from the moment at which somebody closes the window until that goes.
    closes: Timer,
    timer: Timer,
    /// When the ride began here, how far it has gone on since then, and when the next picture is due.
    begins: Instant,
    gone: Cell<Duration>,
    due: Cell<Duration>,
}

/// `frame`: where the window opens. `title`: what it opens with. `world`: makes what is behind the screens, once there is a window.
pub fn run(
    args: &Args,
    frame: Frame,
    title: Option<Kind>,
    world: impl FnOnce(&Open) -> Result<World>,
) -> Result<()> {
    let own: Rc<OnceCell<Weak<App>>> = Rc::default();
    let there = {
        let own = own.clone();
        move || own.get().and_then(Weak::upgrade)
    };
    let opens = there.clone();
    let ways = Ways {
        opens: move |system: &ActiveEventLoop| {
            opens().iter().for_each(|app| app.fit(frame, system));
        },
        leaves: move || there().iter().for_each(|app| app.leave()),
    };
    let alone = args.processor || !card::is_there();
    let backend = slint::BackendSelector::new()
        .with_winit_custom_application_handler(ways)
        .with_winit_window_attributes_hook(with_icon);
    let backend = match alone {
        true => backend.renderer_name("software".into()),
        false => backend.require_wgpu_30(Default::default()),
    };
    backend.select().context(Says(alert::BLIND))?;
    let ui = ui::App::new().context(Says(alert::BLIND))?;
    let _ = slint::set_xdg_app_id(NAME);
    open_as(&ui, &Opening::before(frame.size.map(f64::from)));
    let seen = Arc::new(Notify::new());
    let mut world = world(&Open(seen.clone()))?;
    let speaker = Speaker::new(world.feed.notes());
    world.beside = Beside {
        hears: Some(Arc::new(move |cue| speaker.hear(cue))),
        holds: Some(Arc::new(awake::hold)),
        beats: Some(Arc::new(Beat::of_the_system)),
        ..Beside::default()
    };
    // nothing moves that need not where the processor has to draw it
    let title = title.filter(|_| !alone);
    let app = App::new(&ui, world, args.at, title);
    app.front.wait_for(seen);
    own.get_or_init(|| Rc::downgrade(&app));
    app.know_begun(args);
    if args.anew {
        app.stage.borrow_mut().go_to_start();
    }
    #[cfg(any(test, debug_assertions))]
    if let Some(state) = args.check {
        app.stage.borrow_mut().pretend(state);
    }
    heed_signals(app.way_out.clone(), app.ended.clone(), ui.as_weak());
    let weak = Rc::downgrade(&app);
    ui.window().on_winit_window_event(move |_, event| {
        let app = weak.upgrade();
        app.map_or(EventResult::Propagate, |app| app.notice(event))
    });
    let inputs = Inputs::new(&args.input);
    match alone {
        true => app.draw_alone(inputs),
        false => app.draw_with(&ui, inputs)?,
    }
    fault::know_way_out(app.way_out.clone());
    let ran = fault::caught(|| Ok(ui.run()?));
    if ran.is_err() {
        app.ended.by(By::Error);
    }
    app.leave();
    ran.context(fault::says())
}

fn screen(own: MonitorHandle) -> Option<Screen> {
    let (fine, begins) = (own.scale_factor(), own.position());
    let size = own.size().to_logical::<f64>(fine);
    let unit = anew::unit(fine);
    let own = Screen {
        begins: [begins.x, begins.y].map(|side| f64::from(side) / fine * unit),
        size: [size.width, size.height],
        unit,
    };
    // X11 tells of a screen without a size where it knows none
    (size.width >= 320. && size.height >= 240.).then_some(own)
}

fn open_as(ui: &ui::App, opening: &Opening) {
    let [width, height] = opening.least.map(|side| side as f32);
    ui.set_least_width(width);
    ui.set_least_height(height);
    let [width, height] = opening.size.map(|side| side as f32);
    ui.window().set_size(LogicalSize::new(width, height));
}

/// The icon in the title and in the task bar, which Windows does not take from the program by itself.
#[cfg(windows)]
fn with_icon(own: WindowAttributes) -> WindowAttributes {
    use slint::winit_030::winit::{
        dpi::PhysicalSize,
        platform::windows::{IconExtWindows, WindowAttributesExtWindows},
        window::Icon,
    };
    // the number that `build.rs` gives it
    let icon = |side| Icon::from_resource(1, Some(PhysicalSize::new(side, side))).ok();
    own.with_window_icon(icon(32)).with_taskbar_icon(icon(64))
}

#[cfg(not(windows))]
fn with_icon(own: WindowAttributes) -> WindowAttributes {
    own
}

impl App {
    fn new(ui: &ui::App, world: World, at: Option<f64>, title: Option<Kind>) -> Rc<Self> {
        let app = Rc::new(Self {
            way_out: world.feed.way_out(),
            ui: ui.as_weak(),
            stage: RefCell::new(Stage::new(ui.clone_strong(), world, at)),
            card: RefCell::default(),
            alone: Cell::default(),
            birth: Birth::default(),
            pictures: Pictures::default(),
            covered: Cell::default(),
            minimised: Cell::default(),
            behind: Cell::default(),
            looked: Cell::default(),
            asking: Cell::default(),
            files: files::Files::default(),
            filling: filling::Filling::default(),
            front: front::Front::default(),
            modifiers: keys::Modifiers::default(),
            pointer: pointer::Pointer::default(),
            anew: anew::Anew::default(),
            ended: Ended::default(),
            closes: Timer::default(),
            timer: Timer::default(),
            begins: Instant::now(),
            gone: Cell::default(),
            due: Cell::default(),
        });
        let weak = Rc::downgrade(&app);
        app.stage.borrow().listen(move || {
            if let Some(app) = weak.upgrade() {
                app.frame();
            }
        });
        let weak = Rc::downgrade(&app);
        ui.on_resized(move || {
            if let Some(app) = weak.upgrade() {
                app.frame();
            }
        });
        let weak = Rc::downgrade(&app);
        ui.window().on_close_requested(move || {
            let app = weak.upgrade();
            app.map_or(CloseRequestResponse::HideWindow, |app| app.close())
        });
        if let Some(at) = at {
            app.stage.borrow_mut().ride_to(at);
        }
        if let Some(title) = title {
            app.stage.borrow_mut().open(title);
        }
        app.frame();
        app
    }

    /// The window is about to be made, and by now it is known for which screen. Wayland does not say so, and keeps the window
    /// on its screen itself.
    fn fit(&self, own: Frame, system: &ActiveEventLoop) {
        let ui = self.ui.upgrade();
        let Some(ui) = ui.filter(|own| !own.window().has_winit_window()) else {
            return;
        };
        let asked = own.size.map(f64::from);
        // a screen may have gone meanwhile
        let before = own.place.and_then(|place| {
            let all: Vec<_> = system.available_monitors().filter_map(screen).collect();
            Some((place, anew::screen_of(place, asked, &all)?))
        });
        let screen = before.map(|own| own.1);
        let screen = screen.or_else(|| system.primary_monitor().and_then(self::screen));
        let (opening, at) = match (before, screen) {
            (Some((place, _)), Some(screen)) => anew::in_place(asked, place, own.fills, screen),
            (None, Some(screen)) => {
                let opening = Opening::new(asked, screen.size);
                (opening, screen.at(&opening))
            }
            (_, None) => (Opening::anywhere(asked), [0.; 2]),
        };
        open_as(&ui, &opening);
        // Windows puts each new window a little lower than the last one, and in the end behind the task bar
        if before.is_some() || cfg!(windows) && screen.is_some() {
            ui.window().set_position(anew::position(at));
        }
        let window = WindowFrame {
            size: opening.size.map(|side| side.round() as u32),
            place: screen.map(|_| at.map(|side| side.round() as i32)),
        };
        // a Mac makes a window that fills the screen out of one that is as large
        if let Some(screen) = screen.filter(|_| anew::MAC && own.fills == Some(Fills::Screen)) {
            open_as(
                &ui,
                &Opening {
                    size: screen.size,
                    ..opening
                },
            );
            ui.window().set_position(anew::position(screen.begins));
        }
        self.begin_filling(&ui, own.fills, window);
    }

    /// Somebody wants the window to go, and the trainer begins to let go. Not while a question stands: that comes to the
    /// front, and the window stays until it is answered. Says whether it goes.
    fn begin_to_go(&self, by: By) -> bool {
        if self.asking.get() {
            alert::come_forward();
            return false;
        }
        self.way_out.take();
        self.ended.by(by);
        true
    }

    /// What the system tells of the window, before Slint does anything about it, or in place of that.
    fn notice(self: &Rc<Self>, event: &WindowEvent) -> EventResult {
        // without a card nothing else tells that there is one
        if self.alone.get() {
            self.is_seen();
            self.fill_first();
        }
        if !self.birth.is_known.replace(true) {
            self.will_tell_other();
            self.limit_wait();
        }
        self.stand_in_front(event);
        self.notice_pointer(event);
        // with a card a Mac draws only what can be seen, and not always with a word of it here: see `draw_with`
        if matches!(event, WindowEvent::RedrawRequested) && (!anew::MAC || self.alone.get()) {
            self.has_picture();
        }
        match event {
            WindowEvent::CloseRequested if !self.begin_to_go(By::Window) => {
                return EventResult::PreventDefault;
            }
            // Slint asks `close` after this
            WindowEvent::CloseRequested => {}
            // what was down already when the window came is nothing that somebody does in it
            WindowEvent::KeyboardInput {
                event,
                is_synthetic: false,
                ..
            } => return self.notice_key(event),
            // Slint has other names for them elsewhere, and there it is not tried
            WindowEvent::ModifiersChanged(own) if anew::MAC => self.modifiers.hold(own.state()),
            WindowEvent::Occluded(own) => self.covered.set(*own),
            WindowEvent::Focused(true) => {
                self.covered.set(false);
                self.behind.set(false);
            }
            WindowEvent::Focused(false) => self.behind.set(true),
            _ => self.notice_files(event),
        }
        // while nobody saw the window the system may have let it sleep
        if let WindowEvent::Occluded(false) | WindowEvent::Focused(true) = event {
            let weak = Rc::downgrade(self);
            Timer::single_shot(Duration::ZERO, move || {
                weak.upgrade().iter().for_each(App::frame);
            });
        }
        EventResult::Propagate
    }

    fn is_seen(&self) {
        self.birth.can_be_seen.set(true);
        fault::window_is_there();
    }

    /// Draws with the card that Slint has, once there is one, and does what the command line asks for.
    fn draw_with(self: &Rc<Self>, ui: &ui::App, inputs: Inputs) -> Result<()> {
        let who = self.stage.borrow().who();
        let weak = Rc::downgrade(self);
        let mut inputs = Some(inputs);
        ui.window().set_rendering_notifier(move |state, api| {
            let Some(app) = weak.upgrade() else { return };
            match (state, api) {
                (RenderingState::RenderingSetup, GraphicsAPI::WGPU30 { device, queue, .. }) => {
                    let card = Card {
                        device: device.clone(),
                        queue: queue.clone(),
                        apart: false,
                    };
                    app.give(card, who);
                    app.fill_first();
                    app.begin_whole();
                }
                (RenderingState::BeforeRendering, _) => {
                    let card = app.card.borrow();
                    card.iter()
                        .for_each(|own| app.pictures.wait_for_window(own));
                }
                (RenderingState::AfterRendering, _) => {
                    let card = app.card.borrow();
                    card.iter().for_each(|own| app.pictures.draw_window(own));
                    if anew::MAC {
                        app.has_picture();
                    }
                    if let Some(inputs) = inputs.take() {
                        play(&app, inputs, Instant::now());
                    }
                }
                (RenderingState::RenderingTeardown, _) => *app.card.borrow_mut() = None,
                _ => {}
            }
        })?;
        Ok(())
    }

    /// Lets the processor draw the window. What there is of a card draws the rider, and without one there are only the numbers.
    fn draw_alone(self: &Rc<Self>, inputs: Inputs) {
        let who = self.stage.borrow().who();
        self.stage.borrow_mut().keep_still();
        self.alone.set(true);
        match Card::apart() {
            Ok(card) => {
                self.stage.borrow_mut().read_rider(who, card.clone());
                *self.card.borrow_mut() = Some(card);
            }
            Err(error) => text::note(format!("There is no picture of the rider: {error:#}")),
        }
        self.begin_whole();
        play(self, inputs, Instant::now());
    }

    /// Once nobody holds the stage any more.
    fn does(self: &Rc<Self>, wanted: &Wants) {
        match wanted {
            Wants::Question => self.ask(),
            Wants::Files => self.choose(),
            Wants::ToQuit => self.quit(),
            Wants::Filling(on) => self.choose_filling(*on),
            Wants::OtherWindow(way) => self.open_anew(way),
        }
    }

    /// Somebody wants to leave the summary of a ride that is stored nowhere.
    fn ask(self: &Rc<Self>) {
        if self.asking.get() {
            return alert::come_forward();
        }
        // The window goes on under a question, so nobody may hold the stage meanwhile.
        let unsaved = self.stage.borrow_mut().unsaved();
        let Some(sentence) = unsaved else {
            return;
        };
        self.asking.set(true);
        self.step_aside();
        let (app, ui) = (Rc::downgrade(self), self.ui.upgrade());
        let over = ui.as_ref().map(ComponentHandle::window);
        alert::ask_beside(over, sentence, "Go on without the ride", move |answer| {
            let app = app.upgrade().filter(|own| own.asking.replace(false));
            let Some(app) = app else { return };
            // without an answer it stays where it is
            if let Some(answer) = answer {
                app.stage.borrow_mut().answer(answer);
            }
            app.step_back();
            app.frame();
        });
    }

    /// There is something to draw the rider with.
    fn give(&self, card: Card, who: Who) {
        self.stage.borrow_mut().read_rider(who, card.clone());
        *self.card.borrow_mut() = Some(card);
        self.is_seen();
    }

    /// Whether nobody can see the window.
    fn is_unseen(&self) -> bool {
        self.covered.get() || self.minimised.get()
    }

    /// Asks now and then whether the window is minimised: not every system tells it.
    fn look_at_window(&self, now: Duration) {
        if now < self.looked.get() + LOOKS {
            return;
        }
        self.looked.set(now);
        let ui = self.ui.upgrade();
        let own = ui.and_then(|ui| ui.window().with_winit_window(|own| own.is_minimized()));
        self.minimised.set(own.flatten() == Some(true));
        self.look_at_filling(now);
        self.look_at_keys();
        self.come_over_other();
    }

    /// So many seconds are over since the last picture. After a sleep of the computer the ride does not catch up.
    fn late(&self, now: Duration) -> f64 {
        (now - self.gone.get()).as_secs_f64().min(1.)
    }

    /// The next picture, and the time of the one after it. While the card is still at the last one, or nobody can see the
    /// window, everything goes on and nothing is drawn.
    fn frame(self: &Rc<Self>) {
        let now = self.begins.elapsed();
        self.look_at_window(now);
        let card = self.card.borrow();
        let under_way = |own: &Card| self.pictures.under_way(own);
        let is_drawing = card.as_ref().is_some_and(under_way);
        let shows = !is_drawing && !self.is_unseen();
        let mut stage = self.stage.borrow_mut();
        self.hand_files(&mut stage);
        stage.know_behind(self.behind.get());
        // nothing of the title is lost
        if shows || !stage.opens() {
            // the title waits for a window that can show it
            let waits = stage.opens() && !self.birth.can_be_seen.get();
            let seconds = if waits { 0. } else { self.late(now) };
            self.gone.set(now);
            match shows {
                true => stage.go_on(seconds),
                false => stage.go_on_unseen(seconds),
            }
        }
        let (rests, frame) = (stage.rests(), stage.frame());
        self.look_at_pointer(stage.is_hands_free(), now);
        for own in stage.outside() {
            match own {
                Outside::Form(address) => stage.wait_for_form(outside::open(address)),
                own => outside::show(&own),
            }
        }
        let wanted = Wants::of(&mut stage);
        let drawn = match card.as_ref().filter(|_| shows) {
            Some(card) => stage.draw_rider(card).inspect(|is_new| {
                if *is_new {
                    self.pictures.draw_rider(card);
                }
            }),
            None => Ok(false),
        };
        drop((stage, card));
        // what has changed beside the rider Slint sees itself
        match drawn {
            Ok(true) => self
                .ui
                .upgrade()
                .iter()
                .for_each(|ui| ui.window().request_redraw()),
            Ok(false) => {}
            Err(error) => text::note(format!("The rider cannot be drawn: {error:#}")),
        }
        for own in wanted {
            let app = Rc::downgrade(self);
            Timer::single_shot(Duration::ZERO, move || {
                app.upgrade().iter().for_each(|app| app.does(&own));
            });
        }
        let next = if self.is_unseen() {
            LOOKS
        } else if is_drawing {
            NEAR
        } else if rests {
            LOOKS
        } else {
            // the pictures keep to their time although a timer knows only whole milliseconds and may be late
            let frame = Duration::from_secs_f64(frame);
            let due = self.due.get() + frame;
            let in_time = (now..now + 2 * frame).contains(&due);
            self.due.set(if in_time { due } else { now + frame });
            self.due.get().saturating_sub(self.begins.elapsed())
        };
        let app = Rc::downgrade(self);
        self.timer.start(TimerMode::SingleShot, next, move || {
            if let Some(app) = app.upgrade() {
                app.frame();
            }
        });
    }
}

/// Does what the command line asks for, each thing at its second after the `first` picture.
fn play(app: &Rc<App>, mut inputs: Inputs, first: Instant) {
    let Some(next) = inputs.next() else {
        return;
    };
    let wait = Duration::from_secs_f64(next).saturating_sub(first.elapsed());
    let app = Rc::downgrade(app);
    Timer::single_shot(wait, move || {
        let app = app.upgrade();
        if let Some((app, ui)) = app.and_then(|app| Some((app.clone(), app.ui.upgrade()?))) {
            let files = inputs.play(ui.window(), first.elapsed().as_secs_f64());
            files.into_iter().for_each(|own| app.make_up_files(own));
            play(&app, inputs, first);
        }
    });
}
