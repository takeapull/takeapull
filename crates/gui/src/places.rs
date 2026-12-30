//! What `ui/layout.slint` and `ui/tokens.slint` say, for the lines that are worked out here, and the way from pixels of
//! the design to those of the window.
use crate::{
    chart::Ruler,
    crest::CrestLook,
    graph::{BlockLook, Look},
    ink,
    path::Path,
    rider::View,
    screen::Sensors,
    steps::Pen,
    target::Rule,
    ui,
    wire::Ways,
};
use glam::{Vec2, vec2};
use slint::ComponentHandle;
use takeapull_core::metrics::SETTLE_S;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Box {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Box {
    /// From pixels of the window to those of the design.
    pub fn read(own: ui::Box, px: f32) -> Self {
        Self {
            x: own.x / px,
            y: own.y / px,
            width: own.width / px,
            height: own.height / px,
        }
    }
}

/// The line of the last readings of a sensor.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Trace {
    pub area: Box,
    pub columns: usize,
    /// Seconds of a column.
    pub seconds: usize,
    /// What the sensor says more at the top than at the bottom.
    pub span: f32,
}

/// Everything in pixels of the design and in seconds.
#[derive(Clone, Debug)]
pub struct Places {
    /// The width and the height of the design.
    pub size: Vec2,
    pub axle: Vec2,
    /// How much lower the machine stands on the settings.
    pub lower: f32,
    pub metre: f32,
    /// How far the camera is from the side of the rider to his front, and up, in radians.
    pub turn: f32,
    pub rise: f32,
    /// Where the sensors are as long as there is no rider.
    pub sensors: Sensors,

    pub ways: Ways,
    /// From where on the wire from the arm band stands still.
    pub heart_still: f32,
    pub off_most: f32,
    pub off_percent: f32,
    /// In per cent.
    pub off_target: Rule,

    /// Where the figure of the power begins and stands, its size, and how thick its outline is when it is hollow.
    pub power: Vec2,
    pub power_size: f32,
    pub hollow: f32,

    pub next_form: Box,
    /// The sign of a ramp, beside its name.
    pub lean: Box,
    pub cadence_trace: Trace,
    pub heart_trace: Trace,
    pub workout: Box,
    /// How far before "now" the end of the ridden line begins at least, and of what distance that is a multiple.
    pub end_before: f32,
    pub end_every: f32,
    pub workout_percent: f32,
    /// The lengths of the ticks.
    pub ticks: [f32; 3],
    pub ruler: Ruler,
    /// How near the tick of "now" may come to one of a minute without that one going.
    pub tick_clear: f32,
    /// Which share of its height the workout has on the ride where it stands over keys.
    pub over_keys: f32,
    /// Where a line ends over the keys that would stand on the ruler.
    pub lowest: f32,

    pub look: Look,
    /// How the workout is drawn on the ride and in the summary: what has been ridden over blocks.
    pub ride: Look,
    pub blocks: BlockLook,
    pub crest: CrestLook,
    /// How wires and traces are drawn.
    pub thin: Pen,
    pub tick_weight: f32,
    pub moat: f32,
    /// How wide the ring of "now" is.
    pub now: f32,
    /// A dash and the space after it, and a dash of a wire on which nothing comes.
    pub dash: [f32; 2],
    pub long_dash: f32,
    /// How far a dot runs along its wire in a second. Without motion it is nothing. And so many seconds later than the one
    /// before each wire has its dots.
    pub dot_speed: f32,
    pub dot_apart: f64,
    pub step: f64,
    /// Seconds before the next step at which its plate comes, and after the beginning at which the hint goes.
    pub plate_before: u32,
    /// Seconds after which a window that is closed says what it still waits for.
    pub letting_go_after: f64,
    pub hint: usize,
    /// How long the name of the workout may be on a pause, in sizes of its font.
    pub name_most: f32,
    /// The words of a silent sensor may be so long without the space in them, in sizes of them.
    pub silent_most: f32,
    /// Seconds of the move from the first screen into the ride.
    pub leave: f64,
}

impl Places {
    pub fn read(ui: &ui::App) -> Self {
        let (layout, tokens) = (ui.global::<ui::Layout>(), ui.global::<ui::Tokens>());
        let px = tokens.get_px();
        let place = |own: ui::Place| vec2(own.x, own.y) / px;
        let area = |own: ui::Box| Box::read(own, px);
        let trace = |trace: ui::Trace| Trace {
            area: area(trace.r#box),
            columns: trace.columns.max(1) as usize,
            seconds: (trace.column / 1000).max(1) as usize,
            span: trace.span,
        };
        let seconds = |own: i64| own as f64 / 1000.;
        let shelf = (layout.get_keys() - layout.get_lowest_over()) / px;
        let workout = area(layout.get_workout());
        // of the highest target
        let top = workout.y + layout.get_workout_head() / px;
        let look = Look {
            pen: Pen {
                weight: tokens.get_line() / px,
                corner: tokens.get_corner() / px,
            },
            column: tokens.get_column(),
            stand: 1.,
            over: layout.get_workout_over() / px,
            head: 0.,
            free: tokens.get_line() / px / 2.,
        };
        Self {
            size: vec2(layout.get_width(), layout.get_height()) / px,
            axle: place(layout.get_axle()),
            lower: ui.global::<ui::SettingsLayout>().get_lower() / px,
            metre: layout.get_metre() / px,
            turn: layout.get_rider_turn().to_radians(),
            rise: layout.get_rider_rise().to_radians(),
            sensors: Sensors {
                flywheel: place(layout.get_flywheel()),
                crank: place(layout.get_crank()),
                band: place(layout.get_band()),
            },
            ways: Ways {
                left: layout.get_wire_left() / px,
                right: layout.get_wire_right() / px,
                power_level: layout.get_power_level() / px,
                band_level: layout.get_band_level() / px,
                floor: layout.get_floor() / px,
                power_shaft: layout.get_power_shaft() / px,
                heart_shaft: layout.get_heart_shaft() / px,
                band_play: layout.get_band_play() / px,
                joint: layout.get_joint() / px,
                bend: tokens.get_bend() / px,
                ring: (tokens.get_ring() / 2. + tokens.get_moat()) / px,
            },
            heart_still: layout.get_heart_still() / px,
            off_most: layout.get_off_most() / px,
            off_percent: layout.get_off_percent() / px,
            off_target: Rule {
                off: tokens.get_off_target(),
                off_after: seconds(tokens.get_off_target_after()),
                on: tokens.get_on_target(),
                on_after: seconds(tokens.get_on_target_after()),
                settles: f64::from(SETTLE_S),
            },
            power: vec2(layout.get_power().x, layout.get_power().y) / px,
            power_size: layout.get_power().size / px,
            hollow: tokens.get_hollow() / px,
            next_form: area(layout.get_next_form()),
            lean: area(layout.get_lean()),
            cadence_trace: trace(layout.get_cadence_trace()),
            heart_trace: trace(layout.get_heart_trace()),
            workout,
            end_before: layout.get_end_before() / px,
            end_every: layout.get_end_every() / px,
            workout_percent: layout.get_workout_percent() / px,
            ticks: [
                layout.get_tick() / px,
                layout.get_tick_longer() / px,
                layout.get_tick_longest() / px,
            ],
            ruler: Ruler {
                gap: layout.get_minute_gap() / px,
                tick: layout.get_minute_tick() / px,
                weight: tokens.get_tick() / px,
                least: layout.get_tick_least() / px,
                size: tokens.get_note() / px,
                base: layout.get_minutes() / px,
                apart: layout.get_minutes_apart() / px,
                room: layout.get_minutes_room() / px,
            },
            tick_clear: layout.get_tick_clear() / px,
            over_keys: (shelf - top) / (workout.y + workout.height - top),
            lowest: shelf - tokens.get_line() / px / 2.,
            look,
            ride: Look {
                head: layout.get_workout_head() / px,
                free: 0.,
                ..look
            },
            blocks: BlockLook {
                gap: tokens.get_block_gap() / px,
                least: tokens.get_block_least() / px,
                low: tokens.get_block_least() / px,
                corner: tokens.get_block_corner() / px,
            },
            crest: CrestLook {
                bar: tokens.get_crest_bar() / px,
                swells: tokens.get_crest_swells() / px,
                wide: tokens.get_crest_wide(),
                moves_by: tokens.get_crest_moves_by(),
                step: seconds(tokens.get_step()),
            },
            thin: Pen {
                weight: tokens.get_wire() / px,
                corner: tokens.get_bend() / px,
            },
            tick_weight: tokens.get_tick() / px,
            moat: tokens.get_moat() / px,
            now: tokens.get_now() / px,
            dash: [tokens.get_dash() / px, tokens.get_dash_space() / px],
            long_dash: tokens.get_long_dash() / px,
            dot_speed: tokens.get_bead_speed() / px,
            dot_apart: seconds(tokens.get_bead_apart()),
            step: seconds(tokens.get_step()),
            plate_before: seconds(tokens.get_plate_before()) as u32,
            letting_go_after: seconds(tokens.get_letting_go_after()),
            hint: seconds(tokens.get_hint()) as usize,
            name_most: layout.get_name_most() / tokens.get_note(),
            silent_most: (layout.get_cadence_trace().r#box.width - layout.get_small_unit_gap())
                / tokens.get_note(),
            leave: seconds(tokens.get_move()),
        }
    }

    /// Where the rider is, in pixels of the screen from the corner of the design. `lower`: how much lower than on the ride.
    pub fn rider(&self, fit: Fit, lower: f32) -> View {
        let dots = fit.dots();
        View {
            crank: (self.axle + vec2(0., lower)) * dots,
            scale: self.metre * dots,
            turn: self.turn,
            rise: self.rise,
        }
    }
}

/// How the design fits the window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fit {
    /// Pixels of the window for one of the design.
    pub px: f32,
    /// Pixels of the screen for one of the window.
    pub scale: f32,
}

impl Default for Fit {
    fn default() -> Self {
        Self { px: 1., scale: 1. }
    }
}

impl Fit {
    pub fn new(window: &slint::Window, design: Vec2) -> Self {
        let scale = window.scale_factor();
        let size = window.size().to_logical(scale);
        let px = (size.width / design.x).min(size.height / design.y);
        Self {
            // a window that is not there yet has no size
            px: if px > 0. { px } else { 1. },
            scale,
        }
    }

    /// Pixels of the screen for one of the design.
    pub fn dots(self) -> f32 {
        self.px * self.scale
    }

    /// A bold text whose ink begins here, as an empty outline of some weight inside its letters.
    pub fn hollow(self, text: &str, at: Vec2, size: f32, weight: f32) -> ui::Hollow {
        let dots = self.dots();
        // on the pixels of the screen on which `Letters` puts it
        let lead = ink::ink(text, true).map_or(0., |[left, ..]| left * size);
        let at = (vec2(at.x - lead, at.y) * dots).round();
        let outline = ink::outline(text, size * dots);
        let room = Vec2::splat(weight * dots + 1.);
        let (from, to) = (
            (at + outline.low - room).floor(),
            (at + outline.high + room).ceil(),
        );
        let commands = outline.commands(at - from, 1. / self.scale);
        let size = (to - from) / self.scale;
        ui::Hollow {
            x: from.x / self.scale,
            y: from.y / self.scale,
            width: size.x,
            height: size.y,
            around: slint::format!("M 0 0 H {} V {} H 0 Z {commands}", size.x, size.y),
            edge: commands.into(),
        }
    }

    pub fn place(self, at: Vec2) -> ui::Place {
        let at = at * self.px;
        ui::Place { x: at.x, y: at.y }
    }

    /// A line of some weight for Slint. Its box begins on a whole pixel of the screen, or a picture of it that Slint keeps
    /// would be drawn next to its place.
    pub fn stroke(self, path: &Path, weight: f32) -> ui::Stroke {
        if path.pieces().is_empty() {
            return ui::Stroke::default();
        }
        let dots = self.dots();
        let room = Vec2::splat(weight / 2. * dots + 1.);
        let [low, high] = path.bounds();
        let (from, to) = ((low * dots - room).floor(), (high * dots + room).ceil());
        let size = (to - from) / self.scale;
        ui::Stroke {
            x: from.x / self.scale,
            y: from.y / self.scale,
            width: size.x,
            height: size.y,
            commands: path.commands(from / dots, self.px).into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_box_of_a_line_has_room_for_its_weight() {
        let fit = Fit {
            px: 0.75,
            scale: 2.,
        };
        let path = Path::round(&[vec2(10., 20.), vec2(110., 20.), vec2(110., 60.)], 10.);
        let stroke = fit.stroke(&path, 6.);
        assert!((stroke.x * 2.).fract() == 0. && (stroke.y * 2.).fract() == 0.);
        assert!(stroke.x <= 0.75 * 7. && stroke.y <= 0.75 * 17.);
        assert!(stroke.x + stroke.width >= 0.75 * 113.);
        assert!(stroke.commands.starts_with("M "));
        assert_eq!(fit.stroke(&Path::default(), 6.), ui::Stroke::default());
    }

    #[test]
    fn a_hollow_figure_has_room_for_what_is_covered_again() {
        let fit = Fit { px: 1., scale: 2. };
        let hollow = fit.hollow("231", vec2(44., 212.), 104., 4.);
        // the ink of the first figure begins at 44, and the line goes 4 further
        assert!((38. ..=39.5).contains(&hollow.x), "{}", hollow.x);
        assert!((216. ..218.5).contains(&(hollow.y + hollow.height)));
        assert_eq!(hollow.edge.matches('M').count(), 3);
        assert!(hollow.around.ends_with(hollow.edge.as_str()));
    }
}
