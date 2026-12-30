//! A graphics card that takes a second for a picture. The ride must not feel it, least of all its end.
use super::*;
use crate::{
    diary::Diary,
    feed::{
        Feed,
        devices::Devices,
        live::{Live, Simulator},
        script,
    },
    headless::Paper,
    own::Own,
    scratch,
};
use objc2::{Message, rc::Retained, runtime::ProtocolObject};
use objc2_metal::{MTLCommandBuffer, MTLCommandQueue, MTLDevice, MTLSharedEvent};
use slint::platform;
use std::sync::mpsc::{Sender, channel};
use takeapull_ride::TraceFile;

const FTP: u32 = 250;
const PICTURE: Duration = Duration::from_secs(1);

/// The queue of a real card on which every picture waits for its turn and then takes its time. The card itself does nothing
/// meanwhile, so nobody else on this computer feels it.
struct Slow {
    queue: Retained<ProtocolObject<dyn MTLCommandQueue>>,
    event: Retained<ProtocolObject<dyn MTLSharedEvent>>,
    turns: Sender<u64>,
    /// Pictures so far.
    begun: Cell<u64>,
}

/// It may be told from another thread that a picture is over.
struct Bell(Retained<ProtocolObject<dyn MTLSharedEvent>>);

// SAFETY: Metal lets every thread set the value of a shared event.
#[allow(unsafe_code)]
unsafe impl Send for Bell {}

impl Slow {
    fn new(card: &Card) -> Self {
        // SAFETY: nothing of the queue is taken away or changed, there only comes something before the work of wgpu.
        #[allow(unsafe_code)]
        let queue = unsafe { card.queue.as_hal::<wgpu::hal::api::Metal>() };
        let queue = queue.unwrap().as_raw().retain();
        let event = queue.device().newSharedEvent().unwrap();
        let (turns, begun) = channel::<u64>();
        let bell = Bell(event.clone());
        std::thread::spawn(move || {
            let bell = bell;
            for picture in begun {
                std::thread::sleep(PICTURE);
                bell.0.setSignaledValue(picture);
            }
        });
        Self {
            queue,
            event,
            turns,
            begun: Cell::default(),
        }
    }

    /// Whatever is drawn after this is over a picture later.
    fn hold_up(&self) {
        let picture = self.begun.get() + 1;
        self.begun.set(picture);
        let waits = self.queue.commandBuffer().unwrap();
        waits.encodeWaitForEvent_value(ProtocolObject::from_ref(&*self.event), picture);
        waits.commit();
        self.turns.send(picture).unwrap();
    }

    /// Pictures that are not over yet.
    fn under_way(&self) -> u64 {
        self.begun.get() - self.event.signaledValue()
    }
}

/// What the program holds, in megabytes.
fn holds() -> f64 {
    let own = std::process::id().to_string();
    let told = std::process::Command::new("ps")
        .args(["-o", "rss=", "-p", &own])
        .output();
    let told = String::from_utf8(told.unwrap().stdout).unwrap();
    told.trim().parse::<f64>().unwrap() / 1024.
}

/// It opens no window.
#[test]
#[ignore = "needs a graphics card, and takes half a minute"]
fn a_slow_card_has_one_picture_at_a_time_and_the_trainer_lets_go_before_it() {
    let store = scratch::store("slow");
    let known = |file: &mut takeapull_store::Settings| {
        (file.ftp_w, file.title_seen) = (Some(FTP), true);
    };
    store.update_settings(known).unwrap();
    let simulator = Simulator::new(FTP, &[]).unwrap();
    let known = simulator.known();
    let workout = script::workout("th-delta-60-3x9").unwrap();
    let (trace, traced) = (store.root().join("trace.txt"), Instant::now());
    let file = TraceFile::create(&trace).unwrap();
    let live = Live::simulated(workout, FTP, simulator, known, true, Some(file)).unwrap();
    let world = World {
        devices: Devices::Live(Box::new(live.sensors(true))),
        feed: Feed::Live(Box::new(live)),
        own: Own::new(Ok(store.clone())),
        diary: Diary::new(Some(store.clone()), None),
        asked: true,
        last_on: None,
        beside: Beside::default(),
    };
    let (paper, ui) = Paper::new([1600, 1000], 2.).unwrap();
    let app = App::new(&ui, world, None, None);
    app.draw_with(&ui, Inputs::new(&[])).unwrap();
    paper.draw().unwrap();
    app.stage.borrow_mut().await_rider().unwrap();
    let card = Slow::new(paper.card());
    // the window as Slint runs it
    let run = |slow: bool, seconds: f64, until: &dyn Fn() -> bool| {
        let begins = Instant::now();
        let mut most = 0;
        while begins.elapsed().as_secs_f64() < seconds && !until() {
            platform::update_timers_and_animations();
            if paper.wishes() > 0 {
                if slow {
                    card.hold_up();
                }
                paper.draw().unwrap();
            }
            most = most.max(card.under_way());
            let next = platform::duration_until_next_timer_update();
            std::thread::sleep(next.unwrap_or_default().min(Duration::from_millis(20)));
        }
        most
    };
    let first = ui.global::<ui::First>();
    run(false, 5., &|| ui.global::<ui::Sensors>().get_trainer());
    first.invoke_start();
    run(false, 6., &|| false);
    assert!(ui.get_scene() == ui::Scene::Ride);

    let before = holds();
    let most = run(true, 10., &|| false);
    let (count, more) = (card.begun.get(), holds() - before);
    println!("10 s of pictures that take 1 s: {count}, {most} at once, {more:.0} MB more");
    // the worst moment for the end is that at which the next one has just begun
    run(true, 2., &|| card.begun.get() > count);

    // the way of a window that somebody closes: it hears of it, gives its surface back, which waits for the card, and goes
    let begins = Instant::now();
    app.notice(&WindowEvent::CloseRequested);
    paper.finish().unwrap();
    let drawn = begins.elapsed();
    app.leave();
    let left = begins.elapsed();
    let trace = std::fs::read_to_string(&trace).unwrap();
    let let_go = trace.lines().find(|own| own.ends_with("let go")).unwrap();
    let let_go: f64 = let_go.split_whitespace().next().unwrap().parse().unwrap();
    let let_go = let_go - (begins - traced).as_secs_f64();
    println!(
        "the trainer let go after {let_go:.3} s, the card was done after {drawn:.3?}, the app after {left:.3?}"
    );
    assert!(most == 1 && more < 50. && let_go < 0.5 && drawn > PICTURE / 2);
}
