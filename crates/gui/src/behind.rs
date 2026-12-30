//! What is behind the screens: a script, the simulator, or the rider's own trainer and strap.
use crate::{
    args::Args,
    feed::{
        Feed,
        devices::{
            Devices,
            given::{Case, Given},
            scripted::Scripted,
        },
        event::Sensor,
        live::{Live, OPENS, Simulator},
        script::{Measured, Script},
    },
    own::Own,
    window::Open,
};
use anyhow::Result;
use takeapull_core::workout::Workout;
use takeapull_ride::{Known, TraceFile};

/// The seconds after which the trainer of a script wakes up on the first launch.
const WAKES: f64 = 9.;

pub type Behind = (Feed, Devices);

/// What the command line makes of the ride.
pub struct Ride {
    pub workout: Workout,
    pub measured: Measured,
    pub trace: Option<TraceFile>,
}

/// What there is of the sensors in a script. The first time none is known, and the trainer sleeps until somebody turns the
/// pedals.
fn given(args: &Args, own: &Own) -> Vec<Given> {
    if !own.is_new() || !args.sensor.is_empty() {
        return args.sensor.clone();
    }
    vec![
        Given::new(Sensor::Power, Case::New).after(WAKES),
        Given::new(Sensor::Heart, Case::Alone),
    ]
}

/// The script, for the pictures of a screen.
pub fn script(args: &Args, own: &Own, ride: Ride) -> Behind {
    let events = args.event.clone();
    let script = Script::new(ride.workout, ride.measured, args.pose, events);
    let devices = Scripted::new(args.bluetooth(), &given(args, own));
    let devices = Devices::Script(Box::new(devices));
    (Feed::Script(Box::new(script)), devices)
}

/// What is behind a window. On the simulator nobody comes near Bluetooth, and nobody asks for a newer version.
pub fn window(args: &Args, own: &mut Own, ride: Ride, window: &Open) -> Result<Behind> {
    if args.simulator {
        return simulator(args, own, ride, true);
    }
    own.news.ask_by(window);
    real(own, ride, window)
}

/// The engine with a rider who is not there. `paced`: by the clock of the computer, and not only as far as somebody asks for.
pub fn simulator(args: &Args, own: &Own, ride: Ride, paced: bool) -> Result<Behind> {
    let simulator = Simulator::new(own.ftp(), &args.event)?.keeping(own.doubts(true));
    let (known, his) = (own.known(), simulator.known());
    // one that is remembered here may be a real one: it stays, and is not looked for
    let kept = Simulator::owns(&known);
    let known = match kept && !own.is_paper() {
        // nobody has to find what is made up, and "Start" is ready at once
        true => Known {
            trainer: known.trainer.or(his.trainer),
            heart_rate: known.heart_rate.or(his.heart_rate),
        },
        false => his,
    };
    let early = if paced { 0. } else { OPENS };
    let (simulator, known) = simulator.surround(&args.sensor, known, args.bluetooth(), early);
    let mut live = Live::simulated(ride.workout, own.ftp(), simulator, known, paced, ride.trace)?;
    live.like(args.like);
    let devices = Devices::Live(Box::new(live.sensors(kept)));
    Ok((Feed::Live(Box::new(live)), devices))
}

/// The engine with the trainer and the strap of the rider. Only for somebody who has an open window.
fn real(own: &Own, ride: Ride, window: &Open) -> Result<Behind> {
    // whoever has tried the simulator in this folder before does not wait for it
    let known = Simulator::none_of(own.known());
    let open = |trace| window.connect(known, own.doubts(false), trace);
    let live = Live::real(ride.workout, own.ftp(), open, ride.trace)?;
    let devices = Devices::Live(Box::new(live.sensors(true)));
    Ok((Feed::Live(Box::new(live)), devices))
}
