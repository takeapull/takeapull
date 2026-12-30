//! Keys and pointer without anybody's hands, to try out what they do and to make pictures of it. A window gets them as it
//! gets the real ones.
use anyhow::{Context, Result, bail};
use slint::{
    LogicalPosition, SharedString,
    platform::{Key, PointerEventButton, WindowEvent},
};
use std::{collections::VecDeque, path::PathBuf, str::FromStr};

/// Something done to the window at a second after the first picture.
#[derive(Clone, Debug)]
pub struct Input {
    pub at: f64,
    pub events: Vec<WindowEvent>,
    pub files: Option<Files>,
}

/// Files in somebody's hand.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Files {
    Held(Vec<PathBuf>),
    Dropped(Vec<PathBuf>),
}

/// `0.5:key:space`, `0.5:down:s`, `2:up:s`, `1:move:1400,870`, `1:click:1400,870` or `1:scroll:800,700,-300`, which is the
/// place and how far to the side. `1:hold:a.zwo|b.erg` holds files over the window, and `2:drop:a.zwo|b.erg` lets them go.
impl FromStr for Input {
    type Err = anyhow::Error;

    fn from_str(text: &str) -> Result<Self> {
        let what = || format!("{text}? such as 0.5:key:space, 1:down:s or 1:click:1400,870");
        let mut words = text.splitn(3, ':');
        let mut word = || words.next().with_context(what);
        let (at, kind, own) = (word()?.parse::<f64>(), word()?, word()?);
        let at = at.ok().filter(|at| (0. ..1e6).contains(at));
        let at = at.with_context(what)?;
        let key = || -> Result<SharedString> {
            Ok(match own {
                "space" => " ".into(),
                "enter" => Key::Return.into(),
                "tab" => Key::Tab.into(),
                "left" => Key::LeftArrow.into(),
                "right" => Key::RightArrow.into(),
                "up" => Key::UpArrow.into(),
                "down" => Key::DownArrow.into(),
                "pageup" => Key::PageUp.into(),
                "pagedown" => Key::PageDown.into(),
                "home" => Key::Home.into(),
                "end" => Key::End.into(),
                "escape" => Key::Escape.into(),
                "f11" => Key::F11.into(),
                own if own.chars().count() == 1 => own.into(),
                _ => bail!(what()),
            })
        };
        let place = || -> Result<LogicalPosition> {
            let (x, y) = own.split_once(',').with_context(what)?;
            let [x, y] = [x, y].map(|own| own.parse().with_context(what));
            Ok(LogicalPosition::new(x?, y?))
        };
        let button = PointerEventButton::Left;
        let scroll = || -> Result<WindowEvent> {
            let (at, by) = own.rsplit_once(',').with_context(what)?;
            let (x, y) = at.split_once(',').with_context(what)?;
            let [x, y, delta_x] = [x, y, by].map(|own| own.parse().with_context(what));
            Ok(WindowEvent::PointerScrolled {
                position: LogicalPosition::new(x?, y?),
                delta_x: delta_x?,
                delta_y: 0.,
            })
        };
        // a path may have a colon, and never this
        let paths = || own.split('|').map(PathBuf::from).collect();
        let files = match kind {
            "hold" => Some(Files::Held(paths())),
            "drop" => Some(Files::Dropped(paths())),
            _ => None,
        };
        let events = match kind {
            _ if files.is_some() => Vec::new(),
            "down" => vec![WindowEvent::KeyPressed { text: key()? }],
            "up" => vec![WindowEvent::KeyReleased { text: key()? }],
            "key" => vec![
                WindowEvent::KeyPressed { text: key()? },
                WindowEvent::KeyReleased { text: key()? },
            ],
            "move" => vec![WindowEvent::PointerMoved { position: place()? }],
            "press" | "click" => {
                let position = place()?;
                let mut events = vec![
                    WindowEvent::PointerMoved { position },
                    WindowEvent::PointerPressed { position, button },
                ];
                if kind == "click" {
                    events.push(WindowEvent::PointerReleased { position, button });
                }
                events
            }
            "scroll" => vec![scroll()?],
            "release" => {
                let position = place()?;
                vec![WindowEvent::PointerReleased { position, button }]
            }
            _ => bail!(what()),
        };
        Ok(Self { at, events, files })
    }
}

/// What is still to be done to a window, the next thing first.
#[derive(Clone, Debug, Default)]
pub struct Inputs(VecDeque<Input>);

impl Inputs {
    pub fn new(inputs: &[Input]) -> Self {
        let mut inputs = inputs.to_vec();
        inputs.sort_by(|a, b| a.at.total_cmp(&b.at));
        Self(inputs.into())
    }

    /// The second of the next one.
    pub fn next(&self) -> Option<f64> {
        self.0.front().map(|own| own.at)
    }

    /// The second of the last one.
    pub fn last(&self) -> Option<f64> {
        self.0.back().map(|own| own.at)
    }

    /// Does everything that is due by this second, and returns the files of which a window does not hear in this way.
    pub fn play(&mut self, window: &slint::Window, now: f64) -> Vec<Files> {
        let (events, files) = self.due(now);
        events
            .into_iter()
            .for_each(|event| window.dispatch_event(event));
        files
    }

    fn due(&mut self, now: f64) -> (Vec<WindowEvent>, Vec<Files>) {
        let count = self.0.iter().take_while(|own| own.at <= now + 1e-6).count();
        let (mut events, mut files) = (Vec::new(), Vec::new());
        for own in self.0.drain(..count) {
            events.extend(own.events);
            files.extend(own.files);
        }
        (events, files)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_is_done_once_and_in_its_order() {
        let inputs = ["2:down:b", "0.5:down:a", "2:up:b"].map(|own| own.parse().unwrap());
        let mut inputs = Inputs::new(&inputs);
        assert_eq!((inputs.next(), inputs.last()), (Some(0.5), Some(2.)));
        assert!(inputs.due(0.4).0.is_empty());
        assert!(matches!(&inputs.due(1.).0[..], [WindowEvent::KeyPressed { text }] if text == "a"));
        assert_eq!(inputs.next(), Some(2.));
        let (both, _) = inputs.due(3.);
        assert!(matches!(
            &both[..],
            [
                WindowEvent::KeyPressed { .. },
                WindowEvent::KeyReleased { .. }
            ]
        ));
        assert!(inputs.next().is_none() && inputs.due(9.).0.is_empty());
    }

    #[test]
    fn it_reads_keys_and_places() {
        let own: Input = "0.5:key:space".parse().unwrap();
        assert_eq!((own.at, own.events.len()), (0.5, 2));
        let own: Input = "1:click:1400,870.5".parse().unwrap();
        assert_eq!(own.events.len(), 3);
        let own: Input = "1:scroll:800,700,-300".parse().unwrap();
        assert!(
            matches!(own.events[0], WindowEvent::PointerScrolled { delta_x, .. } if delta_x == -300.)
        );
        let own: Input = "1:drop:C:/a b.zwo|c.erg".parse().unwrap();
        let files = ["C:/a b.zwo", "c.erg"].map(PathBuf::from).to_vec();
        assert_eq!(
            (own.events.len(), own.files),
            (0, Some(Files::Dropped(files)))
        );
        for wrong in [
            "",
            "1:key",
            "1:key:ab",
            "x:key:a",
            "-1:key:a",
            "nan:key:a",
            "1:move:4",
            "1:jump:4,4",
        ] {
            assert!(wrong.parse::<Input>().is_err(), "{wrong}");
        }
    }
}
