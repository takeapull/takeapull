//! Zwift workout files (`.zwo`): XML with a `<workout_file>` root, header
//! elements and a `<workout>` element holding the steps.
//!
//! Power attributes are a share of FTP written as a fraction (`0.95`) and
//! become percent (95). With a positive `<ftpOverride>`, they are a share of
//! that fixed FTP and become watts. Durations are seconds, rounded to whole
//! seconds; an element of 0 seconds adds no step.
//!
//! | element | steps | role |
//! |---|---|---|
//! | `Warmup` | ramp from `PowerLow` to `PowerHigh` | `warmup` |
//! | `Cooldown` | ramp down between `PowerLow` and `PowerHigh`, in either order | `cooldown` |
//! | `Ramp` | ramp from `PowerLow` to `PowerHigh` | inferred |
//! | `SteadyState` | steady at `Power` | inferred |
//! | `IntervalsT` | `Repeat` passes of an on step (`OnDuration`, `OnPower`) and an off step (`OffDuration`, `OffPower`); `PowerOnLow`/`PowerOnHigh` and `PowerOffLow`/`PowerOffHigh` make them ramps | `work`, `recovery` |
//! | `FreeRide` | free | `test` with `ftptest="1"`, else `work` |
//! | `MaxEffort` | free | `work` |
//!
//! Zwift's own files write a cool-down that ramps down with `PowerLow` as
//! the higher, starting value (`PowerLow="0.75" PowerHigh="0.25"`); other
//! tools write the lower value in `PowerLow`. A cool-down always ramps down,
//! so both read the same. `Warmup` and `Ramp` are read as written:
//! `PowerLow` at the start, `PowerHigh` at the end.
//!
//! `Cadence` sets one cadence, `CadenceLow` and `CadenceHigh` a range; on
//! `IntervalsT`, `Cadence` is for the on steps and `CadenceResting` for the
//! off steps. A cadence of 0 means none.
//!
//! The category comes from `<category>`, `<subcategory>` or a
//! `<tags><tag name=".."/></tags>` entry whose name is a known category.
//! `<sportType>` must be a bike type and `<durationType>`, if present,
//! `time`. Element and attribute names match in any case. Text events and
//! other elements inside a step are skipped.

use quick_xml::events::{BytesStart, Event};
use quick_xml::{Reader, XmlVersion};
use takeapull_core::workout::{
    Category, Origin, Step, StepRole, TargetKind, Workout, WorkoutError,
};

use crate::{ParseError, Size, inferred_role, non_empty, paragraphs, tidy};

/// The most attributes of one element. Each is compared with all before it,
/// and no step has as many as twenty.
const MOST_ATTRIBUTES: usize = 100;

/// Parses the text of a `.zwo` file.
pub fn parse(text: &str) -> Result<Workout, ParseError> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let doc = Document::read(text)?;
    doc.into_workout()
}

/// The tag that marks a workout of the open library as a benchmark: plain,
/// steady to pace, meant to be repeated at the same power.
pub const BENCHMARK_TAG: &str = "benchmark";

/// The names of the `<tags>` of a `.zwo` file, as written, in their order.
pub fn tags(text: &str) -> Result<Vec<String>, ParseError> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    Ok(Document::read(text)?.tags)
}

/// An element with its name as written, the line it starts on and its
/// attributes with lower-case keys.
#[derive(Debug)]
struct Element {
    name: String,
    line: u32,
    attrs: Vec<(String, String)>,
}

/// A header element's text and the line it starts on.
#[derive(Debug, Default)]
struct Field {
    text: String,
    line: u32,
}

#[derive(Debug, Default)]
struct Document {
    saw_root: bool,
    saw_workout: bool,
    name: Option<Field>,
    description: Option<Field>,
    category: Option<Field>,
    subcategory: Option<Field>,
    sport_type: Option<Field>,
    duration_type: Option<Field>,
    ftp_override: Option<Field>,
    tags: Vec<String>,
    steps: Vec<Element>,
}

impl Document {
    fn read(text: &str) -> Result<Self, ParseError> {
        let lines = LineIndex::new(text);
        let mut reader = Reader::from_str(text);
        let mut doc = Self::default();
        // Lower-case names of the open elements, outermost first, with the
        // line each starts on.
        let mut open: Vec<(String, u32)> = Vec::new();
        let mut content = String::new();

        loop {
            let before = usize::try_from(reader.buffer_position()).unwrap_or(usize::MAX);
            let event = reader.read_event().map_err(|e| {
                let at = usize::try_from(reader.error_position()).unwrap_or(usize::MAX);
                ParseError::line(lines.line(at), format!("not well-formed XML: {e}"))
            })?;
            // The line of a tag. Not looked for otherwise: the next tag may be far.
            let line = || {
                let next = text.get(before..).and_then(|rest| rest.find('<'));
                lines.line(before + next.unwrap_or_default())
            };
            match event {
                Event::Start(e) => {
                    let line = line();
                    let element = element(&e, line)?;
                    doc.open(&open, element)?;
                    open.push((e.name().as_ref().to_ascii_lowercase(), line));
                    content.clear();
                }
                Event::Empty(e) => doc.open(&open, element(&e, line())?)?,
                Event::End(_) => {
                    if let Some((name, line)) = open.pop() {
                        doc.close(&open, &name, line, &content);
                    }
                    content.clear();
                }
                Event::Text(e) => content.push_str(&e.xml10_content()),
                Event::CData(e) => content.push_str(&e.xml10_content()),
                Event::GeneralRef(e) => {
                    let name = e.xml10_content();
                    match e.resolve_char_ref() {
                        Ok(Some(c)) => content.push(c),
                        _ => match quick_xml::escape::resolve_predefined_entity(&name) {
                            Some(s) => content.push_str(s),
                            None => {
                                content.push('&');
                                content.push_str(&name);
                                content.push(';');
                            }
                        },
                    }
                }
                Event::Eof => break,
                _ => {}
            }
        }
        if let Some((name, line)) = open.last() {
            return Err(ParseError::line(
                *line,
                format!("<{name}> is not closed before the end of the file"),
            ));
        }
        if !doc.saw_root {
            return Err(ParseError::file("no <workout_file> element"));
        }
        Ok(doc)
    }

    /// An element opens, as a start tag or an empty element.
    fn open(&mut self, open: &[(String, u32)], element: Element) -> Result<(), ParseError> {
        let name = element.name.to_ascii_lowercase();
        // One more than the longest path below, however deep the element is.
        let parents: Vec<&str> = open.iter().take(3).map(|(n, _)| n.as_str()).collect();
        match parents[..] {
            [] if name == "workout_file" => self.saw_root = true,
            [] => {
                return Err(ParseError::element(
                    &element.name,
                    element.line,
                    "not a .zwo file: the root element must be <workout_file>",
                ));
            }
            ["workout_file"] if name == "workout" => self.saw_workout = true,
            ["workout_file", "tags"] if name == "tag" => {
                if let Some(tag) = attr(&element.attrs, "name").and_then(non_empty) {
                    self.tags.push(tag);
                }
            }
            ["workout_file", "workout"] => match name.as_str() {
                "textevent" | "textnotification" => {}
                _ => self.steps.push(element),
            },
            _ => {}
        }
        Ok(())
    }

    /// An element closes after `content` as its text.
    fn close(&mut self, open: &[(String, u32)], name: &str, line: u32, content: &str) {
        if !matches!(open, [(root, _)] if root == "workout_file") {
            return;
        }
        let slot = match name {
            "name" => &mut self.name,
            "description" => &mut self.description,
            "category" => &mut self.category,
            "subcategory" => &mut self.subcategory,
            "sporttype" => &mut self.sport_type,
            "durationtype" => &mut self.duration_type,
            "ftpoverride" => &mut self.ftp_override,
            _ => return,
        };
        *slot = Some(Field {
            text: content.trim().to_owned(),
            line,
        });
    }

    fn into_workout(self) -> Result<Workout, ParseError> {
        if let Some(sport) = &self.sport_type {
            let lower = sport.text.to_ascii_lowercase();
            if !["bike", "ride", "cycling"].contains(&lower.as_str()) {
                return Err(ParseError::element(
                    "sportType",
                    sport.line,
                    format!(
                        "sport `{}` is not supported; only bike workouts are",
                        sport.text
                    ),
                ));
            }
        }
        if let Some(kind) = &self.duration_type
            && !kind.text.eq_ignore_ascii_case("time")
        {
            return Err(ParseError::element(
                "durationType",
                kind.line,
                format!(
                    "duration type `{}` is not supported; only time is",
                    kind.text
                ),
            ));
        }
        let unit = match &self.ftp_override {
            None => PowerUnit::ShareOfFtp,
            Some(f) => match f.text.parse::<f64>() {
                Ok(w) if w.is_finite() && w > 0.0 => PowerUnit::ShareOf(w),
                _ => {
                    return Err(ParseError::element(
                        "ftpOverride",
                        f.line,
                        format!("`{}` is not a positive number of watts", f.text),
                    ));
                }
            },
        };
        if !self.saw_workout {
            return Err(ParseError::file("no <workout> element"));
        }

        let mut workout = Workout::new(Origin::ImportedZwo);
        workout.name = self.name.and_then(|f| non_empty(&f.text));
        workout.description = self.description.and_then(|f| paragraphs(&f.text));
        workout.category = [&self.category, &self.subcategory]
            .into_iter()
            .flatten()
            .map(|f| f.text.as_str())
            .chain(self.tags.iter().map(String::as_str))
            .find_map(category);

        // The element each step came from, for error messages.
        let mut sources: Vec<&Element> = Vec::new();
        let mut size = Size::default();
        for element in &self.steps {
            let before = workout.steps.len();
            Attrs { element, unit }.add_steps(&mut workout, &mut size)?;
            sources.extend(std::iter::repeat_n(element, workout.steps.len() - before));
        }

        workout.validate().map_err(|e| match e {
            WorkoutError::Empty => ParseError::file("the workout has no steps"),
            WorkoutError::InvalidStep { index, problem } => {
                let source = sources[index];
                ParseError::element(&source.name, source.line, problem)
            }
        })?;
        Ok(workout)
    }
}

fn element(e: &BytesStart<'_>, line: u32) -> Result<Element, ParseError> {
    let name = e.name().as_ref().to_owned();
    let mut attrs = Vec::new();
    for attr in e.attributes() {
        if attrs.len() == MOST_ATTRIBUTES {
            let message = format!("more than {MOST_ATTRIBUTES} attributes");
            return Err(ParseError::element(&name, line, message));
        }
        let attr = attr.map_err(|err| {
            ParseError::element(&name, line, format!("malformed attribute: {err}"))
        })?;
        let value = attr
            .normalized_value(XmlVersion::default())
            .map_err(|err| {
                ParseError::element(&name, line, format!("malformed attribute value: {err}"))
            })?;
        attrs.push((attr.key.as_ref().to_ascii_lowercase(), value.into_owned()));
    }
    Ok(Element { name, line, attrs })
}

fn attr<'a>(attrs: &'a [(String, String)], key: &str) -> Option<&'a str> {
    attrs
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(key))
        .map(|(_, v)| v.as_str())
}

/// The category a label names, if any: "Sweet Spot", "sweet_spot" and
/// "SweetSpot" all match `sweet_spot`.
fn category(label: &str) -> Option<Category> {
    let key: String = label
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect();
    Some(match key.as_str() {
        "recovery" | "activerecovery" => Category::Recovery,
        "endurance" => Category::Endurance,
        "tempo" => Category::Tempo,
        "sweetspot" => Category::SweetSpot,
        "threshold" => Category::Threshold,
        "vo2max" | "vo2" => Category::Vo2max,
        "anaerobic" => Category::Anaerobic,
        "sprint" | "sprints" => Category::Sprint,
        "mixed" => Category::Mixed,
        "ramptest" | "testramp" => Category::TestRamp,
        "20mintest" | "20minutetest" | "test20min" => Category::Test20min,
        "freeride" => Category::FreeRide,
        _ => return None,
    })
}

#[derive(Debug, Clone, Copy)]
enum PowerUnit {
    /// Share of the rider's FTP: becomes percent.
    ShareOfFtp,
    /// Share of a fixed FTP in watts: becomes watts.
    ShareOf(f64),
}

impl PowerUnit {
    fn kind(self) -> TargetKind {
        match self {
            Self::ShareOfFtp => TargetKind::PctFtp,
            Self::ShareOf(_) => TargetKind::Watts,
        }
    }

    fn convert(self, fraction: f64) -> f64 {
        match self {
            Self::ShareOfFtp => tidy(fraction * 100.0),
            Self::ShareOf(ftp) => tidy(fraction * ftp),
        }
    }
}

/// Reads the attributes of one step element.
struct Attrs<'a> {
    element: &'a Element,
    unit: PowerUnit,
}

impl Attrs<'_> {
    fn error(&self, message: impl Into<String>) -> ParseError {
        ParseError::element(&self.element.name, self.element.line, message)
    }

    fn get(&self, key: &str) -> Option<&str> {
        attr(&self.element.attrs, key).map(str::trim)
    }

    fn number(&self, key: &str) -> Result<Option<f64>, ParseError> {
        let Some(text) = self.get(key) else {
            return Ok(None);
        };
        match text.parse::<f64>() {
            Ok(v) if v.is_finite() => Ok(Some(v)),
            _ => Err(self.error(format!("{key}: `{text}` is not a number"))),
        }
    }

    fn non_negative(&self, key: &str) -> Result<Option<f64>, ParseError> {
        match self.number(key)? {
            Some(v) if v < 0.0 => Err(self.error(format!("{key}: must not be negative"))),
            v => Ok(v),
        }
    }

    /// Whole seconds; `None` when the attribute is missing.
    fn seconds(&self, key: &str) -> Result<Option<u32>, ParseError> {
        Ok(self
            .non_negative(key)?
            .map(|v| v.round().min(f64::from(u32::MAX)) as u32))
    }

    fn required_seconds(&self, key: &str) -> Result<u32, ParseError> {
        self.seconds(key)?
            .ok_or_else(|| self.error(format!("missing attribute {key}")))
    }

    fn power(&self, key: &str) -> Result<Option<f64>, ParseError> {
        Ok(self.number(key)?.map(|v| self.unit.convert(v)))
    }

    /// A target from one attribute, or a start and end from two.
    fn target(&self, single: &str, low: &str, high: &str) -> Result<(f64, f64), ParseError> {
        if let Some(v) = self.power(single)? {
            return Ok((v, v));
        }
        match (self.power(low)?, self.power(high)?) {
            (Some(a), Some(b)) => Ok((a, b)),
            (Some(v), None) | (None, Some(v)) => Ok((v, v)),
            (None, None) => {
                Err(self.error(format!("missing attribute {single}, or {low} and {high}")))
            }
        }
    }

    fn rpm(&self, key: &str) -> Result<Option<u32>, ParseError> {
        Ok(self
            .non_negative(key)?
            .map(|v| v.round().min(f64::from(u32::MAX)) as u32)
            .filter(|&v| v > 0))
    }

    /// `Cadence`, or `CadenceLow` and `CadenceHigh`.
    fn cadence(&self) -> Result<Option<(u32, u32)>, ParseError> {
        if let Some(c) = self.rpm("Cadence")? {
            return Ok(Some((c, c)));
        }
        Ok(match (self.rpm("CadenceLow")?, self.rpm("CadenceHigh")?) {
            (Some(a), Some(b)) => Some((a.min(b), a.max(b))),
            (Some(v), None) | (None, Some(v)) => Some((v, v)),
            (None, None) => None,
        })
    }

    /// Adds the steps of the element, unless they are too many for `size`.
    fn add_steps(&self, workout: &mut Workout, size: &mut Size) -> Result<(), ParseError> {
        let mut push = |step: Step| -> Result<(), ParseError> {
            size.add(1, std::slice::from_ref(&step))
                .map_err(|why| self.error(why))?;
            workout.push(step);
            Ok(())
        };
        let kind = self.unit.kind();
        let cadence = self.cadence()?;
        let with_cadence = |step: Step, cadence: Option<(u32, u32)>| match cadence {
            Some((low, high)) => step.with_cadence(low, high),
            None => step,
        };
        match self.element.name.to_ascii_lowercase().as_str() {
            name @ ("warmup" | "cooldown" | "ramp") => {
                let duration = self.required_seconds("Duration")?;
                let (low, high) = self.target("Power", "PowerLow", "PowerHigh")?;
                let (role, start, end) = match name {
                    "warmup" => (StepRole::Warmup, low, high),
                    "cooldown" => (StepRole::Cooldown, low.max(high), low.min(high)),
                    _ => (inferred_role(kind, low, high), low, high),
                };
                if duration > 0 {
                    push(with_cadence(
                        sloped(role, duration, kind, start, end),
                        cadence,
                    ))?;
                }
            }
            "steadystate" => {
                let duration = self.required_seconds("Duration")?;
                let (low, high) = self.target("Power", "PowerLow", "PowerHigh")?;
                let power = tidy((low + high) / 2.0);
                if duration > 0 {
                    let role = inferred_role(kind, power, power);
                    let step = Step::steady(role, duration, kind, power);
                    push(with_cadence(step, cadence))?;
                }
            }
            "intervalst" => {
                let repeat = self.repeat()?;
                let on_duration = self.required_seconds("OnDuration")?;
                let off_duration = self.seconds("OffDuration")?.unwrap_or(0);
                let mut pattern = Vec::with_capacity(2);
                if on_duration > 0 {
                    let (start, end) = self.target("OnPower", "PowerOnLow", "PowerOnHigh")?;
                    let step = sloped(StepRole::Work, on_duration, kind, start, end);
                    pattern.push(with_cadence(step, cadence));
                }
                if off_duration > 0 {
                    let (start, end) = self.target("OffPower", "PowerOffLow", "PowerOffHigh")?;
                    let step = sloped(StepRole::Recovery, off_duration, kind, start, end);
                    let resting = self.rpm("CadenceResting")?.map(|c| (c, c));
                    pattern.push(with_cadence(step, resting));
                }
                size.add(repeat, &pattern).map_err(|why| self.error(why))?;
                workout.push_repeat(repeat, &pattern);
            }
            "freeride" => {
                let duration = self.required_seconds("Duration")?;
                let test = self.number("ftptest")?.is_some_and(|v| v != 0.0);
                let role = if test { StepRole::Test } else { StepRole::Work };
                if duration > 0 {
                    push(with_cadence(Step::free(role, duration), cadence))?;
                }
            }
            "maxeffort" => {
                let duration = self.required_seconds("Duration")?;
                if duration > 0 {
                    push(with_cadence(Step::free(StepRole::Work, duration), cadence))?;
                }
            }
            _ => {
                return Err(self.error(
                    "unsupported step; expected Warmup, Cooldown, SteadyState, IntervalsT, \
                     Ramp, FreeRide or MaxEffort",
                ));
            }
        }
        Ok(())
    }

    /// `Repeat`, a whole number; 1 when missing.
    fn repeat(&self) -> Result<u32, ParseError> {
        match self.non_negative("Repeat")? {
            None => Ok(1),
            Some(v) if v.fract() == 0.0 && v <= f64::from(u32::MAX) => Ok(v as u32),
            Some(_) => Err(self.error("Repeat: must be a whole number")),
        }
    }
}

/// A ramp, or a steady step when start and end are equal.
fn sloped(role: StepRole, duration_s: u32, kind: TargetKind, start: f64, end: f64) -> Step {
    if start == end {
        Step::steady(role, duration_s, kind, start)
    } else {
        Step::ramp(role, duration_s, kind, start, end)
    }
}

/// Byte offset to line number.
struct LineIndex {
    starts: Vec<usize>,
}

impl LineIndex {
    fn new(text: &str) -> Self {
        let starts = std::iter::once(0)
            .chain(text.match_indices('\n').map(|(i, _)| i + 1))
            .collect();
        Self { starts }
    }

    /// Line of a byte offset, from 1.
    fn line(&self, offset: usize) -> u32 {
        u32::try_from(self.starts.partition_point(|&s| s <= offset)).unwrap_or(u32::MAX)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Location;
    use takeapull_core::workout::StepKind;

    fn zwo(steps: &str) -> String {
        format!("<workout_file><name>t</name><workout>{steps}</workout></workout_file>")
    }

    fn one(steps: &str) -> Step {
        let w = parse(&zwo(steps)).unwrap();
        assert_eq!(w.steps.len(), 1, "{:?}", w.steps);
        w.steps.into_iter().next().unwrap()
    }

    fn err(text: &str) -> ParseError {
        parse(text).expect_err("parse should fail")
    }

    #[test]
    fn cooldown_ramps_down_in_either_order() {
        let zwift = one(r#"<Cooldown Duration="600" PowerLow="0.75" PowerHigh="0.25"/>"#);
        let literal = one(r#"<Cooldown Duration="600" PowerLow="0.25" PowerHigh="0.75"/>"#);
        assert_eq!(zwift, literal);
        assert_eq!(zwift.kind, StepKind::Ramp);
        assert_eq!(zwift.role, StepRole::Cooldown);
        assert_eq!(
            (zwift.target_start, zwift.target_end),
            (Some(75.0), Some(25.0))
        );
    }

    #[test]
    fn warmup_and_ramp_read_as_written() {
        let up = one(r#"<Warmup Duration="300" PowerLow="0.4" PowerHigh="0.7"/>"#);
        assert_eq!((up.target_start, up.target_end), (Some(40.0), Some(70.0)));
        assert_eq!(up.role, StepRole::Warmup);
        let down = one(r#"<Ramp Duration="300" PowerLow="1.2" PowerHigh="0.55"/>"#);
        assert_eq!(
            (down.target_start, down.target_end),
            (Some(120.0), Some(55.0))
        );
        assert_eq!(down.role, StepRole::Work);
        let flat = one(r#"<Ramp Duration="300" PowerLow="0.5" PowerHigh="0.5"/>"#);
        assert_eq!(flat.kind, StepKind::Steady);
        assert_eq!(flat.role, StepRole::Recovery);
    }

    #[test]
    fn intervals_expand_with_cadence() {
        let w = parse(&zwo(
            r#"<IntervalsT Repeat="2" OnDuration="30" OffDuration="30.4" OnPower="1.2"
                 OffPower="0.5" Cadence="100" CadenceResting="85"/>
               <IntervalsT Repeat="2" OnDuration="60" OffDuration="0" PowerOnLow="0.9" PowerOnHigh="1.1"/>"#,
        ))
        .unwrap();
        let steps: Vec<_> = w
            .steps
            .iter()
            .map(|s| {
                (
                    s.kind,
                    s.role,
                    s.duration_s,
                    s.target_start.unwrap(),
                    s.cadence_low,
                    s.block_id,
                    s.repeat_index,
                )
            })
            .collect();
        use StepKind::*;
        use StepRole::*;
        assert_eq!(
            steps,
            [
                (Steady, Work, 30, 120.0, Some(100), Some(0), Some(0)),
                (Steady, Recovery, 30, 50.0, Some(85), Some(0), Some(0)),
                (Steady, Work, 30, 120.0, Some(100), Some(0), Some(1)),
                (Steady, Recovery, 30, 50.0, Some(85), Some(0), Some(1)),
                (Ramp, Work, 60, 90.0, None, Some(1), Some(0)),
                (Ramp, Work, 60, 90.0, None, Some(1), Some(1)),
            ]
        );
        assert_eq!(w.steps[4].target_end, Some(110.0));
    }

    #[test]
    fn free_ride_max_effort_and_cadence_range() {
        let w = parse(&zwo(
            r#"<FreeRide Duration="1200" ftptest="1"/><Freeride Duration="60" FlatRoad="1"/>
               <MaxEffort Duration="20"/>
               <SteadyState Duration="60" Power="0.6" CadenceLow="95" CadenceHigh="85"/>
               <SteadyState Duration="60" Power="0.6" Cadence="0"/>"#,
        ))
        .unwrap();
        let s = &w.steps;
        assert_eq!(
            (s[0].kind, s[0].role, s[0].target_kind),
            (StepKind::Free, StepRole::Test, TargetKind::None)
        );
        assert_eq!((s[1].kind, s[1].role), (StepKind::Free, StepRole::Work));
        assert_eq!((s[2].kind, s[2].duration_s), (StepKind::Free, 20));
        assert_eq!((s[3].cadence_low, s[3].cadence_high), (Some(85), Some(95)));
        assert_eq!(s[4].cadence_low, None);
    }

    #[test]
    fn header_fields_and_category() {
        let text = r#"<?xml version="1.0" encoding="UTF-8"?>
<workout_file>
  <author>someone</author>
  <name>Over &amp; under &#8211; 2</name>
  <description><![CDATA[Hard <b>work</b>]]></description>
  <sportType>Bike</sportType>
  <tags><tag name="INTERVALS"/><tag name="Sweet Spot"/></tags>
  <workout>
    <SteadyState Duration="60" Power="0.9">
      <textevent timeoffset="10" message="Private words that must not be stored"/>
    </SteadyState>
    <textevent timeoffset="10" message="More words"/>
  </workout>
</workout_file>"#;
        let w = parse(text).unwrap();
        assert_eq!(w.name.as_deref(), Some("Over & under \u{2013} 2"));
        assert_eq!(w.description.as_deref(), Some("Hard <b>work</b>"));
        assert_eq!(w.category, Some(Category::SweetSpot));
        assert_eq!(tags(text).unwrap(), ["INTERVALS", "Sweet Spot"]);
        assert_eq!(w.origin, Origin::ImportedZwo);
        assert_eq!(w.steps.len(), 1);
        assert!(!format!("{w:?}").contains("words"));

        let with_category = text.replace("<author>", "<category>Threshold</category><author>");
        assert_eq!(
            parse(&with_category).unwrap().category,
            Some(Category::Threshold)
        );
        assert_eq!(category("VO2 Max"), Some(Category::Vo2max));
        assert_eq!(category("Intervals"), None);
    }

    #[test]
    fn ftp_override_gives_watts() {
        let text = r#"<workout_file><ftpOverride>200</ftpOverride><workout>
            <SteadyState Duration="60" Power="1.1"/></workout></workout_file>"#;
        let s = &parse(text).unwrap().steps[0];
        assert_eq!(
            (s.target_kind, s.target_start),
            (TargetKind::Watts, Some(220.0))
        );
    }

    #[test]
    fn a_workout_has_a_day_and_twenty_thousand_steps_at_most() {
        let intervals = |repeat: u32, each_s: u32| {
            format!(
                r#"<IntervalsT Repeat="{repeat}" OnDuration="{each_s}" OnPower="1"
                     OffDuration="{each_s}" OffPower="0.5"/>"#
            )
        };
        let day = intervals(720, 60);
        assert_eq!(parse(&zwo(&day)).unwrap().duration_s(), crate::LONGEST_S);
        let e = err(&zwo(&format!(
            r#"{day}<SteadyState Duration="1" Power="1"/>"#
        )));
        let too_long = "the workout gets longer than 24 hours";
        assert_eq!(e.to_string(), format!("line 2, <SteadyState>: {too_long}"));
        for (repeat, each_s) in [(721, 60), (u32::MAX, u32::MAX)] {
            assert_eq!(err(&zwo(&intervals(repeat, each_s))).message, too_long);
        }

        let most = intervals(crate::MOST_STEPS / 2, 1);
        let read = parse(&zwo(&most)).unwrap();
        assert_eq!(read.steps.len(), crate::MOST_STEPS as usize);
        for more in [
            format!(r#"{most}<FreeRide Duration="1"/>"#),
            intervals(crate::MOST_STEPS / 2 + 1, 1),
        ] {
            let e = err(&zwo(&more));
            assert_eq!(e.message, "the workout gets more than 20000 steps");
        }
        // Repeats of nothing are nothing.
        let e = err(&zwo(&intervals(u32::MAX, 0)));
        assert_eq!(e.to_string(), "file: the workout has no steps");
    }

    #[test]
    fn neither_depth_nor_attributes_nor_references_take_long() {
        let step = r#"<SteadyState Duration="60" Power="1"/>"#;
        let deep = 100_000;
        let (open, close) = ("<a>".repeat(deep), "</a>".repeat(deep));
        let step_in_it = format!("{step}<b>{open}{step}{close}</b>");
        let e = err(&zwo(&step_in_it));
        assert!(e.to_string().starts_with("line 1, <b>: unsupported step"));
        let text = zwo(step).replace("t</name>", &format!("t</name><b>{open}{close}</b>"));
        assert_eq!(parse(&text).unwrap().steps.len(), 1);

        let named = |count: usize| (0..count).map(|i| format!(" a{i}=''")).collect::<String>();
        let with = |own: String| zwo(&step.replace("/>", &format!("{own}/>")));
        assert!(parse(&with(named(MOST_ATTRIBUTES - 2))).is_ok());
        let e = err(&with(named(MOST_ATTRIBUTES - 1)));
        assert_eq!(
            e.to_string(),
            "line 1, <SteadyState>: more than 100 attributes"
        );

        let name = "&amp;".repeat(200_000);
        let read = parse(&zwo(step).replace("t</name>", &format!("{name}</name>"))).unwrap();
        assert_eq!(read.name.unwrap().len(), 200_000);
    }

    #[test]
    fn what_a_file_says_holds_no_control_characters() {
        let step = "<SteadyState Duration='60' Power='1'/>";
        let name = "<name>\u{1b}[31mRed\u{202e}</name><description>One\u{7}\ntwo</description>";
        let read = parse(&zwo(step).replace("<name>t</name>", name)).unwrap();
        assert_eq!(read.name.as_deref(), Some("[31mRed"));
        assert_eq!(read.description.as_deref(), Some("One\ntwo"));

        let long = "9".repeat(1_000);
        let e = err(&zwo(&format!(
            "<SteadyState Duration='\u{1b}[2J{long}' Power='1'/>"
        )));
        assert!(e.message.starts_with("Duration: `[2J999"), "{e}");
        assert_eq!(e.message.len(), 300);
    }

    #[test]
    fn errors_name_element_and_line() {
        let e = err(
            "<workout_file>\n<workout>\n<SteadyState Duration=\"60\"/>\n</workout></workout_file>",
        );
        assert_eq!(
            e.location,
            Location::Element {
                name: "SteadyState".into(),
                line: 3
            }
        );
        assert_eq!(
            e.to_string(),
            "line 3, <SteadyState>: missing attribute Power, or PowerLow and PowerHigh"
        );

        let e = err(&zwo(
            "\n\n<Warmup Duration=\"ten\" PowerLow=\"0.5\" PowerHigh=\"0.7\"/>",
        ));
        assert_eq!(
            e.to_string(),
            "line 3, <Warmup>: Duration: `ten` is not a number"
        );

        let e = err(&zwo("<SolidState Duration=\"60\" Power=\"0.5\"/>"));
        assert!(
            e.to_string()
                .starts_with("line 1, <SolidState>: unsupported step")
        );

        let e = err(&zwo("<SteadyState Duration=\"60\" Power=\"-0.5\"/>"));
        assert_eq!(e.to_string(), "line 1, <SteadyState>: target is negative");

        let e = err(&zwo(
            "<IntervalsT Repeat=\"2.5\" OnDuration=\"60\" OnPower=\"1\"/>",
        ));
        assert_eq!(
            e.to_string(),
            "line 1, <IntervalsT>: Repeat: must be a whole number"
        );

        let e = err(&zwo(""));
        assert_eq!(e.to_string(), "file: the workout has no steps");

        let e = err("<workout_file><name>x</name></workout_file>");
        assert_eq!(e.to_string(), "file: no <workout> element");

        let e = err("<plan>\n</plan>");
        assert_eq!(
            e.location,
            Location::Element {
                name: "plan".into(),
                line: 1
            }
        );

        let e = err(
            "<workout_file>\n<workout>\n<SteadyState Duration=\"60\" Power=\"0.5\">\n</workout>",
        );
        assert!(matches!(e.location, Location::Line(4)), "{e}");
        assert!(e.message.starts_with("not well-formed XML"), "{e}");

        let e = err("<workout_file><sportType>run</sportType><workout/></workout_file>");
        assert_eq!(
            e.to_string(),
            "line 1, <sportType>: sport `run` is not supported; only bike workouts are"
        );

        let e = err("<workout_file><durationType>distance</durationType><workout/></workout_file>");
        assert!(
            e.to_string()
                .contains("duration type `distance` is not supported")
        );

        let e = err("");
        assert_eq!(e.to_string(), "file: no <workout_file> element");

        let e = err("<workout_file>\n<workout>\n<SteadyState Duration=\"60\" Power=\"0.5\"/>\n");
        assert_eq!(
            e.to_string(),
            "line 2: <workout> is not closed before the end of the file"
        );
    }
}
