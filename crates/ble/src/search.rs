//! Telling the wanted device from the others nearby, and what a scan saw.
//! No I/O: the scans themselves are [`crate::probe::Bluetooth`]'s.
//!
//! A device is wanted by a [`Rule`] the rider gave: named on the command
//! line, or remembered from an earlier ride. While a task keeps finding it
//! again, it is a [`Target`]: the ids it has had and its full name once
//! known.
//!
//! An id is only what the system calls the device today. On macOS it
//! stands for an address, and a sensor that comes back with a new random
//! address comes back under a new id. A device seen under an id it had is
//! the device. Under a new id it is accepted by its name, and only when
//! exactly one device nearby has that name and the scan has run for
//! [`NAME_SETTLE`]: the rule is never widened beyond what the rider chose,
//! and two devices that fit it are both refused.
//!
//! A [`ScanReport`] says what a scan saw without naming any device, so it
//! can go into a trace.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt;
use std::time::Duration;

use takeapull_core::device::{Heard, Identity};
use takeapull_core::text;
use tokio::time::Instant;
use uuid::Uuid;

use crate::gatt;
use crate::probe::ScannedDevice;

/// How long a scan runs before a device that matches by name alone, under
/// a new id, is accepted. Long enough to see a second device with the same
/// name, or the wanted one under its own id, if they are advertising.
pub const NAME_SETTLE: Duration = Duration::from_secs(2);

/// The rule the rider gave for a device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Rule {
    /// Named on the command line: a device id, or part of the name of a
    /// fitness device, in any case.
    Named(String),
    /// Remembered from an earlier ride: its id, and the full name it
    /// advertised, if known.
    Remembered { id: String, name: Option<String> },
}

/// How a device matches.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Match {
    /// By an id the wanted device has had, or the id the rider named.
    Id,
    /// By name alone: under an id the wanted device has not had.
    Name,
}

/// The wanted device, as a task keeps finding it again: the rider's rule,
/// the ids it has had and its full name once known. Local only: it names
/// the device, and never goes into a trace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    rule: Rule,
    /// Ids the device has had, the latest last.
    ids: Vec<String>,
    /// The full name it advertises.
    name: Option<String>,
}

impl Target {
    pub fn new(rule: Rule) -> Self {
        let mut target = Self {
            rule: rule.clone(),
            ids: Vec::new(),
            name: None,
        };
        if let Rule::Remembered { id, name } = &rule {
            if !id.trim().is_empty() {
                target.ids.push(id.trim().to_string());
            }
            // As a scan would show it, however it was written down.
            let name = name.as_deref().map(text::plain);
            target.name = name.filter(|n| !n.trim().is_empty());
        }
        target
    }

    pub fn rule(&self) -> &Rule {
        &self.rule
    }

    /// The id the device had last, to retrieve it by.
    pub fn id(&self) -> Option<&str> {
        self.ids.last().map(String::as_str)
    }

    /// The full name it advertises, once known.
    pub fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }

    /// The device has been found or connected under `id`, advertising
    /// `name`. A name already known is kept when none is given.
    pub fn found(&mut self, id: &str, name: Option<&str>) {
        if !self.ids.iter().any(|known| known.eq_ignore_ascii_case(id)) {
            self.ids.push(id.to_string());
        }
        if let Some(name) = name.filter(|n| !n.trim().is_empty()) {
            self.name = Some(name.to_string());
        }
    }

    /// Whether `device` is the wanted one, and how.
    ///
    /// - An id it has had, or the id the rider named, is the device.
    /// - Once its full name is known, under a new id only a device with
    ///   that exact name, and with a fitness service if it advertises any
    ///   service at all.
    /// - Before that, for a device the rider named by part of its name: a
    ///   fitness device whose name contains it, in any case.
    pub fn matches(&self, device: &ScannedDevice) -> Option<Match> {
        let same = |id: &str| id.trim().eq_ignore_ascii_case(device.id.trim());
        if self.ids.iter().any(|id| same(id)) {
            return Some(Match::Id);
        }
        if let Rule::Named(query) = &self.rule
            && same(query)
        {
            return Some(Match::Id);
        }
        let name = device.name.as_deref()?;
        if let Some(known) = &self.name {
            let fits = device.services.is_empty() || device.is_fitness();
            return (name.trim() == known.trim() && fits).then_some(Match::Name);
        }
        match &self.rule {
            Rule::Named(query) => {
                let needle = query.trim().to_lowercase();
                let fits = !needle.is_empty()
                    && device.is_fitness()
                    && name.to_lowercase().contains(&needle);
                fits.then_some(Match::Name)
            }
            Rule::Remembered { .. } => None,
        }
    }

    /// Everything here that names the device, to keep out of error texts.
    pub fn private(&self) -> Vec<String> {
        let mut words = self.ids.clone();
        words.extend(self.name.clone());
        match &self.rule {
            Rule::Named(query) => words.push(query.clone()),
            Rule::Remembered { id, name } => {
                words.push(id.clone());
                words.extend(name.clone());
            }
        }
        words.retain(|word| !word.trim().is_empty());
        words
    }
}

/// How long a device counts as nearby after it was heard last. BlueZ reports
/// one once per round of its discovery, and a round takes some 10 s.
pub const HEARD_FOR: Duration = Duration::from_secs(15);

/// The devices of one kind that are on the air now.
#[derive(Debug)]
pub struct Air {
    /// The service that makes it one of this kind.
    service: Uuid,
    /// By id, and when each was heard last.
    heard: BTreeMap<String, (Instant, Heard)>,
}

impl Air {
    pub fn new(service: u16) -> Self {
        Self {
            service: gatt::uuid16(service),
            heard: BTreeMap::new(),
        }
    }

    /// `device` was heard at `now`.
    pub fn heard(&mut self, now: Instant, device: &ScannedDevice) {
        if !device.services.contains(&self.service) {
            return;
        }
        let heard = Heard {
            device: Identity {
                id: device.id.clone(),
                name: device.name.clone().filter(|n| !n.trim().is_empty()),
            },
            rssi: device.rssi,
        };
        self.heard.insert(device.id.clone(), (now, heard));
    }

    /// Those heard not longer than [`HEARD_FOR`] ago.
    pub fn list(&mut self, now: Instant) -> Vec<Heard> {
        self.heard
            .retain(|_, (at, _)| now.saturating_duration_since(*at) <= HEARD_FOR);
        self.heard
            .values()
            .map(|(_, heard)| heard.clone())
            .collect()
    }
}

/// A device that matched in a scan.
#[derive(Debug, Clone)]
pub struct Candidate<H> {
    /// A handle to connect to it.
    pub handle: H,
    pub id: String,
    pub name: Option<String>,
    pub how: Match,
    pub rssi: Option<i16>,
    /// Connected to this computer already, by this app or another, rather
    /// than seen advertising.
    pub on_system: bool,
}

/// What a scan decided.
#[derive(Debug)]
pub enum Verdict<H> {
    /// Seen under an id it has had.
    Known(Candidate<H>),
    /// The one device that matches by name, under a new id, after
    /// [`NAME_SETTLE`].
    New(Candidate<H>),
    /// More than one device matches by name: none is taken.
    Ambiguous,
    /// Not seen, or not long enough to trust a match by name.
    Nothing,
}

/// What a scan has seen so far: every device advertising, and those that
/// match the target.
#[derive(Debug)]
pub struct Sightings<H> {
    started: Instant,
    /// Ids seen advertising.
    seen: HashSet<String>,
    /// Matching devices, by id.
    matched: HashMap<String, Candidate<H>>,
}

impl<H> Sightings<H> {
    pub fn new(started: Instant) -> Self {
        Self {
            started,
            seen: HashSet::new(),
            matched: HashMap::new(),
        }
    }

    /// `device` advertised, with `handle` to connect to it.
    pub fn saw(&mut self, target: &Target, device: &ScannedDevice, handle: H) {
        self.seen.insert(device.id.to_lowercase());
        self.note(target, device, handle, false);
    }

    /// `device` is connected to this computer already: it may not
    /// advertise, but it can be connected to.
    pub fn on_system(&mut self, target: &Target, device: &ScannedDevice, handle: H) {
        self.note(target, device, handle, true);
    }

    fn note(&mut self, target: &Target, device: &ScannedDevice, handle: H, on_system: bool) {
        let Some(how) = target.matches(device) else {
            return;
        };
        let key = device.id.to_lowercase();
        // Seen advertising counts over connected to this computer.
        let on_system = on_system && self.matched.get(&key).is_none_or(|c| c.on_system);
        self.matched.insert(
            key,
            Candidate {
                handle,
                id: device.id.clone(),
                name: device.name.clone(),
                how,
                rssi: device.rssi,
                on_system,
            },
        );
    }

    fn known(&self) -> Option<&Candidate<H>> {
        // One advertising beats one only connected to this computer.
        self.matched
            .values()
            .filter(|c| c.how == Match::Id)
            .min_by_key(|c| c.on_system)
    }

    fn by_name(&self) -> Vec<&Candidate<H>> {
        self.matched
            .values()
            .filter(|c| c.how == Match::Name)
            .collect()
    }

    /// Whether the scan can stop: the device is seen under an id it has
    /// had, more than one device matches by name, or one has matched by
    /// name for long enough.
    pub fn decided(&self, now: Instant) -> bool {
        if self.known().is_some() {
            return true;
        }
        match self.by_name().len() {
            0 => false,
            1 => now.saturating_duration_since(self.started) >= NAME_SETTLE,
            _ => true,
        }
    }

    /// Whether a device matches by name under a new id, settled, and none
    /// under an id it has had: what calls for a new handle.
    pub fn is_new(&self, now: Instant) -> bool {
        matches!(self.verdict_kind(now), Some(Match::Name))
    }

    fn verdict_kind(&self, now: Instant) -> Option<Match> {
        if self.known().is_some() {
            return Some(Match::Id);
        }
        let settled = now.saturating_duration_since(self.started) >= NAME_SETTLE;
        (self.by_name().len() == 1 && settled).then_some(Match::Name)
    }

    /// `name (id)` of each device that matched by name, for the rider to
    /// choose from. Local only: it names devices.
    pub fn labels(&self) -> Vec<String> {
        let mut labels: Vec<String> = self
            .by_name()
            .into_iter()
            .map(|c| format!("{} ({})", c.name.as_deref().unwrap_or("(no name)"), c.id))
            .collect();
        labels.sort();
        labels
    }

    /// What the scan saw, naming no device.
    pub fn report(&self, now: Instant) -> ScanReport {
        let by_name = self.by_name();
        let wanted = self
            .known()
            .map(|c| (c, false))
            .or_else(|| (by_name.len() == 1).then(|| (by_name[0], true)))
            .map(|(c, new_id)| Sighting {
                new_id,
                on_system: c.on_system,
                rssi: c.rssi,
            });
        ScanReport {
            ran: now.saturating_duration_since(self.started),
            seen: self.seen.len(),
            matched: self.matched.len(),
            wanted,
            ambiguous: self.known().is_none() && by_name.len() > 1,
        }
    }

    /// The verdict, taking the candidate out.
    pub fn verdict(mut self, now: Instant) -> Verdict<H> {
        match self.verdict_kind(now) {
            Some(Match::Id) => {
                let key = self
                    .known()
                    .map(|c| c.id.to_lowercase())
                    .expect("a known candidate");
                Verdict::Known(self.matched.remove(&key).expect("a known candidate"))
            }
            Some(Match::Name) => {
                let key = self.by_name()[0].id.to_lowercase();
                Verdict::New(self.matched.remove(&key).expect("a candidate"))
            }
            None if self.by_name().len() > 1 => Verdict::Ambiguous,
            None => Verdict::Nothing,
        }
    }
}

/// The wanted device as a scan saw it. Names nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sighting {
    /// Under an id it had not had before.
    pub new_id: bool,
    /// Connected to this computer already, not seen advertising.
    pub on_system: bool,
    /// Signal strength, in dBm, when the platform reported it.
    pub rssi: Option<i16>,
}

/// What a scan saw, for a trace: how long it ran, how many devices were
/// advertising, how many of them matched, and whether the wanted device was
/// among them. Names no device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScanReport {
    pub ran: Duration,
    /// Devices seen advertising.
    pub seen: usize,
    /// Devices that matched the rule, advertising or connected to this
    /// computer.
    pub matched: usize,
    pub wanted: Option<Sighting>,
    /// More than one device matched by name, and none under an id the
    /// wanted one has had.
    pub ambiguous: bool,
}

impl fmt::Display for ScanReport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{:.1} s, {} devices seen advertising, {} matching; ",
            self.ran.as_secs_f64(),
            self.seen,
            self.matched
        )?;
        match self.wanted {
            _ if self.ambiguous => f.write_str("more than one matches by name: none taken"),
            None => f.write_str("wanted not seen advertising"),
            Some(sighting) => {
                let id = if sighting.new_id {
                    "under a new id"
                } else {
                    "under its id"
                };
                if sighting.on_system {
                    write!(f, "wanted connected to this computer already, {id}")
                } else {
                    let signal = sighting
                        .rssi
                        .map_or("signal unknown".to_string(), |r| format!("{r} dBm"));
                    write!(f, "wanted advertising {id}, {signal}")
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gatt::{self, service};

    fn device(id: &str, name: Option<&str>, services: &[u16]) -> ScannedDevice {
        ScannedDevice {
            id: id.to_string(),
            name: name.map(str::to_string),
            rssi: Some(-60),
            services: services.iter().map(|&s| gatt::uuid16(s)).collect(),
        }
    }

    fn remembered(id: &str, name: Option<&str>) -> Target {
        Target::new(Rule::Remembered {
            id: id.into(),
            name: name.map(str::to_string),
        })
    }

    const HR: &[u16] = &[service::HEART_RATE];

    #[tokio::test(start_paused = true)]
    async fn on_the_air_is_what_was_heard_lately_and_has_the_service() {
        let mut air = Air::new(service::FITNESS_MACHINE);
        let both = &[service::CYCLING_POWER, service::FITNESS_MACHINE];
        let start = Instant::now();
        air.heard(
            start,
            &device("meter", Some("Meter"), &[service::CYCLING_POWER]),
        );
        air.heard(start, &device("a", Some(" "), both));
        air.heard(start, &device("b", Some("B"), both));
        let ids = |list: Vec<Heard>| -> Vec<_> {
            let devices = list.into_iter().map(|h| h.device);
            devices.map(|d| (d.id, d.name)).collect()
        };
        let named = |id: &str, name: &str| (id.to_string(), Some(name.to_string()));
        assert_eq!(ids(air.list(start)), [("a".into(), None), named("b", "B")]);
        // The name can come with a later message.
        let later = start + HEARD_FOR;
        air.heard(later, &device("a", Some("A"), both));
        assert_eq!(ids(air.list(later)), [named("a", "A"), named("b", "B")]);
        let after = later + Duration::from_millis(1);
        assert_eq!(ids(air.list(after)), [named("a", "A")]);
    }

    #[test]
    fn a_remembered_device_matches_by_id_then_by_its_exact_name() {
        let target = remembered("ID-1", Some("HRM 1234"));
        assert_eq!(target.matches(&device("id-1", None, &[])), Some(Match::Id));
        // A new id: the exact name, with a fitness service or none
        // advertised.
        assert_eq!(
            target.matches(&device("id-2", Some("HRM 1234"), HR)),
            Some(Match::Name)
        );
        assert_eq!(
            target.matches(&device("id-2", Some("HRM 1234"), &[])),
            Some(Match::Name)
        );
        // Never a part of it, another case, or a device that advertises
        // nothing for riding.
        assert_eq!(target.matches(&device("id-2", Some("HRM 12"), HR)), None);
        assert_eq!(target.matches(&device("id-2", Some("hrm 1234"), HR)), None);
        assert_eq!(
            target.matches(&device("id-2", Some("HRM 1234"), &[0x180F])),
            None
        );
        assert_eq!(target.matches(&device("id-2", None, HR)), None);
        // A name kept as it came, before scans made names fit to be shown.
        let raw = remembered("ID-1", Some("HRM\u{1b} 1234\0"));
        assert_eq!(
            raw.matches(&device("id-2", Some("HRM 1234"), HR)),
            Some(Match::Name)
        );
        // Remembered by id alone: only the id.
        let bare = remembered("ID-1", None);
        assert_eq!(bare.matches(&device("id-2", Some("HRM 1234"), HR)), None);
    }

    #[test]
    fn a_named_device_matches_by_part_of_its_name_until_its_name_is_known() {
        let mut target = Target::new(Rule::Named("hrm".into()));
        assert_eq!(target.matches(&device("hrm", None, &[])), Some(Match::Id));
        assert_eq!(
            target.matches(&device("id-1", Some("My HRM 1234"), HR)),
            Some(Match::Name)
        );
        // Part of a name only on a fitness device.
        assert_eq!(
            target.matches(&device("id-1", Some("My HRM 1234"), &[])),
            None
        );
        // Once connected, its own name and ids: no other device that
        // contains the part.
        target.found("id-1", Some("My HRM 1234"));
        assert_eq!(target.id(), Some("id-1"));
        assert_eq!(target.matches(&device("ID-1", None, &[])), Some(Match::Id));
        assert_eq!(target.matches(&device("id-3", Some("HRM 99"), HR)), None);
        assert_eq!(
            target.matches(&device("id-3", Some("My HRM 1234"), HR)),
            Some(Match::Name)
        );
        // A name already known stays when none is given.
        target.found("id-3", None);
        assert_eq!(target.name(), Some("My HRM 1234"));
        assert_eq!(target.id(), Some("id-3"));
        let private = target.private();
        for word in ["id-1", "id-3", "My HRM 1234", "hrm"] {
            assert!(private.iter().any(|p| p == word), "{word}");
        }
    }

    #[test]
    fn a_known_id_wins_at_once_and_a_new_one_after_the_settle() {
        let target = remembered("id-1", Some("HRM"));
        let start = Instant::now();
        let mut seen = Sightings::new(start);
        seen.saw(&target, &device("other", Some("Phone"), &[]), 0);
        seen.saw(&target, &device("id-2", Some("HRM"), HR), 2);
        assert!(!seen.decided(start));
        assert!(!seen.is_new(start));
        let later = start + NAME_SETTLE;
        assert!(seen.decided(later) && seen.is_new(later));
        let report = seen.report(later);
        assert_eq!(
            report,
            ScanReport {
                ran: NAME_SETTLE,
                seen: 2,
                matched: 1,
                wanted: Some(Sighting {
                    new_id: true,
                    on_system: false,
                    rssi: Some(-60),
                }),
                ambiguous: false,
            }
        );
        // Under its own id as well: that one, at once.
        seen.saw(&target, &device("id-1", Some("HRM"), HR), 1);
        assert!(seen.decided(start) && !seen.is_new(later));
        match seen.verdict(start) {
            Verdict::Known(c) => assert_eq!((c.handle, c.how), (1, Match::Id)),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn two_devices_with_the_wanted_name_are_both_refused() {
        let target = remembered("id-1", Some("HRM"));
        let start = Instant::now();
        let mut seen = Sightings::new(start);
        seen.saw(&target, &device("id-2", Some("HRM"), HR), 2);
        seen.saw(&target, &device("id-3", Some("HRM"), HR), 3);
        assert!(seen.decided(start));
        let report = seen.report(start + NAME_SETTLE);
        assert!(report.ambiguous && report.wanted.is_none());
        assert_eq!(report.matched, 2);
        assert!(matches!(
            seen.verdict(start + NAME_SETTLE),
            Verdict::Ambiguous
        ));
    }

    #[test]
    fn a_device_connected_to_this_computer_counts_without_advertising() {
        let target = remembered("id-1", Some("HRM"));
        let start = Instant::now();
        let mut seen = Sightings::new(start);
        seen.on_system(&target, &device("id-1", Some("HRM"), HR), 1);
        let report = seen.report(start);
        assert_eq!(report.seen, 0);
        assert_eq!(report.wanted.map(|w| w.on_system), Some(true));
        // Seen advertising as well: it is.
        seen.saw(&target, &device("id-1", Some("HRM"), HR), 1);
        assert_eq!(seen.report(start).wanted.map(|w| w.on_system), Some(false));
        assert!(matches!(seen.verdict(start), Verdict::Known(_)));
    }

    #[test]
    fn nothing_seen_is_nothing() {
        let target = remembered("id-1", Some("HRM"));
        let start = Instant::now();
        let mut seen = Sightings::new(start);
        seen.saw(&target, &device("id-9", Some("Speaker"), &[]), 9);
        let end = start + Duration::from_secs(10);
        assert!(!seen.decided(end));
        let report = seen.report(end);
        assert_eq!(report.wanted, None);
        assert!(matches!(seen.verdict(end), Verdict::Nothing));
    }

    #[test]
    fn reports_read_plainly_and_name_nothing() {
        let report = |wanted, ambiguous| {
            ScanReport {
                ran: Duration::from_millis(2_340),
                seen: 14,
                matched: 1,
                wanted,
                ambiguous,
            }
            .to_string()
        };
        assert_eq!(
            report(None, false),
            "2.3 s, 14 devices seen advertising, 1 matching; wanted not seen advertising"
        );
        assert_eq!(
            report(
                Some(Sighting {
                    new_id: true,
                    on_system: false,
                    rssi: Some(-71)
                }),
                false
            ),
            "2.3 s, 14 devices seen advertising, 1 matching; wanted advertising under a new \
             id, -71 dBm"
        );
        assert_eq!(
            report(
                Some(Sighting {
                    new_id: false,
                    on_system: false,
                    rssi: None
                }),
                false
            ),
            "2.3 s, 14 devices seen advertising, 1 matching; wanted advertising under its id, \
             signal unknown"
        );
        assert_eq!(
            report(
                Some(Sighting {
                    new_id: false,
                    on_system: true,
                    rssi: None
                }),
                false
            ),
            "2.3 s, 14 devices seen advertising, 1 matching; wanted connected to this computer \
             already, under its id"
        );
        assert!(report(None, true).ends_with("more than one matches by name: none taken"));
    }
}
