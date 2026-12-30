//! How large the window opens, and how small it can get.
//!
//! The picture is always the whole one, scaled evenly, and its keys are at the bottom. So a window that is larger than its
//! screen has no keys.

/// Smaller than this nobody can read it.
const LEAST: [f64; 2] = [1000., 600.];
/// What the bars of a system and the title of a window take from the height of a screen: about 80 on Windows, less on
/// Linux and a little more with the Dock of a Mac, which leaves the keys free.
const BARS: f64 = 104.;
const SIDES: f64 = 32.;
/// The menu and the title of a window, which are over the picture. A Mac counts from the picture, and others from the frame.
const OVER: f64 = if cfg!(target_os = "macos") { 66. } else { 0. };

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Opening {
    pub size: [f64; 2],
    pub least: [f64; 2],
    /// Where the frame begins on the screen, for a system that would put it anywhere.
    pub at: [f64; 2],
}

/// A screen: where it begins and how large it is. Places are counted in another pixel than sizes, and `unit` is how many of
/// them one of the design has.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Screen {
    pub begins: [f64; 2],
    pub size: [f64; 2],
    pub unit: f64,
}

impl Screen {
    /// Where the window begins on this screen.
    pub fn at(&self, opening: &Opening) -> [f64; 2] {
        let at = [opening.at[0], opening.at[1] + OVER];
        [0, 1].map(|side| self.begins[side] + self.unit * at[side])
    }
}

impl Opening {
    /// `asked`: the size that a window would have if there were room. `screen`: that of the screen, both in pixels that do
    /// not know how fine the screen is.
    pub fn new(asked: [f64; 2], screen: [f64; 2]) -> Self {
        let free = [screen[0] - SIDES, screen[1] - BARS];
        let least = [0, 1].map(|side| LEAST[side].min(free[side]).floor());
        // evenly, so that nothing is empty beside the picture
        let share = (free[0] / asked[0]).min(free[1] / asked[1]).min(1.);
        let size = [0, 1].map(|side| (share * asked[side]).floor().max(least[side]));
        let at = [
            (screen[0] - size[0]) / 2.,
            (screen[1] - BARS - size[1]) / 2.,
        ];
        Self { size, least, at }
    }

    /// Before the screen is known. A window is made with the least size that was said last before it, and what is said later
    /// makes no window smaller. So there is none yet.
    pub fn before(asked: [f64; 2]) -> Self {
        Self {
            least: [1.; 2],
            ..Self::anywhere(asked)
        }
    }

    /// Where nothing is known of the screen.
    pub fn anywhere(asked: [f64; 2]) -> Self {
        Self {
            size: asked,
            least: LEAST,
            at: [0.; 2],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_window_fits_every_screen_with_its_bars() {
        let asked = [1600., 1000.];
        let screens = [
            // 1920 by 1080 at 100, 125, 150 and 175 %, and a virtual machine
            ([1920., 1080.], [1561., 976.]),
            ([1536., 864.], [1216., 760.]),
            ([1280., 720.], [1000., 616.]),
            ([1097., 617.], [1000., 513.]),
            ([1496., 938.], [1334., 834.]),
            ([1366., 768.], [1062., 664.]),
            // room for all of it
            ([2560., 1440.], asked),
            // small ones, on which it is as large as it can be: 2992 by 1876 at 300 %, 1920 by 1200 at 175 %, 1920 by 1080
            // at 200 % and 1366 by 768 at 150 %
            ([2992. / 3., 1876. / 3.], [965., 521.]),
            ([1920. / 1.75, 1200. / 1.75], [1000., 581.]),
            ([960., 540.], [928., 436.]),
            ([1366. / 1.5, 512.], [878., 408.]),
        ];
        for (screen, size) in screens {
            let own = Opening::new(asked, screen);
            assert_eq!(own.size, size, "{screen:?}");
            assert!(own.least[0] <= size[0] && own.least[1] <= size[1]);
            // a title of 32 and a bar of 48 at the bottom
            assert!(own.at[1] >= 0. && own.at[1] + 32. + size[1] <= screen[1] - 48.);
            assert!(own.at[0] >= 0. && own.at[0] + size[0] <= screen[0]);
        }
    }

    #[test]
    fn a_size_that_was_asked_for_is_kept_where_there_is_room() {
        let own = Opening::new([1280., 800.], [2560., 1440.]);
        assert_eq!((own.size, own.least), ([1280., 800.], LEAST));
        assert_eq!(Opening::anywhere([900., 500.]).size, [900., 500.]);
    }
}
