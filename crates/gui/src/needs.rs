//! What a window needs of a Linux system and loads only when it needs it. One that was just installed may not have it, no
//! list of what the program needs shows it, and winit ends the program without it.
#![cfg_attr(not(target_os = "linux"), allow(dead_code))]

/// What there is of it.
#[derive(Clone, Copy, Debug)]
struct System {
    /// The library that knows the keyboard, and its part for X11.
    keyboard: bool,
    keyboard_x11: bool,
    /// Which of the two the session names. winit takes Wayland where it has both.
    names_wayland: bool,
    names_x11: bool,
    /// There is a Wayland, whether anybody names it or not.
    has_wayland: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Way {
    AsNamed,
    Wayland,
}

impl System {
    fn way(self) -> Result<Way, &'static str> {
        if !self.keyboard {
            Err("the package libxkbcommon0 is missing, which other systems call libxkbcommon")
        } else if self.names_wayland || !self.names_x11 || self.keyboard_x11 {
            Ok(Way::AsNamed)
        } else if self.has_wayland {
            Ok(Way::Wayland)
        } else {
            Err(
                "the package libxkbcommon-x11-0 is missing, which other systems call libxkbcommon-x11",
            )
        }
    }
}

/// Says what is missing, before anything tries to open a window. There is no other thread yet.
#[cfg(target_os = "linux")]
#[allow(unsafe_code)]
pub fn look() -> anyhow::Result<()> {
    use crate::alert::{BLIND, Says};
    use std::{env, path::Path};
    use xkbcommon_dl::{x11::xkbcommon_x11_option, xkbcommon_option};
    // the name that the first one has everywhere
    const WAYLAND: &str = "wayland-0";

    let names = |own| env::var_os(own).is_some_and(|own| !own.is_empty());
    let folder = env::var_os("XDG_RUNTIME_DIR");
    let own = System {
        keyboard: xkbcommon_option().is_some(),
        keyboard_x11: xkbcommon_x11_option().is_some(),
        names_wayland: names("WAYLAND_DISPLAY") || names("WAYLAND_SOCKET"),
        names_x11: names("DISPLAY"),
        has_wayland: folder.is_some_and(|own| Path::new(&own).join(WAYLAND).exists()),
    };
    match own.way() {
        Ok(Way::AsNamed) => Ok(()),
        // SAFETY: nobody else reads or writes there, because this is the only thread.
        Ok(Way::Wayland) => unsafe {
            env::set_var("WAYLAND_DISPLAY", WAYLAND);
            Ok(())
        },
        Err(why) => Err(anyhow::anyhow!(why).context(Says(BLIND))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_system_without_the_library_is_told_its_package_or_goes_another_way() {
        let all = System {
            keyboard: true,
            keyboard_x11: true,
            names_wayland: false,
            names_x11: true,
            has_wayland: false,
        };
        assert_eq!(all.way(), Ok(Way::AsNamed));
        // Ubuntu as it is installed
        let fresh = System {
            keyboard_x11: false,
            ..all
        };
        assert!(fresh.way().unwrap_err().contains("libxkbcommon-x11-0"));
        let wayland = System {
            has_wayland: true,
            ..fresh
        };
        assert_eq!(wayland.way(), Ok(Way::Wayland));
        let named = System {
            names_wayland: true,
            ..wayland
        };
        assert_eq!(named.way(), Ok(Way::AsNamed));
        // without any screen winit says so itself
        let nowhere = System {
            names_x11: false,
            ..fresh
        };
        assert_eq!(nowhere.way(), Ok(Way::AsNamed));
        let without = System {
            keyboard: false,
            ..named
        };
        assert!(without.way().unwrap_err().contains("libxkbcommon0"));
    }
}
