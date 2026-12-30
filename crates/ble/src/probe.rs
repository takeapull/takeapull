//! Read-only inspection of nearby devices: scan, GATT table, allow-listed
//! reads and notifications. Also what the device tasks need from the
//! adapter: its power state, and finding a device again after its link
//! dropped.
//!
//! Nothing in this module writes to a characteristic. It reads only the
//! characteristics in [`READ_ALLOWLIST`] and subscribes only to those in
//! [`LISTEN_ALLOWLIST`]. Subscribing sets the Client Characteristic
//! Configuration descriptor, which is how notifications are switched on and
//! does not change the trainer's behaviour. The resistance of a trainer is
//! never touched: the Fitness Machine Control Point is not used at all.
//!
//! ## Finding a device on macOS
//!
//! What btleplug's CoreBluetooth backend offers, and what follows from it:
//!
//! - A scan reports every advertisement, duplicates included. Each one
//!   comes as an adapter event naming the device's id, which is how a scan
//!   here tells the devices advertising now from those it saw earlier.
//! - Retrieving a device by its id asks the system, without scanning. The
//!   system hands out a handle for any id it has ever known, whether the
//!   device is around or not, and whether the id still stands for it or
//!   not: a handle retrieved by id is a guess.
//! - Connecting to a handle has no time limit: the system waits until the
//!   device advertises under that id, and for a device that came back with
//!   a new random address that is never.
//! - A connect can be pending while a scan runs. Dropping its future cancels
//!   it, but not if the link came up in that very moment: disconnecting is
//!   what makes sure.
//! - A handle is dead once its link dropped or Bluetooth went off, until the
//!   system has handed the device out again, by its id or in a scan. Its
//!   services have to be discovered again after every connect, and its
//!   notification stream does not end with the link.
//! - A device connected to this computer already, by this app or another,
//!   does not advertise; the system lists it by service.

use std::collections::{HashMap, HashSet};
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use btleplug::api::{
    Central, CentralEvent, CharPropFlags, Characteristic, Peripheral as _, PeripheralProperties,
    RetrievePeripheralsOptions, ScanFilter, ValueNotification,
};
use btleplug::platform::{Adapter, Peripheral, PeripheralId};
use futures::{FutureExt, Stream, StreamExt};
use takeapull_core::device::{AdapterState, Heard, Identity};
use takeapull_core::text;
use tokio::sync::{Mutex, watch};
use tokio::time::{Instant, sleep, sleep_until, timeout, timeout_at};
use uuid::Uuid;

use crate::adapter::{self, Host, Kept, System};
use crate::aside::{ENDS_AT_ONCE, Thread};
use crate::device::DeviceKind;
use crate::gatt::{self, characteristic as ch};
use crate::role::{Connection, Connections};
use crate::search::{Air, Rule, ScanReport, Sightings, Target, Verdict};

/// The only characteristics the probe reads. Serial Number (0x2A25) and
/// System ID (0x2A23) identify a single unit and are never read; neither is
/// Device Name (0x2A00).
pub const READ_ALLOWLIST: [u16; 9] = [
    ch::FITNESS_MACHINE_FEATURE,
    ch::SUPPORTED_POWER_RANGE,
    ch::SUPPORTED_RESISTANCE_LEVEL_RANGE,
    ch::SUPPORTED_INCLINATION_RANGE,
    ch::MANUFACTURER_NAME,
    ch::MODEL_NUMBER,
    ch::HARDWARE_REVISION,
    ch::FIRMWARE_REVISION,
    ch::SOFTWARE_REVISION,
];

/// The only characteristics the probe subscribes to.
pub const LISTEN_ALLOWLIST: [u16; 6] = [
    ch::INDOOR_BIKE_DATA,
    ch::FITNESS_MACHINE_STATUS,
    ch::TRAINING_STATUS,
    ch::CYCLING_POWER_MEASUREMENT,
    ch::CSC_MEASUREMENT,
    ch::HEART_RATE_MEASUREMENT,
];

const CONNECT_TIMEOUT: Duration = Duration::from_secs(20);
const DISCOVER_TIMEOUT: Duration = Duration::from_secs(20);
const OPERATION_TIMEOUT: Duration = Duration::from_secs(5);
const POLL_INTERVAL: Duration = Duration::from_millis(250);
/// How long after its rest a device with an old link is looked for. Windows 11
/// with an emulated radio kept the link of a program that was killed for about
/// 20 s, and until then the device is not on the air. It lists the device, but
/// without a name, so one that the rider has named is found only after that.
const LINGERS: Duration = Duration::from_secs(20);
/// How long to wait before the next scan when one failed.
const SCAN_AGAIN: Duration = Duration::from_secs(3);
#[derive(Debug, thiserror::Error)]
pub enum ProbeError {
    #[error("Bluetooth permission denied for this process")]
    PermissionDenied,
    #[error("no Bluetooth adapter found")]
    NoAdapter,
    #[error("Bluetooth is off")]
    PoweredOff,
    #[error("Bluetooth did not become ready within {} s", .0.as_secs())]
    NotReady(Duration),
    #[error("no device with id \"{0}\", and no fitness device with a name containing it")]
    NotFound(String),
    #[error("\"{query}\" matches more than one device: {}", .candidates.join(", "))]
    Ambiguous {
        query: String,
        candidates: Vec<String>,
    },
    #[error("{0} timed out")]
    Timeout(&'static str),
    #[error("Bluetooth error: {0}")]
    Bluetooth(btleplug::Error),
}

impl From<btleplug::Error> for ProbeError {
    fn from(err: btleplug::Error) -> Self {
        match err {
            btleplug::Error::PermissionDenied => Self::PermissionDenied,
            other => Self::Bluetooth(other),
        }
    }
}

/// A device seen while scanning.
#[derive(Debug, Clone, PartialEq)]
pub struct ScannedDevice {
    /// The platform's local identifier: a per-host UUID on macOS, the
    /// address on Linux.
    pub id: String,
    pub name: Option<String>,
    pub rssi: Option<i16>,
    /// Advertised service UUIDs, sorted.
    pub services: Vec<Uuid>,
}

impl ScannedDevice {
    /// The device advertises at least one of [`gatt::FITNESS_SERVICES`].
    pub fn is_fitness(&self) -> bool {
        self.services
            .iter()
            .filter_map(gatt::short)
            .any(|s| gatt::FITNESS_SERVICES.contains(&s))
    }
}

/// What [`Bluetooth::search`] found.
pub struct Searched {
    /// The device, when exactly one fits the rule.
    pub device: Option<Device>,
    /// What the scan saw. Names no device.
    pub report: ScanReport,
    /// `name (id)` of each device that matched by name, when more than one
    /// did and none was taken. Local only: for the rider to choose from.
    pub ambiguous: Vec<String>,
}

/// The computer's Bluetooth. Clones share it.
#[derive(Clone)]
pub struct Bluetooth {
    adapter: watch::Receiver<Option<Adapter>>,
    power: watch::Receiver<AdapterState>,
    scan: Arc<Scan>,
    connections: Arc<std::sync::Mutex<Connections<PeripheralId>>>,
}

/// Who wants the adapter to scan. Scanning is one switch for the whole
/// adapter, and two devices may look for themselves at once.
struct Scan {
    users: Mutex<usize>,
    running: Arc<AtomicBool>,
}

/// A scan in progress, kept running for as long as one of these is held.
struct Scanning {
    adapter: Adapter,
    scan: Arc<Scan>,
}

impl Drop for Scanning {
    fn drop(&mut self) {
        // Stopping is async, and a scan dropped half-way, by a timeout or a
        // shutdown, has to stop all the same. The count is taken under the
        // lock in the task, so a scan started meanwhile keeps running.
        let adapter = self.adapter.clone();
        let scan = self.scan.clone();
        if let Ok(runtime) = tokio::runtime::Handle::try_current() {
            runtime.spawn(async move {
                let mut users = scan.users.lock().await;
                *users = users.saturating_sub(1);
                if *users == 0 && scan.running.swap(false, Ordering::AcqRel) {
                    let _ = adapter.stop_scan().await;
                }
            });
        }
    }
}

/// A scan and what it hears.
struct Listening {
    adapter: Adapter,
    events: Pin<Box<dyn Stream<Item = CentralEvent> + Send>>,
    /// Devices heard since the last look at them.
    heard: HashSet<PeripheralId>,
    _scanning: Scanning,
}

impl Listening {
    /// Every device heard within the next [`POLL_INTERVAL`].
    async fn next(&mut self) -> Vec<(ScannedDevice, Peripheral)> {
        let until = Instant::now() + POLL_INTERVAL;
        loop {
            match timeout_at(until, self.events.next()).await {
                Ok(Some(event)) => {
                    let sign = sign(event).filter(|(_, sign)| is_heard(*sign, REMEMBERS));
                    self.heard.extend(sign.map(|(id, _)| id));
                }
                Ok(None) => sleep_until(until).await,
                Err(_) => break,
            }
        }
        let mut devices = Vec::new();
        for id in self.heard.drain() {
            // The system can have forgotten it since.
            if let Ok(peripheral) = self.adapter.peripheral(&id).await
                && let Ok(device) = scanned(&peripheral).await
            {
                devices.push((device, peripheral));
            }
        }
        devices
    }
}

/// What a search learns of the devices around.
trait Around: Send {
    type Handle: Send;

    /// Whether the link to a device is to end.
    fn rests(&self) -> bool;
    /// The devices connected to this computer already.
    fn linked(
        &mut self,
    ) -> impl Future<Output = Result<Vec<(ScannedDevice, Self::Handle)>, ProbeError>> + Send;
    /// Those heard within a moment.
    fn heard(&mut self) -> impl Future<Output = Vec<(ScannedDevice, Self::Handle)>> + Send;
}

/// See [`Bluetooth::look`].
struct Here<'a> {
    bluetooth: &'a Bluetooth,
    services: &'a [u16],
    listening: Listening,
}

impl Around for Here<'_> {
    type Handle = Peripheral;

    fn rests(&self) -> bool {
        self.bluetooth.rest_until().is_some()
    }

    async fn linked(&mut self) -> Result<Vec<(ScannedDevice, Peripheral)>, ProbeError> {
        self.bluetooth.connected_with(self.services).await
    }

    async fn heard(&mut self) -> Vec<(ScannedDevice, Peripheral)> {
        self.listening.next().await
    }
}

/// Those of `devices` that have one of these ids, each with a service that tells
/// its kind.
fn those_of(
    devices: impl Iterator<Item = ScannedDevice>,
    ids: &[String],
    kind: DeviceKind,
) -> Vec<ScannedDevice> {
    let is_one = |own: &ScannedDevice| {
        let mut ids = ids.iter();
        ids.any(|id| own.id.eq_ignore_ascii_case(id.trim()))
    };
    let mut own: Vec<_> = devices.filter(is_one).collect();
    for device in own.iter_mut().filter(|own| own.services.is_empty()) {
        device.services.push(gatt::uuid16(kind.advertises()));
    }
    own
}

/// How long a search takes that is to take `limit`. `rest`: how long the link to
/// a device is still to end.
fn long_enough(limit: Duration, rest: Option<Duration>) -> Duration {
    rest.map_or(limit, |rest| limit.max(rest + LINGERS))
}

/// Listens until `deadline`, or until `seen` has decided. The devices that are
/// connected already are asked for once: as soon as no link is to end any more.
/// One that keeps an old link is not on the air, and is found in no other way.
async fn look_around<A: Around>(
    around: &mut A,
    target: &Target,
    deadline: Instant,
    seen: &std::sync::Mutex<Sightings<A::Handle>>,
) -> Result<(), ProbeError> {
    let mut is_asked = false;
    loop {
        if !is_asked && !around.rests() {
            is_asked = true;
            for (device, handle) in around.linked().await? {
                lock(seen).on_system(target, &device, handle);
            }
        }
        let now = Instant::now();
        if now >= deadline || lock(seen).decided(now) {
            return Ok(());
        }
        for (device, handle) in around.heard().await {
            lock(seen).saw(target, &device, handle);
        }
    }
}

impl Bluetooth {
    /// The Bluetooth of this computer from now on, whether it is on, allowed
    /// and there yet or not: [`Bluetooth::power`] says so. On macOS the first
    /// use shows the question of the system, so nothing of it is touched
    /// before `ready` is over.
    pub fn keep(ready: impl Future<Output = ()> + Send + 'static) -> Self {
        Self::kept(adapter::keep_after(ready, System, None))
    }

    fn kept(kept: Kept<Adapter>) -> Self {
        Self {
            adapter: kept.adapter,
            power: kept.state,
            scan: Arc::new(Scan {
                users: Mutex::default(),
                running: kept.scans,
            }),
            connections: Arc::default(),
        }
    }

    /// The connection to a device, the same one for each of its roles.
    pub(crate) fn connection(&self, id: PeripheralId) -> Arc<Connection> {
        lock(&self.connections).of(id)
    }

    /// The same by the text of the id: a new one for a device that had no link.
    pub(crate) fn connection_of(&self, id: &str) -> Arc<Connection> {
        lock(&self.connections).find(id).unwrap_or_default()
    }

    /// A program before this one has closed the link to this trainer, and it did
    /// not confirm that it let go. The system may still have that link and hand
    /// it out again, and then the trainer keeps its load: so nobody links to it
    /// for some seconds, as after a link that was closed here. Say it before
    /// anything is looked for.
    pub fn rest(&self, id: &str) {
        lock(&self.connections).rest(id);
    }

    /// Opens the first adapter and waits until it is powered on. On macOS
    /// the first use may show a permission prompt; `ready_timeout` leaves
    /// time to answer it.
    pub async fn open(ready_timeout: Duration) -> Result<Self, ProbeError> {
        let adapter = System.open().await?;
        let bluetooth = Self::kept(adapter::keep(System, Some(adapter)));
        let mut power = bluetooth.power();
        let ready = power.wait_for(|state| *state != AdapterState::Unknown);
        let state = match timeout(ready_timeout, ready).await {
            Ok(state) => state.map_or(AdapterState::Unknown, |state| *state),
            Err(_) => AdapterState::Unknown,
        };
        match state {
            AdapterState::On => Ok(bluetooth),
            AdapterState::Off => Err(ProbeError::PoweredOff),
            AdapterState::NotAllowed => Err(ProbeError::PermissionDenied),
            AdapterState::Missing => Err(ProbeError::NoAdapter),
            AdapterState::Unknown => Err(ProbeError::NotReady(ready_timeout)),
        }
    }

    /// The adapter's power state, kept up to date while any clone of this
    /// receiver is held.
    pub fn power(&self) -> watch::Receiver<AdapterState> {
        self.power.clone()
    }

    fn adapter(&self) -> Result<Adapter, ProbeError> {
        self.adapter.borrow().clone().ok_or(ProbeError::NoAdapter)
    }

    /// Starts scanning, unless a scan is running already, and listens. On
    /// Linux a scan switches Bluetooth on: never start one while the rider has
    /// it off.
    async fn listen(&self) -> Result<Listening, ProbeError> {
        let adapter = self.adapter()?;
        // Before the scan starts, so that its first advertisements count.
        let mut events = adapter.events().await?;
        if REMEMBERS {
            skip_remembered(&mut events);
        }
        let mut users = self.scan.users.lock().await;
        // Counted first: the guard gives the count back, also on an error.
        *users += 1;
        let scanning = Scanning {
            adapter: adapter.clone(),
            scan: self.scan.clone(),
        };
        if !self.scan.running.load(Ordering::Acquire) {
            adapter.start_scan(ScanFilter::default()).await?;
            self.scan.running.store(true, Ordering::Release);
        }
        drop(users);
        Ok(Listening {
            adapter,
            events,
            heard: HashSet::new(),
            _scanning: scanning,
        })
    }

    /// Scans for `duration` and returns every device seen.
    pub async fn scan(&self, duration: Duration) -> Result<Vec<ScannedDevice>, ProbeError> {
        let mut listening = self.listen().await?;
        let deadline = Instant::now() + duration;
        let mut seen = HashMap::new();
        while Instant::now() < deadline {
            // Read while it scans: BlueZ forgets the signal strength after.
            for (device, _) in listening.next().await {
                seen.insert(device.id.clone(), device);
            }
        }
        if !REMEMBERS {
            // With those that advertise nothing but themselves.
            for peripheral in listening.adapter.peripherals().await? {
                let device = scanned(&peripheral).await?;
                seen.insert(device.id.clone(), device);
            }
        }
        Ok(seen.into_values().collect())
    }

    /// The devices of one kind that are on the air, for as long as the
    /// receiver is there. It scans whenever Bluetooth is on.
    pub fn heard(&self, kind: DeviceKind) -> watch::Receiver<Vec<Heard>> {
        let (tx, rx) = watch::channel(Vec::new());
        let bluetooth = self.clone();
        tokio::spawn(async move {
            tokio::select! {
                _ = tx.closed() => {}
                _ = bluetooth.publish(kind, &tx) => {}
            }
        });
        rx
    }

    async fn publish(&self, kind: DeviceKind, heard: &watch::Sender<Vec<Heard>>) {
        let mut power = self.power();
        while power.wait_for(|s| *s == AdapterState::On).await.is_ok() {
            let listening = async {
                let mut air = Air::new(kind.advertises());
                let mut listening = self.listen().await?;
                loop {
                    for (device, _) in listening.next().await {
                        air.heard(Instant::now(), &device);
                    }
                    let list = air.list(Instant::now());
                    heard.send_if_modified(|old| {
                        let changed = *old != list;
                        *old = list;
                        changed
                    });
                }
            };
            tokio::select! {
                failed = listening => {
                    let _: Result<(), ProbeError> = failed;
                    sleep(SCAN_AGAIN).await;
                }
                _ = async { power.wait_for(|s| *s != AdapterState::On).await.is_ok() } => {}
            }
            heard.send_replace(Vec::new());
        }
    }

    /// Scans until a device whose id equals `query` is seen, or a fitness
    /// device (see [`ScannedDevice::is_fitness`]) whose name contains it,
    /// ignoring case. Fails if more than one name matches. Matching names
    /// only on fitness devices keeps the probe away from unrelated devices
    /// that happen to share part of a name.
    pub async fn find(&self, query: &str, scan_timeout: Duration) -> Result<Device, ProbeError> {
        let searched = self
            .search(Rule::Named(query.to_string()), &[], scan_timeout)
            .await?;
        if !searched.ambiguous.is_empty() {
            return Err(ProbeError::Ambiguous {
                query: query.to_string(),
                candidates: searched.ambiguous,
            });
        }
        searched
            .device
            .ok_or_else(|| ProbeError::NotFound(query.to_string()))
    }

    /// Looks for the device `rule` describes for up to `limit`: among the
    /// devices connected to this computer already that have one of
    /// `services`, then in a scan. A device under the id the rider gave or
    /// remembered is taken at once; one that matches by name, after
    /// [`crate::search::NAME_SETTLE`] and only if no other does. After
    /// [`Bluetooth::rest`] it goes on for long enough to outlast an old link.
    pub async fn search(
        &self,
        rule: Rule,
        services: &[u16],
        limit: Duration,
    ) -> Result<Searched, ProbeError> {
        let mut target = Target::new(rule);
        let seen = std::sync::Mutex::new(Sightings::new(Instant::now()));
        let rest = self.rest_until().map(|own| own - Instant::now());
        let limit = long_enough(limit, rest);
        self.look(&target, services, limit, &seen).await?;
        let seen = seen.into_inner().unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();
        let report = seen.report(now);
        let ambiguous = if report.ambiguous {
            seen.labels()
        } else {
            Vec::new()
        };
        let device = match seen.verdict(now) {
            Verdict::Known(found) | Verdict::New(found) => {
                target.found(&found.id, found.name.as_deref());
                Some(Device {
                    peripheral: found.handle,
                    id: found.id,
                    name: found.name,
                    bluetooth: self.clone(),
                    target,
                })
            }
            Verdict::Ambiguous | Verdict::Nothing => None,
        };
        Ok(Searched {
            device,
            report,
            ambiguous,
        })
    }

    /// Looks for `target` for up to `limit`, noting in `seen` what it
    /// sees: the devices connected to this computer already that have one of
    /// `services`, and every device that advertises while a scan runs. Ends
    /// early once `seen` has decided.
    pub(crate) async fn look(
        &self,
        target: &Target,
        services: &[u16],
        limit: Duration,
        seen: &std::sync::Mutex<Sightings<Peripheral>>,
    ) -> Result<(), ProbeError> {
        let deadline = Instant::now() + limit;
        let mut here = Here {
            bluetooth: self,
            services,
            listening: self.listen().await?,
        };
        look_around(&mut here, target, deadline, seen).await
    }

    /// Until when the link to a device is to end, if that is still to come.
    fn rest_until(&self) -> Option<Instant> {
        lock(&self.connections).rest_until()
    }

    /// Those of the devices `ids` that are connected to this computer still when
    /// their rest is over, see [`Bluetooth::rest`]. A device with a link is not on
    /// the air, so [`Bluetooth::scan`] does not hear it: BlueZ keeps the link of a
    /// program that was killed for as long as the device does. Windows says neither
    /// the services nor the name of such a device, but it was found by one of them.
    pub async fn still_linked(
        &self,
        ids: &[String],
        kind: DeviceKind,
    ) -> Result<Vec<ScannedDevice>, ProbeError> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        if let Some(until) = self.rest_until() {
            sleep_until(until).await;
        }
        let linked = self.connected_with(kind.services()).await?;
        let devices = linked.into_iter().map(|(device, _)| device);
        Ok(those_of(devices, ids, kind))
    }

    /// The devices connected to this computer already, by this app or
    /// another, that have one of `services`. Empty where the platform
    /// cannot tell. Not while the link to a device is to end: on Windows
    /// btleplug opens every connected device to look at it, and an open one
    /// keeps its link.
    async fn connected_with(
        &self,
        services: &[u16],
    ) -> Result<Vec<(ScannedDevice, Peripheral)>, ProbeError> {
        let mut own = Vec::new();
        if services.is_empty() {
            return Ok(own);
        }
        let options = RetrievePeripheralsOptions {
            identifiers: None,
            services: Some(services.iter().map(|&s| gatt::uuid16(s)).collect()),
        };
        let Ok(adapter) = self.adapter() else {
            return Ok(own);
        };
        for peripheral in retrieved(adapter, options).await.unwrap_or_default() {
            own.push((scanned(&peripheral).await?, peripheral));
        }
        Ok(own)
    }

    /// A fresh handle to the device with `id`, from the system, without
    /// scanning. The system hands one out for any id it knows, so the
    /// device may not be around, or no longer be under this id: connecting
    /// to it then waits forever.
    ///
    /// On macOS this is also what brings a handle from before a loss back to
    /// life.
    pub(crate) async fn retrieve(&self, id: &str) -> Result<Peripheral, ProbeError> {
        let not_found = || ProbeError::NotFound(id.to_string());
        let adapter = self.adapter()?;
        let known = adapter
            .peripherals()
            .await?
            .into_iter()
            .map(|p| p.id())
            .find(|p| p.to_string().eq_ignore_ascii_case(id.trim()));
        let wanted = known.or_else(|| peripheral_id(id)).ok_or_else(not_found)?;
        let options = RetrievePeripheralsOptions {
            identifiers: Some(vec![wanted.clone()]),
            services: None,
        };
        let found = retrieved(adapter, options).await?;
        found
            .into_iter()
            .find(|p| p.id() == wanted)
            .ok_or_else(not_found)
    }
}

/// The devices the system hands out for `options`.
///
/// On Windows btleplug opens each of them to look at it, and drops it again on
/// the same thread, which can block like the end of a link: see
/// [`crate::aside`]. On macOS it has to stay on the runtime of the adapter,
/// which carries what becomes of the device.
async fn retrieved(
    adapter: Adapter,
    options: RetrievePeripheralsOptions,
) -> Result<Vec<Peripheral>, ProbeError> {
    let asks = async move { adapter.retrieve_peripherals(options).await };
    let found = timeout(OPERATION_TIMEOUT, async {
        match ENDS_AT_ONCE {
            true => Some(asks.await),
            false => Thread::new().run(asks).await,
        }
    });
    let too_late = ProbeError::Timeout("retrieving a device");
    match found.await {
        Ok(Some(found)) => Ok(found?),
        Ok(None) | Err(_) => Err(too_late),
    }
}

/// The platform's id for a device, from its text as
/// [`ScannedDevice::id`] shows it. On macOS that is the system's
/// identifier, which can be retrieved without having seen the device in
/// this run; elsewhere only a device seen in this run is known by id.
#[cfg(target_vendor = "apple")]
fn peripheral_id(text: &str) -> Option<PeripheralId> {
    Uuid::parse_str(text.trim()).ok().map(PeripheralId::from)
}

#[cfg(not(target_vendor = "apple"))]
fn peripheral_id(_text: &str) -> Option<PeripheralId> {
    None
}

fn lock<T>(mutex: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

/// Whether the system remembers devices and lists them as if they were there.
/// BlueZ does, for 30 s after it heard one last, or until it is told to forget
/// it.
const REMEMBERS: bool = cfg!(target_os = "linux");

/// What an event of the adapter says of a device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Sign {
    Discovered,
    SignalStrength,
    /// Something it sent.
    Advertised,
}

fn sign(event: CentralEvent) -> Option<(PeripheralId, Sign)> {
    match event {
        CentralEvent::DeviceDiscovered(id) => Some((id, Sign::Discovered)),
        CentralEvent::RssiUpdate { id, .. } => Some((id, Sign::SignalStrength)),
        CentralEvent::DeviceUpdated(id)
        | CentralEvent::ManufacturerDataAdvertisement { id, .. }
        | CentralEvent::ServiceDataAdvertisement { id, .. }
        | CentralEvent::ServicesAdvertisement { id, .. } => Some((id, Sign::Advertised)),
        _ => None,
    }
}

/// Whether the device was heard just now.
///
/// On macOS a discovery does not say so: retrieving a device by its id reports
/// one too. Where the system `remembers`, a device it knows already is not
/// discovered again, and may advertise nothing but what was known: then only
/// its signal strength is news. BlueZ reports that with every advertisement of
/// a scan with a filter, as btleplug's is, and forgets it when the scan ends.
fn is_heard(sign: Sign, remembers: bool) -> bool {
    match sign {
        Sign::Advertised => true,
        Sign::Discovered | Sign::SignalStrength => remembers,
    }
}

/// Takes away what a stream of events begins with where the system remembers
/// devices: btleplug reports each of them as if it had been heard. All of that
/// is there at once, and what is heard comes after it.
fn skip_remembered(events: &mut (impl Stream + Unpin)) {
    while let Some(Some(_)) = events.next().now_or_never() {}
}

/// The name a device gives itself, as one line that can be shown: whoever is
/// near can call a device whatever they like.
pub(crate) fn name_on_the_air(properties: &PeripheralProperties) -> Option<String> {
    let own = properties.local_name.as_ref();
    let name = own.or(properties.advertisement_name.as_ref())?;
    Some(text::plain(name))
}

async fn scanned(peripheral: &Peripheral) -> Result<ScannedDevice, ProbeError> {
    let properties = peripheral.properties().await?.unwrap_or_default();
    let name = name_on_the_air(&properties);
    let mut services = properties.services;
    services.extend(properties.service_data.keys().copied());
    services.sort();
    services.dedup();
    Ok(ScannedDevice {
        id: peripheral.id().to_string(),
        name,
        rssi: properties.rssi,
        services,
    })
}

/// A GATT service and its characteristics.
#[derive(Debug, Clone, PartialEq)]
pub struct ServiceInfo {
    pub uuid: Uuid,
    pub primary: bool,
    pub characteristics: Vec<CharacteristicInfo>,
}

/// A characteristic and its properties: `read`, `write`,
/// `write-without-response`, `notify`, `indicate` and the rarer ones.
#[derive(Debug, Clone, PartialEq)]
pub struct CharacteristicInfo {
    pub uuid: Uuid,
    pub properties: Vec<&'static str>,
}

/// The value of an allow-listed characteristic, or why it could not be read.
#[derive(Debug, Clone, PartialEq)]
pub struct ReadValue {
    pub characteristic: u16,
    pub value: Result<Vec<u8>, String>,
}

/// What a connected device offers.
#[derive(Debug, Clone, PartialEq)]
pub struct GattTable {
    pub services: Vec<ServiceInfo>,
    /// Values of the characteristics in [`READ_ALLOWLIST`] that the device
    /// has and allows to read, in allow-list order.
    pub reads: Vec<ReadValue>,
}

impl GattTable {
    /// The device has a service with this 16-bit UUID.
    pub fn has_service(&self, short: u16) -> bool {
        self.services
            .iter()
            .any(|s| gatt::short(&s.uuid) == Some(short))
    }
}

/// A notification received while listening.
#[derive(Debug, Clone, PartialEq)]
pub struct Notified {
    pub characteristic: Uuid,
    pub value: Vec<u8>,
}

/// Notifications from the characteristics in [`LISTEN_ALLOWLIST`] that the
/// device has.
pub struct Listener {
    stream: Pin<Box<dyn Stream<Item = ValueNotification> + Send>>,
    /// The characteristics subscribed to.
    pub subscribed: Vec<u16>,
    /// The characteristics that could not be subscribed to, and why.
    pub failed: Vec<(u16, String)>,
}

impl Listener {
    /// The next notification; `None` when the device is gone.
    pub async fn next(&mut self) -> Option<Notified> {
        self.stream.next().await.map(|n| Notified {
            characteristic: n.uuid,
            value: n.value,
        })
    }
}

/// A device found by [`Bluetooth::find`] or [`Bluetooth::search`].
pub struct Device {
    pub(crate) peripheral: Peripheral,
    pub id: String,
    pub name: Option<String>,
    /// The adapter it was found on, to find it again.
    pub(crate) bluetooth: Bluetooth,
    /// What it was found by, and what it is known by now.
    pub(crate) target: Target,
}

impl Device {
    /// What it is called. Local only.
    pub fn identity(&self) -> Identity {
        Identity {
            id: self.id.clone(),
            name: self.name.clone(),
        }
    }

    /// Connects and discovers services.
    pub async fn connect(&self) -> Result<(), ProbeError> {
        timeout(CONNECT_TIMEOUT, self.peripheral.connect())
            .await
            .map_err(|_| ProbeError::Timeout("connect"))??;
        timeout(DISCOVER_TIMEOUT, self.peripheral.discover_services())
            .await
            .map_err(|_| ProbeError::Timeout("service discovery"))??;
        Ok(())
    }

    pub async fn disconnect(&self) -> Result<(), ProbeError> {
        timeout(OPERATION_TIMEOUT, self.peripheral.disconnect())
            .await
            .map_err(|_| ProbeError::Timeout("disconnect"))??;
        Ok(())
    }

    /// Lists services and characteristics and reads the allow-listed
    /// characteristics. Needs [`Device::connect`] first.
    pub async fn inspect(&self) -> Result<GattTable, ProbeError> {
        let services = self
            .peripheral
            .services()
            .into_iter()
            .map(|s| ServiceInfo {
                uuid: s.uuid,
                primary: s.primary,
                characteristics: s
                    .characteristics
                    .into_iter()
                    .map(|c| CharacteristicInfo {
                        uuid: c.uuid,
                        properties: property_names(c.properties),
                    })
                    .collect(),
            })
            .collect();

        let mut reads = Vec::new();
        for short in READ_ALLOWLIST {
            let Some(c) = self.characteristic(short, CharPropFlags::READ) else {
                continue;
            };
            let value = match timeout(OPERATION_TIMEOUT, self.peripheral.read(&c)).await {
                Ok(Ok(bytes)) => Ok(bytes),
                Ok(Err(err)) => Err(err.to_string()),
                Err(_) => Err("read timed out".to_string()),
            };
            reads.push(ReadValue {
                characteristic: short,
                value,
            });
        }
        Ok(GattTable { services, reads })
    }

    /// Subscribes to the allow-listed characteristics the device has.
    /// Needs [`Device::connect`] first.
    pub async fn listen(&self) -> Result<Listener, ProbeError> {
        // Take the stream before subscribing, so no notification is missed.
        let stream = self.peripheral.notifications().await?;
        let mut subscribed = Vec::new();
        let mut failed = Vec::new();
        for short in LISTEN_ALLOWLIST {
            let Some(c) =
                self.characteristic(short, CharPropFlags::NOTIFY | CharPropFlags::INDICATE)
            else {
                continue;
            };
            match timeout(OPERATION_TIMEOUT, self.peripheral.subscribe(&c)).await {
                Ok(Ok(())) => subscribed.push(short),
                Ok(Err(err)) => failed.push((short, err.to_string())),
                Err(_) => failed.push((short, "subscribe timed out".to_string())),
            }
        }
        Ok(Listener {
            stream,
            subscribed,
            failed,
        })
    }

    /// The first characteristic with this 16-bit UUID that has any of the
    /// given properties.
    fn characteristic(&self, short: u16, any_of: CharPropFlags) -> Option<Characteristic> {
        self.peripheral
            .characteristics()
            .into_iter()
            .find(|c| gatt::short(&c.uuid) == Some(short) && c.properties.intersects(any_of))
    }
}

fn property_names(flags: CharPropFlags) -> Vec<&'static str> {
    [
        (CharPropFlags::BROADCAST, "broadcast"),
        (CharPropFlags::READ, "read"),
        (
            CharPropFlags::WRITE_WITHOUT_RESPONSE,
            "write-without-response",
        ),
        (CharPropFlags::WRITE, "write"),
        (CharPropFlags::NOTIFY, "notify"),
        (CharPropFlags::INDICATE, "indicate"),
        (
            CharPropFlags::AUTHENTICATED_SIGNED_WRITES,
            "authenticated-signed-writes",
        ),
        (CharPropFlags::EXTENDED_PROPERTIES, "extended-properties"),
    ]
    .into_iter()
    .filter(|(flag, _)| flags.contains(*flag))
    .map(|(_, name)| name)
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::role::REST;

    #[test]
    fn allowlists_never_include_identifiers_or_control_points() {
        for forbidden in [
            ch::SERIAL_NUMBER,
            ch::SYSTEM_ID,
            ch::DEVICE_NAME,
            ch::PNP_ID,
            ch::FITNESS_MACHINE_CONTROL_POINT,
            ch::CYCLING_POWER_CONTROL_POINT,
            ch::SC_CONTROL_POINT,
            ch::HEART_RATE_CONTROL_POINT,
        ] {
            assert!(!READ_ALLOWLIST.contains(&forbidden), "{forbidden:#06X}");
            assert!(!LISTEN_ALLOWLIST.contains(&forbidden), "{forbidden:#06X}");
        }
    }

    #[test]
    fn property_names_in_order() {
        assert_eq!(
            property_names(CharPropFlags::WRITE | CharPropFlags::INDICATE),
            vec!["write", "indicate"]
        );
        assert_eq!(
            property_names(CharPropFlags::READ | CharPropFlags::NOTIFY),
            vec!["read", "notify"]
        );
    }

    #[test]
    fn fitness_device_by_advertised_service() {
        let mut d = ScannedDevice {
            id: "x".to_string(),
            name: None,
            rssi: None,
            services: vec![gatt::uuid16(0x180F)],
        };
        assert!(!d.is_fitness());
        d.services.push(gatt::uuid16(0x1826));
        assert!(d.is_fitness());
    }

    #[test]
    fn a_name_on_the_air_does_nothing_to_a_terminal() {
        let mut own = PeripheralProperties {
            advertisement_name: Some("T2\n1  KICKR\u{1b}[1A".into()),
            ..Default::default()
        };
        assert_eq!(name_on_the_air(&own).as_deref(), Some("T2 1  KICKR[1A"));
        own.local_name = Some("T2 1234\0".into());
        assert_eq!(name_on_the_air(&own).as_deref(), Some("T2 1234"));
        assert_eq!(name_on_the_air(&PeripheralProperties::default()), None);
    }

    /// A trainer that keeps the link of a program that was killed: the system
    /// lists it, and it is not on the air.
    struct Held {
        rests_until: Instant,
        asked: u32,
    }

    impl Around for Held {
        type Handle = ();

        fn rests(&self) -> bool {
            Instant::now() < self.rests_until
        }

        async fn linked(&mut self) -> Result<Vec<(ScannedDevice, ())>, ProbeError> {
            assert!(!self.rests(), "an open one keeps its link");
            self.asked += 1;
            let device = ScannedDevice {
                id: "one".into(),
                name: Some("T2 1234".into()),
                rssi: None,
                services: vec![gatt::uuid16(0x1826)],
            };
            Ok(vec![(device, ())])
        }

        async fn heard(&mut self) -> Vec<(ScannedDevice, ())> {
            sleep(POLL_INTERVAL).await;
            Vec::new()
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_device_that_keeps_an_old_link_is_found_after_its_rest() {
        for (query, rest) in [("one", 0), ("t2", 0), ("one", 10), ("t2", 10)] {
            let begun = Instant::now();
            let rest = Duration::from_secs(rest);
            let mut around = Held {
                rests_until: begun + rest,
                asked: 0,
            };
            let target = Target::new(Rule::Named(query.into()));
            let seen = std::sync::Mutex::new(Sightings::new(begun));
            // As long as the rest takes, and no longer.
            let deadline = begun + Duration::from_secs(10);
            let found = look_around(&mut around, &target, deadline, &seen).await;
            found.unwrap();
            let verdict = seen.into_inner().unwrap().verdict(Instant::now());
            assert!(
                matches!(verdict, Verdict::Known(_) | Verdict::New(_)),
                "{query}, {rest:?}"
            );
            assert!(begun.elapsed() >= rest && around.asked == 1, "{query}");
        }
    }

    #[test]
    fn a_search_outlasts_an_old_link() {
        let secs = Duration::from_secs;
        assert_eq!(long_enough(secs(10), None), secs(10));
        assert_eq!(long_enough(secs(10), Some(REST)), REST + LINGERS);
        assert_eq!(long_enough(secs(60), Some(REST)), secs(60));
    }

    /// As Windows lists them.
    #[test]
    fn a_trainer_with_an_old_link_is_known_as_one() {
        let linked = |id: &str, services: &[u16]| ScannedDevice {
            id: id.into(),
            name: None,
            rssi: None,
            services: services.iter().map(|&own| gatt::uuid16(own)).collect(),
        };
        let all = [
            linked("AB:01", &[]),
            linked("AB:02", &[]),
            linked("AB:03", &[0x1818]),
        ];
        let ids = ["ab:01".to_string(), " ab:03".to_string()];
        let own = those_of(all.into_iter(), &ids, DeviceKind::Trainer);
        assert_eq!(
            own,
            [linked("AB:01", &[0x1826]), linked("AB:03", &[0x1818])]
        );
    }

    /// What a search makes of the events of an adapter.
    mod events {
        use futures::stream;
        use tokio::time::advance;

        use super::*;
        use crate::gatt::service;
        use crate::search::NAME_SETTLE;

        const NAME: &str = "HRM 1234";
        const OLD: &str = "old";
        const NEW: &str = "new";

        type Event = (&'static str, Sign);

        /// What btleplug begins with on Linux, for a device it remembers.
        fn remembered(id: &'static str) -> [Event; 2] {
            [(id, Sign::Discovered), (id, Sign::Advertised)]
        }

        /// An advertisement of a device that BlueZ knows already.
        fn advertises(id: &'static str) -> Event {
            (id, Sign::SignalStrength)
        }

        /// A search for [`OLD`] on Linux, called [`NAME`] as every device
        /// here: the list of what is remembered, then `live` for each of two
        /// seconds and more.
        async fn search(known: &[&'static str], live: &[Event]) -> Verdict<()> {
            let target = Target::new(Rule::Remembered {
                id: OLD.into(),
                name: Some(NAME.into()),
            });
            let list: Vec<_> = known.iter().flat_map(|id| remembered(id)).collect();
            let mut events = Box::pin(stream::iter(list).chain(stream::pending()));
            skip_remembered(&mut events);
            assert!(events.next().now_or_never().is_none());
            let mut seen = Sightings::new(Instant::now());
            for _ in 0..=NAME_SETTLE.as_secs() {
                for (id, _) in live.iter().filter(|(_, sign)| is_heard(*sign, true)) {
                    let device = ScannedDevice {
                        id: id.to_string(),
                        name: Some(NAME.into()),
                        rssi: Some(-60),
                        services: vec![gatt::uuid16(service::HEART_RATE)],
                    };
                    seen.saw(&target, &device, ());
                }
                advance(Duration::from_secs(1)).await;
            }
            seen.verdict(Instant::now())
        }

        #[tokio::test(start_paused = true)]
        async fn a_remembered_device_that_is_silent_is_not_there() {
            assert!(matches!(search(&[OLD], &[]).await, Verdict::Nothing));
            assert!(matches!(search(&[NEW], &[]).await, Verdict::Nothing));
        }

        #[tokio::test(start_paused = true)]
        async fn a_remembered_device_that_advertises_is_there() {
            let verdict = search(&[OLD, NEW], &[advertises(OLD)]).await;
            assert!(matches!(verdict, Verdict::Known(own) if own.id == OLD));
        }

        #[tokio::test(start_paused = true)]
        async fn a_sensor_under_a_new_address_is_not_taken_for_two() {
            // New to BlueZ, or heard by it before.
            for (known, live) in [
                (&[OLD][..], &remembered(NEW)[..]),
                (&[OLD, NEW][..], &[advertises(NEW)][..]),
            ] {
                let verdict = search(known, live).await;
                assert!(matches!(verdict, Verdict::New(own) if own.id == NEW));
            }
        }

        #[tokio::test(start_paused = true)]
        async fn two_of_one_name_on_the_air_are_still_the_riders_choice() {
            let live = [advertises(NEW), advertises("third")];
            let verdict = search(&[OLD, NEW, "third"], &live).await;
            assert!(matches!(verdict, Verdict::Ambiguous));
        }

        #[test]
        fn on_macos_only_an_advertisement_counts() {
            assert!(!is_heard(Sign::Discovered, false));
            assert!(!is_heard(Sign::SignalStrength, false));
            assert!(is_heard(Sign::Advertised, false));
        }

        /// An id can be made up on macOS only.
        #[cfg(target_vendor = "apple")]
        #[test]
        fn the_events_of_the_adapter_are_told_apart() {
            let id = || PeripheralId::from(Uuid::from_u128(1));
            for (event, own) in [
                (CentralEvent::DeviceDiscovered(id()), Sign::Discovered),
                (
                    CentralEvent::RssiUpdate {
                        id: id(),
                        rssi: -60,
                    },
                    Sign::SignalStrength,
                ),
                (CentralEvent::DeviceUpdated(id()), Sign::Advertised),
                (
                    CentralEvent::ServicesAdvertisement {
                        id: id(),
                        services: Vec::new(),
                    },
                    Sign::Advertised,
                ),
            ] {
                assert_eq!(sign(event), Some((id(), own)));
            }
            assert_eq!(sign(CentralEvent::DeviceConnected(id())), None);
        }
    }
}
