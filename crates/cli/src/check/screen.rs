//! What `takeapull check` shows, as lines of plain characters that fit into 80
//! columns: the guided minutes and the result. No terminal is touched here.

use std::time::Duration;

use takeapull_ride::check::words::{self, FOUND_AGAIN, PEDAL_AGAIN, WAY_OUT, plain};
use takeapull_ride::check::{Brake, Findings, Judged, Now, PARTS, Rhythm, Showed, View};

/// No line is longer.
pub const WIDTH: usize = 78;
/// Rows of [`big`] characters.
const BIG_HIGH: usize = 5;
/// Rows for the sentence on what to do.
const SAID_HIGH: usize = 3;
/// Columns of the seconds that are left, beside the rhythm.
const LEFT_WIDE: usize = 26;

/// What stops the check here.
const KEY: &str = "Any key";

/// What will happen, before anything does.
pub fn welcome(simulated: bool) -> Vec<String> {
    // a doubt of before stands over it already
    let own = words::before(KEY, simulated, false);
    let mut lines = vec![capitals(own.heading)];
    for text in [&*own.said, &own.more] {
        lines.extend(folded(&plain(text), ""));
    }
    lines
}

/// A heading in one line.
fn capitals(heading: &str) -> String {
    heading.replace('\n', " ").to_uppercase()
}

/// What to do now: the heading in capitals, and one or two sentences. Whenever
/// it is not known what is on the brake, [`words::DOUBT`] is among them.
pub fn what_to_do(view: &View) -> (String, String) {
    let own = words::advice(view);
    let said = own.said;
    let text = match (view.now, view.aim) {
        (Now::Faster { .. }, Some(aim)) => {
            let aim = match aim {
                Rhythm::Cadence(rpm) => format!("{rpm:.0} turns a minute"),
                Rhythm::Speed(kph) => format!("{kph:.0} km/h"),
            };
            [format!("{said}, at least {aim}"), own.doubt.into()]
        }
        (Now::StopPedalling, _) => {
            // The heading that comes next, as it will stand there.
            let said = said.replace(PEDAL_AGAIN, &capitals(PEDAL_AGAIN));
            [said, own.doubt.into()]
        }
        (Now::LinkLost | Now::LetGoNeedsLink, _) => [own.doubt.into(), said.into_owned()],
        _ => [said.into_owned(), own.doubt.into()],
    };
    let text = text.iter().filter(|own| !own.is_empty());
    let text: Vec<_> = text.map(|own| plain(own)).collect();
    (capitals(own.heading), text.join(" "))
}

/// The screen during the check. `note` is one line about something that has
/// just happened.
pub fn live(view: &View, note: Option<&str>) -> Vec<String> {
    let (title, text) = what_to_do(view);
    let (part, key) = (words::part(view), words::way_to_stop(KEY, view));
    let first = format!("{part}{key:>w$}", w = WIDTH - part.len());
    let mut lines = vec![
        first.trim_end().into(),
        note.map(plain).unwrap_or_default(),
        title,
    ];
    let mut said = folded(&text, "");
    said.resize(SAID_HIGH, String::new());
    lines.extend(said);
    let left = view.left.map(|left| left.as_secs_f64().ceil().to_string());
    let left = big(left.as_deref().unwrap_or("--"));
    let rhythm = view.rhythm.map(|own| format!("{:.0}", own.value()));
    let rhythm = big(rhythm.as_deref().unwrap_or("--"));
    let rows = left.into_iter().zip(rhythm);
    lines.extend(rows.map(|(left, own)| beside(&left, &own)));
    lines.push(String::new());
    let unit = match view.rhythm {
        Some(Rhythm::Speed(_)) => "km/h",
        _ => "turns a minute",
    };
    lines.push(match view.power_w {
        Some(watts) => beside("seconds left", &format!("{unit}, {watts:.0} W")),
        None => beside("seconds left", unit),
    });
    lines.push(String::new());
    let mut way_out = match view.brake {
        Brake::Free => Vec::new(),
        _ => folded(&plain(WAY_OUT), ""),
    };
    way_out.resize(2, String::new());
    lines.extend(way_out);
    lines
}

/// Two columns, indented like the numbers of the result.
fn beside(left: &str, right: &str) -> String {
    format!("   {left:<LEFT_WIDE$}{right}").trim_end().into()
}

/// The result, to be read from the bike: the verdict and why, what each part has
/// shown, and what the trainer has said of the brake. The window says the same.
pub fn result(found: &Findings, judged: &Judged) -> Vec<String> {
    let let_go = words::outcome(found, judged).let_go;
    result_with(found, judged, words::last_word(let_go))
}

/// The same after the questions: the word of the rider counts more than that of
/// the trainer.
pub fn result_in_the_end(found: &Findings, judged: &Judged) -> Vec<String> {
    let last_word = words::outcome(found, judged).last_word;
    result_with(found, judged, last_word)
}

fn result_with(found: &Findings, judged: &Judged, last_word: &str) -> Vec<String> {
    let rule = "=".repeat(WIDTH);
    let own = words::outcome(found, judged);
    let spaced: Vec<String> = own
        .heading
        .to_uppercase()
        .split(' ')
        .map(|word| {
            let letters: Vec<String> = word.chars().map(String::from).collect();
            letters.join(" ")
        })
        .collect();
    let mut lines = vec![
        rule.clone(),
        String::new(),
        format!("   {}", spaced.join("     ")),
        String::new(),
        rule,
        String::new(),
    ];
    lines.extend(wrapped(&own.why));
    // A trainer that was not reached has shown nothing at all.
    if let Some(own) = own.parts {
        lines.push(String::new());
        lines.extend(parts(own));
    }
    if let Some(took) = own.found_again {
        lines.push(String::new());
        lines.extend(found_again(took));
    }
    // It is the last thing before the first question.
    lines.push(String::new());
    lines.extend(wrapped(last_word));
    lines
}

/// A line for every part: its name, and what it has shown.
fn parts(showed: [Showed; PARTS]) -> impl Iterator<Item = String> {
    let wide = words::PART_NAMES.iter().map(|own| own.len()).max();
    let wide = wide.unwrap_or_default() + 3;
    let parts = words::PART_NAMES.iter().zip(showed).enumerate();
    parts.map(move |(i, (name, own))| format!("   {name:<wide$}{}", words::showed(i, own)))
}

/// How long it took to find the trainer again.
fn found_again(took: Duration) -> Vec<String> {
    wrapped(&format!("{:.1} {FOUND_AGAIN}", took.as_secs_f64()))
}

/// Text as sentences, in lines of at most [`WIDTH`] that are indented like the
/// numbers.
pub fn wrapped(text: &str) -> Vec<String> {
    folded(&plain(text), "   ")
}

/// The same for a text whose lines are to stay apart, such as an address.
pub fn by_lines(text: &str) -> Vec<String> {
    let mut lines: Vec<_> = text.lines().collect();
    let last = lines.pop().map(wrapped).unwrap_or_default();
    let lines = lines.into_iter().map(|own| own.replace(['“', '”'], "\""));
    let lines = lines.flat_map(|own| folded(&own, "   "));
    lines.chain(last).collect()
}

/// The same with an indent of one's own.
fn folded(text: &str, indent: &str) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for word in text.split_whitespace() {
        match lines.last_mut() {
            Some(line) if line.len() + 1 + word.len() <= WIDTH => {
                line.push(' ');
                line.push_str(word);
            }
            _ => lines.push(format!("{indent}{word}")),
        }
    }
    lines
}

/// `text` in characters of five rows. Knows digits, a point and a dash.
fn big(text: &str) -> [String; BIG_HIGH] {
    let mut rows: [String; BIG_HIGH] = Default::default();
    for c in text.chars() {
        let shape = match c {
            '0' => [" ### ", "#   #", "#   #", "#   #", " ### "],
            '1' => ["  #  ", " ##  ", "  #  ", "  #  ", " ### "],
            '2' => [" ### ", "#   #", "   # ", "  #  ", "#####"],
            '3' => ["#### ", "    #", " ### ", "    #", "#### "],
            '4' => ["#   #", "#   #", "#####", "    #", "    #"],
            '5' => ["#####", "#    ", "#### ", "    #", "#### "],
            '6' => [" ### ", "#    ", "#### ", "#   #", " ### "],
            '7' => ["#####", "    #", "   # ", "  #  ", "  #  "],
            '8' => [" ### ", "#   #", " ### ", "#   #", " ### "],
            '9' => [" ### ", "#   #", " ####", "    #", " ### "],
            '.' => ["  ", "  ", "  ", "  ", "# "],
            '-' => ["     ", "     ", "#### ", "     ", "     "],
            _ => continue,
        };
        for (row, own) in rows.iter_mut().zip(shape) {
            row.push_str(own);
            row.push(' ');
        }
    }
    rows
}

#[cfg(test)]
mod tests {
    use takeapull_core::device::Refusal;
    use takeapull_ride::check::words::{WOKEN, very_last_word};
    use takeapull_ride::check::{
        Check, CheckPlan, Emulated, Habit, Halt, LetGo, Relinked, Ridden, Texts, Verdict, form,
        judge,
    };

    use super::*;
    use crate::check::what_goes;

    fn fits(lines: &[String]) {
        for line in lines {
            assert!(line.is_ascii() && line.len() < 80, "{line}");
        }
    }

    const EVERY: [Now; 20] = [
        Now::Linking,
        Now::StartPedalling,
        Now::PedalEasily,
        Now::Hold,
        Now::Faster { again: false },
        Now::Faster { again: true },
        Now::Again(Ridden::Well),
        Now::Again(Ridden::NoCadence),
        Now::Again(Ridden::StoodStill),
        Now::Again(Ridden::TooSlow),
        Now::Again(Ridden::Unevenly),
        Now::Again(Ridden::WithoutLink),
        Now::Again(Ridden::Slept),
        Now::Unloading,
        Now::StopPedalling,
        Now::GoOn,
        Now::LinkDropped,
        Now::LinkLost,
        Now::LettingGo,
        Now::LetGoNeedsLink,
    ];

    fn view(now: Now, brake: Brake) -> View {
        View {
            now,
            brake,
            part: 3,
            left: Some(Duration::from_millis(29_200)),
            second: 65,
            asked_w: Some(150),
            power_w: None,
            rhythm: Some(Rhythm::Cadence(85.4)),
            aim: Some(Rhythm::Cadence(102.2)),
            simulated: false,
        }
    }

    /// With `takeapull_ride`'s table of moments this is what the rider reads
    /// whenever something goes wrong: that table shows that the state of the
    /// brake is right at every moment, and this one that the words are.
    #[test]
    fn every_screen_says_what_may_be_on_the_brake() {
        let all = |view: &View| live(view, None).join(" ");
        for now in EVERY.into_iter().chain([Now::Over]) {
            let doubtful = all(&view(now, Brake::Unknown));
            assert!(doubtful.contains("may still brake"), "{doubtful}");
            assert!(
                doubtful.contains("stop pedalling and unplug it"),
                "{doubtful}"
            );
            // What nobody knows is not said.
            for claim in ["The load is off", "The brake was off", "stops it"] {
                assert!(!doubtful.contains(claim), "{doubtful}");
            }
            assert!(!doubtful.contains("get off the bike"), "{doubtful}");
            // The last screen of an app that is gone.
            let loaded = all(&view(now, Brake::Loaded));
            assert!(
                loaded.contains("unplug your trainer: without power it lets go"),
                "{loaded}"
            );
            assert!(!loaded.contains("The load is off"), "{loaded}");
            assert!(!loaded.contains("get off the bike"), "{loaded}");
        }
        let (title, text) = what_to_do(&view(Now::LinkLost, Brake::Unknown));
        assert_eq!(title, "THE LINK IS LOST");
        assert!(text.starts_with(
            "Your trainer may still brake. If the pedals are heavy, stop pedalling and unplug it."
        ));
    }

    /// Legs can hold a target that the trainer ignores.
    #[test]
    fn a_target_asks_for_a_rhythm_and_shows_no_watts() {
        for now in [
            Now::Hold,
            Now::Faster { again: false },
            Now::Faster { again: true },
        ] {
            for part in 2..=PARTS {
                let shown = live(
                    &View {
                        part,
                        ..view(now, Brake::Loaded)
                    },
                    None,
                );
                let text = shown.join("\n");
                assert!(!text.contains(" W"), "{text}");
                assert!(!text.contains("150"), "{text}");
                let digits = big("85");
                for row in digits {
                    assert!(text.contains(row.trim_end()), "{text}");
                }
            }
        }
        let text = live(&view(Now::Faster { again: false }, Brake::Loaded), None).join("\n");
        assert!(text.contains("In the same gear, at least 102 turns a minute."));
        let slow = View {
            rhythm: Some(Rhythm::Speed(28.0)),
            aim: Some(Rhythm::Speed(33.6)),
            ..view(Now::Faster { again: false }, Brake::Loaded)
        };
        let text = live(&slow, None).join("\n");
        assert!(
            text.contains("at least 34 km/h") && text.contains("   km/h"),
            "{text}"
        );
    }

    #[test]
    fn every_moment_has_sentences_that_fit() {
        let mut heights = Vec::new();
        for now in EVERY {
            for brake in [Brake::Free, Brake::Loaded, Brake::Unknown] {
                for rhythm in [
                    None,
                    Some(Rhythm::Cadence(112.0)),
                    Some(Rhythm::Speed(33.0)),
                ] {
                    let own = View {
                        rhythm,
                        power_w: Some(148.4),
                        ..view(now, brake)
                    };
                    let lines = live(&own, Some(WOKEN));
                    fits(&lines);
                    let (_, text) = what_to_do(&own);
                    assert!(text.ends_with('.'), "{text}");
                    assert!(folded(&text, "").len() <= SAID_HIGH, "{text}");
                    heights.push(lines.len());
                }
            }
        }
        // It stays in its place, and fits into a small window.
        heights.dedup();
        assert_eq!(heights, [16]);
        fits(&welcome(true));
    }

    /// A whole check of a trainer like this, or one that is stopped as by a key.
    async fn checked(habit: Habit, stopped_after: Option<u64>) -> Findings {
        let trainer = Emulated::start(habit, Texts::default(), 1);
        let check = Check::simulator(trainer, CheckPlan::default(), None);
        if let Some(after) = stopped_after {
            let stopper = check.stopper();
            tokio::spawn(async move {
                tokio::time::sleep(Duration::from_secs(after)).await;
                stopper.stop();
            });
        }
        check.end().await.unwrap()
    }

    /// Where the parts stand and what they say, for each kind of end.
    #[tokio::test(start_paused = true)]
    async fn a_result_says_what_each_part_has_shown() {
        const NONE: &str = "Not tried";
        for (habit, stopped_after, verdict, shown) in [
            (
                Habit::Good,
                None,
                Verdict::Works,
                [
                    "Showed power",
                    "Braked",
                    "Braked harder",
                    "Same load when faster",
                    "Braked again",
                    "Found again",
                ],
            ),
            (
                Habit::NeverFollows,
                None,
                Verdict::WorksInPart,
                [
                    "Showed power",
                    "Not as asked",
                    "Not as asked",
                    "Not as asked",
                    "Stayed off",
                    "Found again",
                ],
            ),
            (
                Habit::Good,
                Some(80),
                Verdict::NotFinished,
                ["Showed power", "Braked", NONE, NONE, NONE, NONE],
            ),
            (
                Habit::Overshoots,
                None,
                Verdict::DoesNotWork,
                ["Showed power", "Braked too hard", NONE, NONE, NONE, NONE],
            ),
            (
                Habit::NoPower,
                None,
                Verdict::DoesNotWork,
                ["Showed no power", NONE, NONE, NONE, NONE, NONE],
            ),
            (
                Habit::NoRhythm,
                None,
                Verdict::Unclear,
                [
                    "Showed power",
                    "Braked",
                    "Braked harder",
                    "Not clear",
                    "Braked again",
                    "Found again",
                ],
            ),
        ] {
            let found = checked(habit, stopped_after).await;
            let judged = judge(&found);
            assert_eq!(judged.verdict, verdict, "{habit}");
            let lines = result(&found, &judged);
            let text = lines.join("\n");
            let names = [
                "No load",
                "Load on",
                "More load",
                "Less, then faster",
                "Stop, go",
                "Reconnect",
            ];
            let at = lines.iter().position(|own| own.starts_with("   No load "));
            let at = at.expect("the first part");
            let parts = names.iter().zip(shown);
            let parts: Vec<_> = parts
                .map(|(name, own)| format!("   {name:<20}{own}"))
                .collect();
            assert_eq!(lines[at..at + PARTS], parts, "{habit}: {text}");
            // Each stands by itself, between the reason and the brake.
            let joined = |own: &[String]| {
                let text = own.join(" ");
                text.split_whitespace().collect::<Vec<_>>().join(" ")
            };
            let (before, after) = (joined(&lines[6..at]), joined(&lines[at + PARTS..]));
            assert_eq!(before, plain(&words::outcome(&found, &judged).why));
            assert!(lines[at - 1].is_empty() && lines[at + PARTS].is_empty());
            let last_word = plain(words::last_word(found.let_go));
            assert!(after.ends_with(&last_word), "{habit}: {text}");
            assert_eq!(after.contains(FOUND_AGAIN), shown[5] == "Found again");
        }

        // Without a link there was no part at all.
        let found = checked(Habit::NoLink, None).await;
        let text = result(&found, &judge(&found)).join("\n");
        assert!(
            !text.contains(NONE) && !text.contains("Reconnect"),
            "{text}"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn every_result_fits_and_says_its_verdict() {
        for habit in Habit::ALL {
            let found = checked(habit, None).await;
            let judged = judge(&found);
            let lines = result(&found, &judged);
            fits(&lines);
            let verdict = lines[2].replace(' ', "").to_lowercase();
            let is_reached = found.halt != Some(Halt::NoLink);
            let expected = words::heading(judged.verdict, is_reached);
            assert_eq!(verdict, expected.replace(' ', "").to_lowercase());
            let text = lines.join(" ");
            // Nothing up here reads like a mark for the trainer.
            let is_watts = |own: &[char]| own[0].is_ascii_digit() && own[1..] == [' ', 'W'];
            let letters: Vec<char> = text.chars().collect();
            assert!(!letters.windows(3).any(is_watts), "{habit}: {text}");
            if judged.verdict == Verdict::Works {
                let page = include_str!("../../../../docs/how-the-check-decides.md");
                let why = words::outcome(&found, &judged).why;
                let (first, rest) =
                    why.split_at(why.find(words::AFTER_THE_STOP).unwrap_or(why.len()));
                assert!(
                    page.contains(first.trim_end()) && page.contains(rest),
                    "{habit}: {why}"
                );
            }
            let doubt = text.contains("may still brake");
            assert_eq!(doubt, !found.let_go.is_sure(), "{habit}: {text}");
        }
    }

    /// It may hold a load of a program before this one, whatever this check did.
    #[tokio::test(start_paused = true)]
    async fn a_doubt_from_before_the_check_is_the_only_word_on_the_brake() {
        for habit in [Habit::NoPower, Habit::NoLink, Habit::Good] {
            let found = Findings {
                earlier_load: true,
                ..checked(habit, None).await
            };
            let judged = judge(&found);
            for own in [result(&found, &judged), result_in_the_end(&found, &judged)] {
                let text = own.join(" ");
                assert!(text.contains("may still brake"), "{habit}: {text}");
                for other in ["No load was set", "has let go", words::OFF_THE_BIKE] {
                    assert!(!text.contains(other), "{habit}: {text}");
                }
            }
        }
    }

    /// What a rider reads, whatever happens: each moment in one line, some
    /// screens, every result.
    async fn everything() -> String {
        let mut out: Vec<String> = Vec::new();
        out.extend(welcome(false));
        out.push(String::new());
        out.extend(welcome(true));

        out.push("\n== moments".into());
        let mut moment = |what: &str, own: &View| {
            let (title, text) = what_to_do(own);
            out.push(format!(
                "{:?}, {:?}{what}: {title} | {text}",
                own.now, own.brake
            ));
        };
        for now in EVERY.into_iter().chain([Now::Over]) {
            for brake in [Brake::Free, Brake::Loaded, Brake::Unknown] {
                let own = view(now, brake);
                match now {
                    Now::Hold => {
                        for part in 2..=PARTS {
                            moment(&format!(", part {part}"), &View { part, ..own });
                        }
                        let asked_w = None;
                        moment(", no target", &View { asked_w, ..own });
                    }
                    Now::Faster { .. } => {
                        for aim in [None, own.aim, Some(Rhythm::Speed(33.6))] {
                            moment(&format!(", {aim:?}"), &View { aim, ..own });
                        }
                    }
                    _ => moment("", &own),
                }
            }
        }

        let easy = View {
            power_w: Some(148.4),
            asked_w: None,
            ..view(Now::PedalEasily, Brake::Free)
        };
        let nothing = View {
            left: None,
            rhythm: None,
            ..view(Now::Linking, Brake::Free)
        };
        let slow = View {
            rhythm: Some(Rhythm::Speed(28.0)),
            ..view(Now::Hold, Brake::Loaded)
        };
        for (own, note) in [
            (easy, None),
            (nothing, None),
            (slow, None),
            (view(Now::LinkLost, Brake::Unknown), Some(WOKEN)),
        ] {
            out.push(format!("\n== the screen: {:?}", own.now));
            out.extend(live(&own, note));
        }

        let mut good = None;
        for habit in Habit::ALL {
            let found = checked(habit, None).await;
            out.push(format!("\n== a trainer that is {habit}"));
            out.extend(result(&found, &judge(&found)));
            good = good.or(Some(found));
        }
        for after in [10, 80, 150] {
            let found = checked(Habit::Good, Some(after)).await;
            out.push(format!("\n== stopped after {after} s"));
            out.extend(result(&found, &judge(&found)));
        }

        let good = good.expect("a good one");
        out.push("\n== all that a part can show".into());
        for own in Showed::ALL {
            let judged = Judged {
                parts: [own; PARTS],
                ..judge(&good)
            };
            out.push(format!("{own:?}"));
            // One that cannot show it has no word.
            out.extend(parts(judged.parts).map(|own| own.trim_end().into()));
        }

        // What no simulated trainer leads to.
        out.push("\n== results".into());
        let mut say = |what: String, found: &Findings| {
            let judged = judge(found);
            // The parts stand above.
            let parts: Vec<_> = parts(judged.parts).collect();
            let mut shown = result(found, &judged).split_off(6);
            shown.retain(|own| !parts.contains(own));
            let shown = shown.join(" ");
            let shown: Vec<_> = shown.split_whitespace().collect();
            let last = plain(very_last_word(found.let_go, found.turns_easily));
            out.push(format!("{what}: {} | {last}", shown.join(" ")));
        };
        let refused = Refusal::NotPermitted;
        let silent = Refusal::NoResponse;
        let halts = [
            Halt::Stopped,
            Halt::NoLink,
            Halt::NoPower,
            Halt::NothingCame,
            Halt::NotPedalled,
            Halt::NoTargets,
            Halt::NoControl(refused),
            Halt::NoControl(silent),
            Halt::NoTarget(silent),
            Halt::LowestTooHigh,
            Halt::TooHard {
                asked_w: 100,
                got_w: 301,
            },
            Halt::LinkLost,
            Halt::DidNotLetGo,
            Halt::Failed,
        ];
        let sure = LetGo::Confirmed(Duration::from_secs(1));
        let let_gos = [
            LetGo::NothingAsked,
            sure,
            LetGo::NotConfirmed,
            LetGo::LinkGone,
        ];
        for halt in halts {
            for let_go in let_gos {
                let halt = Some(halt);
                let cut = Findings {
                    halt,
                    let_go,
                    targets: Vec::new(),
                    faster: None,
                    relinked: None,
                    ..good.clone()
                };
                say(format!("{halt:?}, {let_go:?}"), &cut);
            }
        }
        for relinked in [None, Some(Relinked::NotFound), Some(Relinked::NoControl)] {
            for has_held in [true, false] {
                let mut own = Findings {
                    relinked,
                    ..good.clone()
                };
                if !has_held {
                    own.faster = None;
                    own.targets
                        .iter_mut()
                        .for_each(|own| own.ridden = Ridden::Unevenly);
                    own.targets[1].held = None;
                }
                say(format!("{relinked:?}, held: {has_held}"), &own);
            }
        }
        for turns_easily in [None, Some(true), Some(false)] {
            for let_go in let_gos {
                let own = Findings {
                    turns_easily,
                    let_go,
                    ..good.clone()
                };
                say(format!("{let_go:?}, turns easily: {turns_easily:?}"), &own);
            }
        }

        out.push("\n== the form".into());
        out.push(form::blank_form());
        let long = "long ".repeat(2_000);
        for (make, model, rest) in [
            ("Elite & Co", "Suito", ""),
            ("Elite & Co", "Suito", &*long),
            ("Elite & Co", "-", &*long),
            ("-", "-", &*long),
        ] {
            let trainer = [make, model].into_iter().filter(|own| *own != "-");
            let trainer = trainer.collect::<Vec<_>>().join(" ");
            let report = format!("make: {make}\nmodel: {model}\n{rest}");
            let form = form::form(&trainer, "The app itself failed", &report);
            out.push(form.address.clone());
            out.extend(what_goes(form.goes(), &report));
        }
        out.extend(by_lines(&form::by_hand(&form::blank_form())));
        out.push(String::new());
        out.join("\n")
    }

    /// Word for word, and column for column. To renew the file, copy what this
    /// test prints.
    #[tokio::test(start_paused = true)]
    async fn everything_is_shown_as_it_stands_in_the_file() {
        let file = include_str!("../../tests/check_words.txt");
        let shown = everything().await;
        if shown != file {
            println!("{shown}");
            let mut lines = shown.lines().zip(file.lines()).enumerate();
            let other = lines.find(|(_, (own, other))| own != other);
            panic!("another text, first in {other:#?}");
        }
    }

    #[test]
    fn digits_are_five_rows_high() {
        let own = big("10.5");
        assert_eq!(own[0], "  #    ###     ##### ");
        assert_eq!(own[4], " ###   ###  #  ####  ");
    }
}
