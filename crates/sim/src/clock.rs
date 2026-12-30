//! One scaled clock for a ride on the simulator.
//!
//! The engine and the simulator both keep time with tokio's clock. On the
//! wall clock, a process held up on a busy machine sees time jump: at 120
//! times real time, 100 ms lost is 12 s of the ride, in which the engine
//! hears nothing from the simulator and pauses the ride for want of
//! pedalling.
//!
//! [`run_scaled`] runs them instead on a tokio clock of their own that
//! stands still while any task has work to do, and that a pacer moves
//! forward no faster than `speed` times the wall clock. On a busy machine
//! the ride falls behind the wall clock and skips nothing: every reading
//! and every second happen at their own time on the shared clock. The same
//! seed and the same commands, at the same times on that clock, give the
//! same session at any speed and on any load.

use std::future::Future;
use std::io;
use std::time::Duration;

use tokio::time::{Instant, sleep_until};

/// How far the shared clock moves at a time, at least. Input from
/// outside, such as a rider's command, takes effect within one step.
pub const PACE_STEP: Duration = Duration::from_millis(20);
/// At high speed a step is this much wall time instead, so that pacing
/// costs little.
const WALL_STEP: Duration = Duration::from_millis(1);

/// Runs `future` to its end on a single-threaded runtime whose clock is
/// shared by every task it spawns and runs `speed` times faster than the
/// wall clock at most. Time 0 is now. A `speed` that is not above 0 is
/// taken as 1.
pub fn run_scaled<F: Future>(speed: f64, future: F) -> io::Result<F::Output> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .start_paused(true)
        .build()?;
    Ok(runtime.block_on(async move {
        let pacer = tokio::spawn(pace(speed));
        let output = future.await;
        pacer.abort();
        output
    }))
}

/// Keeps the paused clock from running ahead of `speed` times the wall
/// clock. The paused clock jumps to the next timer whenever every task is
/// idle; the pacer's own timer is never more than one step away, and
/// before it sets the next one it blocks the thread, and with it every
/// task, until the wall clock has caught up.
async fn pace(speed: f64) {
    let speed = if speed.is_finite() && speed > 0.0 {
        speed
    } else {
        1.0
    };
    let step = PACE_STEP.max(WALL_STEP.mul_f64(speed));
    let wall_origin = std::time::Instant::now();
    let origin = Instant::now();
    let mut next = Duration::ZERO;
    loop {
        next += step;
        let due = wall_origin + next.div_f64(speed);
        let wait = due.saturating_duration_since(std::time::Instant::now());
        if !wait.is_zero() {
            std::thread::sleep(wait);
        }
        sleep_until(origin + next).await;
    }
}

#[cfg(test)]
mod tests {
    use tokio::time::sleep;

    use super::*;

    #[test]
    fn a_model_minute_at_sixty_times_takes_a_second() {
        let wall = std::time::Instant::now();
        let model = run_scaled(60.0, async {
            let start = Instant::now();
            sleep(Duration::from_secs(60)).await;
            start.elapsed()
        })
        .unwrap();
        let wall = wall.elapsed();
        assert_eq!(model, Duration::from_secs(60));
        assert!(wall >= Duration::from_secs(1), "{wall:?}");
        assert!(wall < Duration::from_secs(5), "{wall:?}");
    }

    #[test]
    fn time_stands_still_while_a_task_works() {
        let model = run_scaled(1000.0, async {
            let start = Instant::now();
            // Busy for 50 ms of wall time, 50 s at this speed.
            std::thread::sleep(Duration::from_millis(50));
            tokio::task::yield_now().await;
            start.elapsed()
        })
        .unwrap();
        assert_eq!(model, Duration::ZERO);
    }
}
