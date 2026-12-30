//! A link in memory instead of over the air: for a simulated trainer that
//! speaks FTMS byte by byte, or a heart-rate sensor. The device task, the
//! control point and the decoders behind it are those of a real ride.
//!
//! The simulated device is whoever holds the other end: it hears what the
//! app does as [`Said`] and sends notifications on the channel it is given
//! with [`Said::Linked`]. Dropping that channel drops the link.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures::StreamExt;
use takeapull_core::device::{AdapterState, Identity};
use tokio::sync::{mpsc, watch};
use tokio::time::Instant;
use uuid::Uuid;

use crate::aside::Aside;
use crate::device::{self, CharInfo, DeviceTask, Link, LinkError, NotificationStream, Taps};
use crate::gatt::{self, characteristic as ch};
use crate::role::{End, REST};
use crate::search::{Candidate, Sightings};

/// A characteristic of the simulated trainer.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Offered {
    pub short: u16,
    /// Its value, if it can be read.
    pub value: Option<Vec<u8>>,
    /// It notifies or indicates.
    pub notify: bool,
    pub write: bool,
}

/// What the app does on the link.
#[derive(Debug)]
pub enum Said {
    /// The link is up. Send notifications here: characteristic and value.
    Linked(Notify),
    /// The app has closed the link.
    Unlinked,
    /// It has read a characteristic.
    Read(u16),
    Subscribed(u16),
    /// It has written to the Fitness Machine Control Point.
    Wrote(Vec<u8>),
}

/// Where a simulated trainer sends its notifications.
pub type Notify = mpsc::UnboundedSender<(u16, Vec<u8>)>;
/// The other end of [`Notify`].
type Notified = mpsc::UnboundedReceiver<(u16, Vec<u8>)>;

/// The app's end of the links to one simulated trainer. Clones lead to the
/// same one.
#[derive(Debug, Clone)]
pub struct Memory {
    pub identity: Identity,
    pub services: Vec<Uuid>,
    pub characteristics: Vec<Offered>,
    /// Whether the trainer lets itself be linked now.
    pub on_air: watch::Receiver<bool>,
    pub said: mpsc::UnboundedSender<Said>,
    /// The end of a link blocks its thread for this long, as on Windows with an
    /// answer owed, and so it is not ended for one. Such a link is one of the
    /// real clock. With zero nothing blocks, and still it is not ended for an
    /// answer owed: that link stands still on a paused clock too.
    pub blocks: Option<Duration>,
    /// Whether the device leaves without an answer what it is asked now. It
    /// hears and does it all the same. What waits for an answer when that is
    /// over gets one.
    pub silent: watch::Sender<bool>,
    /// It falls silent for good over the question for this value.
    pub mute_over: Option<u16>,
    /// Until when nobody links to it: see [`Memory::rest`].
    pub rests_until: watch::Sender<Option<Instant>>,
}

impl Memory {
    /// Starts a trainer task on this link.
    pub fn trainer(&self, taps: Taps) -> DeviceTask {
        match self.blocks {
            Some(blocks) if !blocks.is_zero() => {
                device::spawn_trainer_on(Aside::new(self.link()), taps)
            }
            _ => device::spawn_trainer_on(self.link(), taps),
        }
    }

    /// Starts the task of a heart-rate sensor on this link.
    pub fn heart_rate(&self, taps: Taps) -> DeviceTask {
        match self.blocks {
            Some(blocks) if !blocks.is_zero() => {
                device::spawn_heart_rate_on(Aside::new(self.link()), taps)
            }
            _ => device::spawn_heart_rate_on(self.link(), taps),
        }
    }

    /// The same as [`crate::probe::Bluetooth::rest`].
    pub fn rest(&self) {
        self.rest_for(REST);
    }

    fn rest_for(&self, so_long: Duration) {
        self.rests_until
            .send_replace(Some(Instant::now() + so_long));
    }

    fn link(&self) -> MemoryLink {
        MemoryLink {
            memory: self.clone(),
            up: Arc::default(),
            notify: Arc::default(),
        }
    }
}

#[derive(Clone)]
struct MemoryLink {
    memory: Memory,
    up: Arc<AtomicBool>,
    /// The notifications of the link that is up, until somebody takes them.
    notify: Arc<Mutex<Option<Notified>>>,
}

impl MemoryLink {
    fn say(&self, said: Said) {
        // One that is gone answers nothing, like a real one.
        let _ = self.memory.said.send(said);
    }

    fn offered(&self, short: u16) -> Result<&Offered, LinkError> {
        let mut offered = self.memory.characteristics.iter();
        offered
            .find(|own| own.short == short)
            .ok_or_else(|| LinkError::new("not there"))
    }
}

impl MemoryLink {
    /// Waits for the answer to a request. A silent device gives none, and the
    /// request ends with the link, unless the device has found its words
    /// before.
    async fn answered(&self) -> Result<(), LinkError> {
        let mut silent = self.memory.silent.subscribe();
        let mut on_air = self.memory.on_air.clone();
        tokio::select! {
            biased;
            _ = silent.wait_for(|own| !own) => Ok(()),
            _ = on_air.wait_for(|own| !own) => Err(LinkError::new("the link is gone")),
        }
    }
}

impl Link for MemoryLink {
    type Handle = ();

    fn has_handle(&self) -> bool {
        true
    }

    async fn connect(&self) -> Result<(), LinkError> {
        if let Some(until) = self.rests_until() {
            tokio::time::sleep_until(until).await;
        }
        let mut on_air = self.memory.on_air.clone();
        if on_air.wait_for(|own| *own).await.is_err() {
            // Nobody will ever put it on the air again.
            std::future::pending::<()>().await;
        }
        let (notify, notified) = mpsc::unbounded_channel();
        *self.notify.lock().unwrap_or_else(|e| e.into_inner()) = Some(notified);
        self.up.store(true, Ordering::Release);
        self.say(Said::Linked(notify));
        Ok(())
    }

    async fn discover(&self) -> Result<(), LinkError> {
        Ok(())
    }

    async fn disconnect(&self, end: End) {
        if self.up.swap(false, Ordering::AcqRel) {
            self.say(Said::Unlinked);
            if let End::Cut(rest) = end {
                self.memory.rest_for(rest);
            }
            if let Some(blocks) = self.memory.blocks {
                std::thread::sleep(blocks);
            }
        }
    }

    /// Its own links are gone as soon as they are closed, but for one that is cut.
    fn rests_until(&self) -> Option<Instant> {
        let until = *self.memory.rests_until.borrow();
        until.filter(|at| *at > Instant::now())
    }

    fn ends_at_once(&self) -> bool {
        self.memory.blocks.is_none()
    }

    async fn is_connected(&self) -> bool {
        self.up.load(Ordering::Acquire) && *self.memory.on_air.borrow()
    }

    fn characteristics(&self) -> Vec<CharInfo> {
        let offered = self.memory.characteristics.iter();
        offered
            .map(|own| CharInfo {
                short: own.short,
                read: own.value.is_some(),
                notify: own.notify,
                write: own.write,
            })
            .collect()
    }

    fn services(&self) -> Vec<Uuid> {
        self.memory.services.clone()
    }

    async fn read(&self, short: u16) -> Result<Vec<u8>, LinkError> {
        if self.memory.mute_over == Some(short) {
            self.memory.silent.send_replace(true);
        }
        self.answered().await?;
        self.say(Said::Read(short));
        let value = self.offered(short)?.value.clone();
        value.ok_or_else(|| LinkError::new("not readable"))
    }

    async fn subscribe(&self, short: u16) -> Result<(), LinkError> {
        self.offered(short)?;
        self.say(Said::Subscribed(short));
        Ok(())
    }

    async fn notifications(&self) -> Result<NotificationStream, LinkError> {
        let notified = self.notify.lock().unwrap_or_else(|e| e.into_inner()).take();
        let notified = notified.ok_or_else(|| LinkError::new("no link"))?;
        let stream = futures::stream::unfold(notified, |mut own| async move {
            own.recv().await.map(|item| (item, own))
        });
        // The result of a request is an answer too.
        let silent = self.memory.silent.clone();
        let stream = stream.filter(move |(short, _)| {
            let is_answer = *short == ch::FITNESS_MACHINE_CONTROL_POINT;
            std::future::ready(!(is_answer && *silent.borrow()))
        });
        Ok(Box::pin(
            stream.map(|(short, value)| (gatt::uuid16(short), value)),
        ))
    }

    async fn write_control_point(&self, value: &[u8]) -> Result<(), LinkError> {
        if !self.is_connected().await || !self.offered(ch::FITNESS_MACHINE_CONTROL_POINT)?.write {
            return Err(LinkError::new("not connected"));
        }
        self.say(Said::Wrote(value.to_vec()));
        self.answered().await
    }

    async fn retrieve(&mut self) -> Result<(), LinkError> {
        Ok(())
    }

    /// It is found by its id alone.
    async fn scan(&self, limit: Duration, _: &Mutex<Sightings<()>>) -> Result<(), LinkError> {
        tokio::time::sleep(limit).await;
        Ok(())
    }

    fn adopt(&mut self, _: Candidate<()>) {}

    async fn identity(&mut self) -> Option<Identity> {
        Some(self.memory.identity.clone())
    }

    fn power(&self) -> watch::Receiver<AdapterState> {
        watch::channel(AdapterState::On).1
    }
}

#[cfg(test)]
mod tests {
    use takeapull_core::device::{Command, DeviceEvent, Status};
    use tokio::time::timeout;

    use super::*;
    use crate::gatt::service;

    #[tokio::test(start_paused = true)]
    async fn a_link_in_memory_carries_a_ride() {
        let (said, mut heard) = mpsc::unbounded_channel();
        let (on_air, is_on_air) = watch::channel(true);
        let readable = |short, value: &[u8]| Offered {
            short,
            value: Some(value.to_vec()),
            ..Offered::default()
        };
        let memory = Memory {
            identity: Identity {
                id: "in-memory".into(),
                name: None,
            },
            services: vec![gatt::uuid16(service::FITNESS_MACHINE)],
            characteristics: vec![
                readable(ch::SUPPORTED_POWER_RANGE, &[0, 0, 0xD0, 0x07, 1, 0]),
                Offered {
                    short: ch::INDOOR_BIKE_DATA,
                    notify: true,
                    ..Offered::default()
                },
                Offered {
                    short: ch::FITNESS_MACHINE_CONTROL_POINT,
                    notify: true,
                    write: true,
                    ..Offered::default()
                },
            ],
            on_air: is_on_air,
            said,
            blocks: None,
            silent: watch::Sender::new(false),
            mute_over: None,
            rests_until: watch::Sender::default(),
        };
        let mut task = memory.trainer(Taps::default());
        let command = Command::SetTargetPower { watts: 150 };
        task.commands.send(command).unwrap();
        let mut written = Vec::new();
        let mut links = Vec::new();
        let trainer = async {
            while written.len() < 6 {
                match heard.recv().await.unwrap() {
                    Said::Linked(notify) => links.push(notify),
                    Said::Wrote(value) => {
                        let answer = vec![0x80, value[0], 0x01];
                        let link = links.last().unwrap();
                        let point = ch::FITNESS_MACHINE_CONTROL_POINT;
                        link.send((point, answer)).unwrap();
                        written.push(value);
                        if written.len() == 3 {
                            // It drops the link, and is there again.
                            on_air.send_replace(false);
                            links.clear();
                            on_air.send_replace(true);
                        }
                    }
                    _ => {}
                }
            }
        };
        timeout(Duration::from_secs(60), trainer).await.unwrap();
        let ride = [vec![0x00], vec![0x07], vec![0x05, 150, 0]];
        assert_eq!(written, [ride.clone(), ride].concat());
        let mut statuses = Vec::new();
        while let Ok(event) = task.events.try_recv() {
            if let DeviceEvent::Status(status) = event {
                statuses.push(status);
            }
        }
        let once = [Status::Connected, Status::InControl];
        let mut expected = vec![Status::Connecting];
        expected.extend(once);
        expected.extend([Status::Lost, Status::Reconnecting]);
        expected.extend(once);
        assert_eq!(statuses, expected);
    }
}
