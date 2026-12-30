//! What a check says to the rider: before it, at every moment of it, as its
//! result, and where only the rider knows the answer. The window and the
//! terminal both say it in these words.
//!
//! No text ends with a full stop: it has them only between its sentences. A line
//! break is one on a screen that is read from the bike. Whoever has no such
//! screen takes [`plain`]. Where a text stands is up to whoever shows it, and so
//! is the name of what stops a check: `by` is "Any key" in a terminal.
//!
//! What the rider reads of the brake follows from [`View::brake`] and from
//! [`LetGo`], and from nothing else. [`DOUBT`] is never to be left out, and at
//! the end it stays until the rider has read it.

use std::borrow::Cow;
use std::time::Duration;

use takeapull_core::device::Refusal;

use super::{
    Brake, FREE, Findings, Halt, Judged, LINK_WAIT, LetGo, Now, PARTS, Reason, Relinked, Ridden,
    Showed, Target, Then, Verdict, View, judge,
};

/// What the rider reads whenever nobody knows what is on the brake. Stopping
/// comes first: a trainer can live on the pedalling, and the Cycplus T2 went
/// on holding its target with the plug pulled while it was pedalled.
pub const DOUBT: &str =
    "Your trainer may still brake.\nIf the pedals are heavy,\nstop pedalling and unplug it";
/// Under every screen with a load that stays there when the app is gone.
pub const WAY_OUT: &str = "If the pedals stay heavy and nothing here helps, stop pedalling and \
                           unplug your trainer: without power it lets go";
/// The key that was typed into a sleeping computer.
pub const WOKEN: &str = "Press again: the computer slept";
/// The very last word when nothing is on the brake.
pub const OFF_THE_BIKE: &str = "You can get off the bike";
/// After the answer that the pedals do not turn freely, under
/// [`stop_pedalling`].
const UNPLUG: &str = "Then unplug your trainer\nfor a moment:\nwithout power it lets go";
/// Both in one.
const STOP_AND_UNPLUG: &str =
    "Stop pedalling.\nThen unplug your trainer\nfor a moment:\nwithout power it lets go";
/// Beside [`Outcome::found_again`], in seconds.
pub const FOUND_AGAIN: &str = "seconds to find it again after the link was cut";
/// The heading of [`Now::GoOn`], which the one before it names.
pub const PEDAL_AGAIN: &str = "Pedal again";
/// The gear was changed, and one more check in one gear can tell more.
pub(super) const IN_ONE_GEAR: &str = "The lighter gear may have kept the load the same, and not your \
                           trainer. Ride the whole test once more in one gear, and the app may \
                           be able to tell";
/// The rider is not sure whether it was. Before the question there is only what
/// was seen: [`Outcome::why`].
pub(super) const ONCE_IN_ONE_GEAR: &str =
    "Ride the whole test once more in one gear, and the app may be able to tell";
/// The gear was changed in that one too.
pub(super) const STAYS_UNCLEAR: &str = "The gear was changed again while the pedals turned faster. It stays \
                             unclear whether your trainer changes the load when the app asks";
/// After the sentence on a trainer that works, if it did not take up its load
/// after the stop: that part is shown as it was, and the verdict leaves it out.
pub const AFTER_THE_STOP: &str =
    "After the stop its load did not return as asked. In a ride the app asks again";
/// Without [`Outcome::has_report`].
pub const NO_REPORT: &str = "No report was made, and nothing was sent";
/// With one, before anything of it is sent.
pub const WHY_A_REPORT: &str = "A report helps riders with the same trainer. Nothing has been sent";
/// For [`About::typed_model`], if the trainer has said no model. Nobody knows
/// whether it would have: the link may have gone before it was asked.
///
/// [`About::typed_model`]: super::About::typed_model
pub const WHAT_IS_IT: &str = "The app does not know the model of your trainer. Type make and model \
                              as they are printed on it, and please no serial number";
/// If [`TypedModel`] does not take it.
///
/// [`TypedModel`]: super::TypedModel
pub const ONLY_THE_MODEL: &str = "Only make and model, please: at most 40 letters, no address, no \
                                  long number, and not the number in the name of your trainer";

/// What the parts of the ride are called.
pub const PART_NAMES: [&str; PARTS] = [
    "No load",
    "Load on",
    "More load",
    "Less, then faster",
    "Stop, go",
    "Reconnect",
];

/// What a part has shown, in two or three words that stand under its name.
/// Empty if it cannot show this.
pub fn showed(part: usize, own: Showed) -> &'static str {
    match (part, own) {
        (_, Showed::NotTried) => "Not tried",
        (0, Showed::Done) => "Showed power",
        (0, Showed::NotDone) => "Showed no power",
        (0, _) => "",
        (_, Showed::NotClear) => "Not clear",
        (_, Showed::TooHard) => "Braked too hard",
        (1, Showed::Done) => "Braked",
        (2, Showed::Done) => "Braked harder",
        (3, Showed::Done) => "Same load when faster",
        (3, Showed::AsLegsDo) => "Your legs set the load",
        (4, Showed::Done) => "Braked again",
        (4, Showed::StayedOff) => "Stayed off",
        (5, Showed::Done) => "Found again",
        (5, Showed::NotDone) => "Not found again",
        (5, Showed::NoControl) => "Found, no control",
        // It was found, gave control and took no target.
        (5, Showed::NoAnswer | Showed::Refused) => "Found, no load",
        (1..=4, Showed::NotDone) => "Not as asked",
        (1..=4, Showed::NoAnswer) => "No answer",
        (1..=4, Showed::Refused) => "Refused",
        _ => "",
    }
}

/// A text as sentences in plain characters, without a line break.
pub fn plain(text: &str) -> String {
    let mut own = text.replace('\n', " ").replace(['“', '”'], "\"");
    if !own.is_empty() && !own.ends_with(['.', '?', ':']) {
        own.push('.');
    }
    own
}

/// What to do, and what there is to say of it. What there is nothing to say of
/// is an empty text.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Advice {
    /// A few words, in one line or two.
    pub heading: &'static str,
    pub said: Cow<'static, str>,
    /// What else there is to know before a check: it can stand smaller.
    pub more: String,
    /// Whatever may be on the brake: [`DOUBT`], unless the rider already knows
    /// more than that.
    pub doubt: &'static str,
}

impl Advice {
    fn new(heading: &'static str, said: impl Into<Cow<'static, str>>) -> Self {
        Self {
            heading,
            said: said.into(),
            ..Self::default()
        }
    }
}

/// What will happen, before anything does. `in_doubt`: the trainer may still hold
/// a load from before. That goes first, and only what matters most has room beside
/// it.
pub fn before(by: &str, simulated: bool, in_doubt: bool) -> Advice {
    let more = match simulated {
        true => format!(
            "A simulated rider turns the pedals.\n{by} stops the test at once.\nIts report cannot \
             be sent"
        ),
        false if in_doubt => format!(
            "About three minutes on the bike.\n{by} stops the test at once.\nNothing is sent \
             anywhere"
        ),
        false => format!(
            "{by} stops the test at once.\nStop pedalling, and the load goes off.\nIf the pedals \
             stay heavy, unplug the trainer.\nNothing is sent anywhere"
        ),
    };
    let (said, doubt) = match in_doubt {
        true => ("", DOUBT),
        false => (
            "About three minutes on the bike\nshow whether it works\nwith Take a Pull",
            "",
        ),
    };
    Advice {
        more,
        doubt,
        ..Advice::new("Test your\ntrainer", said)
    }
}

/// Which part is ridden. The time of a wait is not that of a part.
pub fn part(view: &View) -> String {
    match view.now {
        Now::StartPedalling => "Waiting for the pedals".into(),
        _ => format!("Part {} of {PARTS}", view.part),
    }
}

/// What stops the check now. Empty once there is nothing left to stop.
pub fn way_to_stop(by: &str, view: &View) -> String {
    match (view.now, view.brake) {
        (Now::LettingGo | Now::Over, _) => String::new(),
        // There may be nobody who could take the load away.
        (_, Brake::Unknown) => "A key ends the test, not the brake".into(),
        (_, Brake::Free | Brake::Loaded) => format!("{by} stops it"),
    }
}

/// What to do at this moment. The seconds that are left, the rhythm and the one
/// to reach ([`View::aim`]) are not in it, and the watts neither: legs can hold
/// a target that the trainer ignores.
pub fn advice(view: &View) -> Advice {
    let is_free = view.brake == Brake::Free;
    let own = match view.now {
        Now::Linking => Advice::new("Start\npedalling", "The app is connecting\nto your trainer"),
        Now::StartPedalling if view.part == 1 => Advice::new(
            "Start\npedalling",
            format!("The first {} seconds\nare without load", FREE.as_secs()),
        ),
        Now::StartPedalling => Advice::new(
            "Start\npedalling",
            "The load comes only\nonce the pedals turn",
        ),
        Now::PedalEasily => Advice::new(
            "Pedal easily",
            "Find a gear and a rhythm\nthat you can keep",
        ),
        Now::Hold => Advice::new(
            "Keep the\nsame rhythm",
            match (view.asked_w, view.part) {
                (None, _) => "It gets its target back\nin a moment",
                _ if view.brake == Brake::Unknown => {
                    "No answer yet.\nThe app asks your trainer again"
                }
                (_, 2) => "The trainer brakes now.\nStay in this gear",
                (_, 3) => "It brakes harder now,\non purpose.\nStay in this gear",
                (_, 4) => "It brakes less again.\nStay in this gear",
                _ => "It brakes as before.\nStay in this gear",
            },
        ),
        Now::Faster { again } => Advice::new(
            match again {
                false => "Turn the\npedals faster",
                true => "Even faster",
            },
            "In the same gear",
        ),
        Now::Again(ridden) => Advice::new("Once more", comes_again(ridden, view.brake)),
        Now::Unloading => Advice::new("One moment", "The app is taking\nthe load away"),
        Now::StopPedalling => Advice::new(
            "Stop pedalling",
            "Keep your feet still\nuntil you see “Pedal again”",
        ),
        Now::GoOn => Advice::new(PEDAL_AGAIN, "At your usual rhythm,\nin the same gear"),
        Now::LinkDropped if is_free => Advice::new(
            "Keep pedalling",
            "The load is off.\nThe link is cut on purpose.\nThe app is looking\nfor your trainer",
        ),
        Now::LinkDropped => Advice::new(
            "Keep pedalling",
            "The link is cut on purpose.\nThe app is looking\nfor your trainer",
        ),
        Now::LinkLost if is_free => Advice::new(
            "Keep pedalling",
            "The link is lost.\nThe brake was off.\nThe app is looking\nfor your trainer",
        ),
        Now::LinkLost | Now::LetGoNeedsLink => Advice::new(
            "The link\nis lost",
            "The app is looking for it\nto take the load away",
        ),
        // Nobody asks a simulated rider anything.
        Now::LettingGo | Now::Over => Advice::new(
            "Almost done",
            match view.simulated {
                true => "The load goes off",
                false => "The load goes off.\nStay on the bike\nfor a moment",
            },
        ),
    };
    let is_in_doubt = match view.now {
        Now::LetGoNeedsLink => true,
        Now::LinkLost | Now::Over => !is_free,
        _ => view.brake == Brake::Unknown,
    };
    Advice {
        doubt: if is_in_doubt { DOUBT } else { "" },
        ..own
    }
}

/// Why a part comes again, and what is on the brake until then.
fn comes_again(ridden: Ridden, brake: Brake) -> String {
    let why = match ridden {
        // Under the doubt there is no room for more.
        Ridden::WithoutLink if brake == Brake::Unknown => "This part comes again",
        Ridden::StoodStill => "The pedals stood still. Pedal again, and this part comes again",
        Ridden::TooSlow => {
            "That was too slow to judge the trainer. Turn the pedals faster this time"
        }
        Ridden::Unevenly => "The pedals turned unevenly.\nTry to keep\none rhythm this time",
        Ridden::WithoutLink => "The link was gone\nfor a moment,\nso this part comes again",
        Ridden::Slept => "The computer slept, so this part comes again",
        Ridden::Well | Ridden::NoCadence => "This part comes again",
    };
    match brake {
        Brake::Free => format!("{why}. The load is off"),
        Brake::Loaded => format!("{why}. The app is taking the load away first"),
        Brake::Unknown => why.into(),
    }
}

/// The last word on the brake, before the rider is asked: by what the trainer
/// has said.
pub fn last_word(let_go: LetGo) -> &'static str {
    match let_go {
        LetGo::NothingAsked => "No load was set",
        LetGo::Confirmed(_) => "Your trainer says that it has let go",
        LetGo::NotConfirmed | LetGo::LinkGone => DOUBT,
    }
}

/// And after the rider has said whether the pedals turn freely.
pub fn very_last_word(let_go: LetGo, turns_easily: Option<bool>) -> &'static str {
    match turns_easily {
        Some(false) => STOP_AND_UNPLUG,
        Some(true) => OFF_THE_BIKE,
        None if let_go.is_sure() => OFF_THE_BIKE,
        None => last_word(let_go),
    }
}

/// What only the rider knows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Question {
    /// [`Findings::pedalled`]
    Pedalled,
    /// [`Findings::turns_easily`]
    TurnsEasily,
    /// [`Findings::changed_gear`]
    ChangedGear,
}

impl Question {
    /// In the order in which they are asked.
    const ALL: [Self; 3] = [Self::Pedalled, Self::TurnsEasily, Self::ChangedGear];

    /// What to ask next: after `last`, or first of all. `None`: nothing more.
    /// [`Question::answer`] comes before the next one, because it can decide
    /// whether that is asked at all.
    pub fn due(found: &Findings, last: Option<Self>) -> Option<Self> {
        let mut all = Self::ALL.into_iter();
        if let Some(last) = last {
            all.find(|own| *own == last);
        }
        all.find(|own| own.comes_up(found))
    }

    /// Whether to ask this, once the ones before it are answered. A simulated
    /// rider has no legs that could tell.
    fn comes_up(self, found: &Findings) -> bool {
        match self {
            Self::Pedalled => !found.simulated && found.halt == Some(Halt::NothingCame),
            Self::TurnsEasily => !found.simulated && found.let_go != LetGo::NothingAsked,
            Self::ChangedGear => judge(found).asks_for_gear,
        }
    }

    /// To be answered with yes or no, as a screen shows it. `doubts`: the
    /// trainer has not said that it let go.
    pub fn asks(self, doubts: bool) -> Advice {
        match self {
            Self::Pedalled => Advice::new(
                "Did you turn\nthe pedals?",
                "No reading came\nfrom your trainer",
            ),
            Self::TurnsEasily => Advice {
                doubt: if doubts { DOUBT } else { "" },
                ..Advice::new(
                    "Do the pedals\nturn freely?",
                    "Turn them a few times,\nthen answer",
                )
            },
            Self::ChangedGear => Advice::new("Did you\nchange gear?", "While you pedalled faster"),
        }
    }

    /// The same in one line.
    pub fn text(self) -> &'static str {
        match self {
            Self::Pedalled => "No reading came from your trainer. Did you turn the pedals?",
            Self::TurnsEasily => "Turn the pedals a few times. Do they turn freely?",
            Self::ChangedGear => "Did you change gear while you pedalled faster?",
        }
    }

    /// Notes the answer down. `None`: there was none, or the rider is not sure.
    /// The verdict may be another one after it: [`judge`] once more, and then
    /// [`outcome`].
    pub fn answer(self, found: &mut Findings, yes: Option<bool>) {
        match self {
            Self::Pedalled => found.pedalled = yes,
            Self::TurnsEasily => found.turns_easily = yes,
            Self::ChangedGear => found.changed_gear = yes,
        }
    }
}

/// The pedals do not turn freely. This comes before anything else, and before
/// the result.
pub fn stop_pedalling() -> Advice {
    Advice {
        doubt: UNPLUG,
        ..Advice::new("Stop pedalling", "")
    }
}

/// The verdict, as a heading. `reached`: the app got a link to the trainer.
/// Without one nothing was tested, and there is no verdict.
pub fn heading(verdict: Verdict, reached: bool) -> &'static str {
    match verdict {
        _ if !reached => "Not connected",
        Verdict::Works => "Works",
        Verdict::WorksInPart => "Works in part",
        Verdict::DoesNotWork => "Does not work",
        Verdict::Unclear => "Unclear",
        Verdict::NotFinished => "Not finished",
    }
}

const FAILED: &str = "Something went wrong in the app. That is not your trainer's fault, and \
                      this test says nothing about your trainer";

/// What has come out of a check, for whoever shows it. Nobody decides anything
/// of it again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outcome {
    pub verdict: Verdict,
    /// [`heading`]
    pub heading: &'static str,
    /// The verdict in one or two plain sentences, without blame.
    pub why: String,
    /// What every part has shown. `None` if there was no link, or if nobody
    /// knows.
    pub parts: Option<[Showed; PARTS]>,
    /// How long it took to find the trainer again. It is the only number up
    /// here: one in watts would read like a mark for the trainer, and the legs
    /// have moved it as much as the trainer has. Not there if the last part says
    /// anything else than that it was found again.
    pub found_again: Option<Duration>,
    /// What the trainer said of its load at the end, or did not say. A load from
    /// before the check counts as well, which [`Findings::let_go`] leaves out.
    pub let_go: LetGo,
    /// [`Findings::turns_easily`]
    pub turns_easily: Option<bool>,
    /// [`very_last_word`]
    pub last_word: &'static str,
    /// Nothing is on the brake, by the trainer or by the rider. If not, the
    /// last word stays until the rider has read it.
    pub is_free: bool,
    /// There is a report. That of a check that failed helps to repair the app.
    pub has_report: bool,
    /// And it can be sent: it is one of a real trainer.
    pub can_send: bool,
    /// Another check may tell more.
    pub can_repeat: bool,
    /// What the gear means for that, once the rider was asked for it. Empty if
    /// it was not changed.
    pub about_gear: &'static str,
}

impl Outcome {
    /// Of a check that broke off: nobody knows what it had found, nor what is on
    /// the brake.
    pub fn cut_off() -> Self {
        let let_go = LetGo::NotConfirmed;
        Self {
            verdict: Verdict::NotFinished,
            heading: heading(Verdict::NotFinished, true),
            why: FAILED.into(),
            parts: None,
            found_again: None,
            let_go,
            turns_easily: None,
            last_word: very_last_word(let_go, None),
            is_free: false,
            has_report: false,
            can_send: false,
            can_repeat: true,
            about_gear: "",
        }
    }

    /// The reason after the questions, for whoever shows no result before them.
    pub fn why_in_the_end(&self) -> String {
        match self.about_gear {
            "" => self.why.clone(),
            ONCE_IN_ONE_GEAR => format!("{}. {ONCE_IN_ONE_GEAR}", self.why),
            own => own.into(),
        }
    }
}

/// `judged`: by the same findings.
pub fn outcome(found: &Findings, judged: &Judged) -> Outcome {
    let has_failed = found.halt == Some(Halt::Failed);
    let has_changed = found.changed_gear == Some(true);
    let let_go = match found.earlier_load {
        true => LetGo::NotConfirmed,
        false => found.let_go,
    };
    let has_report = judged.verdict != Verdict::NotFinished || has_failed;
    let was_reached = found.halt != Some(Halt::NoLink);
    Outcome {
        verdict: judged.verdict,
        heading: heading(judged.verdict, was_reached),
        why: explained(found, judged),
        parts: was_reached.then_some(judged.parts),
        found_again: match found.relinked {
            Some(Relinked::Found { in_control, .. }) if judged.parts[5] == Showed::Done => {
                Some(in_control)
            }
            _ => None,
        },
        let_go,
        turns_easily: found.turns_easily,
        last_word: very_last_word(let_go, found.turns_easily),
        is_free: found.turns_easily.unwrap_or(let_go.is_sure()),
        has_report,
        can_send: has_report && !found.simulated,
        // There is no third one for the gear.
        can_repeat: judged.repeat && !has_failed && !(has_changed && found.in_one_gear),
        about_gear: match (has_changed, found.in_one_gear) {
            (true, false) => IN_ONE_GEAR,
            (true, true) => STAYS_UNCLEAR,
            _ if judged.asks_for_gear => ONCE_IN_ONE_GEAR,
            _ => "",
        },
    }
}

/// In sentences that the result has room for: three lines, also beside the
/// doubt.
fn explained(found: &Findings, judged: &Judged) -> String {
    let has_failed = found.halt == Some(Halt::Failed);
    let has_held = found.targets.iter().any(Target::is_held);
    let own = match judged.verdict {
        Verdict::Works => {
            "It changed the load each time the app asked, let go at the end, and came back after \
             the app cut the link"
        }
        Verdict::WorksInPart => match judged.reason {
            Reason::Changed { then, .. } => match then {
                Then::NotSeen => {
                    "It changed the load each time the app asked, but it did not confirm that it \
                     let go. So the app could not test whether it comes back after the link is cut"
                }
                _ => "It changed the load each time the app asked and let go at the end",
            },
            Reason::NoTargets => {
                "The app reads your power but could not set the load: your trainer says that it \
                 takes no target power, so workouts will not steer it"
            }
            Reason::LaterNoControl(Refusal::NotPermitted) => {
                "It changed the load at all three targets, and then the app lost control. Often \
                 another app or a bike computer takes it: close it and try again"
            }
            Reason::LaterNoControl(_) | Reason::LaterNoTarget(_) => {
                "It changed the load at all three targets, but took no more from the app after that"
            }
            // Who held the one before that, the trainer or the legs, nobody has
            // seen yet.
            Reason::NoControl(Refusal::NotPermitted) if has_held => {
                "The app reads your power but could not set the load each time, because it lost \
                 control. Often another app or a bike computer takes it: close it and try again"
            }
            Reason::NoControl(_) | Reason::NoTarget(_) if has_held => {
                "The app reads your power but could not set the load each time"
            }
            Reason::NoControl(Refusal::NotPermitted) => {
                "The app reads your power but could not set the load, because it did not get \
                 control. Often another app or a bike computer holds the trainer: close it and \
                 try again"
            }
            Reason::FarOff => {
                "The app reads your power, but the load stayed far from what the app asked for"
            }
            _ => "The app reads your power but could not set the load",
        },
        Verdict::DoesNotWork => match judged.reason {
            Reason::NoPower => "The app was connected, but no power came while you pedalled",
            Reason::PowerEnded => {
                "Your trainer sent power at first, but then no more came while you pedalled"
            }
            Reason::NothingCame => "The app was connected, but nothing came while you pedalled",
            Reason::TooHard => {
                "Your trainer braked much harder than it was asked to, so the app stopped early. \
                 Please do not use it with the app for now"
            }
            // Also if it may still hold its load: that stands beside it.
            _ if found.halt == Some(Halt::LinkLost) || found.let_go == LetGo::LinkGone => {
                "The link to your trainer went and did not come back"
            }
            _ => {
                "Your trainer did not let go at the end. Please do not use it with the app for now"
            }
        },
        // Read before the question about the gear, and after it if the rider is
        // not sure.
        Verdict::Unclear if judged.asks_for_gear => {
            return "When you pedalled faster, the speed of your trainer rose much less than your \
                    rhythm, as after a change of gear"
                .into();
        }
        Verdict::Unclear if judged.repeat => {
            "This ride does not show whether your trainer changes the load"
        }
        Verdict::Unclear => "This test cannot show whether your trainer changes the load",
        Verdict::NotFinished if has_failed => FAILED,
        Verdict::NotFinished if judged.reason == Reason::NoLink => {
            "The app saw your trainer but could not connect to it. Is another app or a bike \
             computer connected to it? Close it and try again"
        }
        Verdict::NotFinished => "This is not enough to judge your trainer yet",
    };
    let because = |own: Reason| format!("The reason: {own}");
    // What the sentence has not said already.
    let reason = match (judged.verdict, judged.reason) {
        (Verdict::Works | Verdict::DoesNotWork, _) => None,
        (Verdict::NotFinished, _) if has_failed => None,
        (_, Reason::Changed { .. } | Reason::FarOff | Reason::NoTargets | Reason::NoLink) => None,
        (_, Reason::LaterNoControl(Refusal::NotPermitted)) => None,
        (_, Reason::LaterNoControl(own)) => Some(because(Reason::NoControl(own))),
        (_, Reason::LaterNoTarget(own)) => Some(because(Reason::NoTarget(own))),
        // It would be too long for the result. The report has all of it.
        (_, Reason::NoRhythm) => Some(
            "The reason: it sends no cadence and no speed, so the legs may have held the target"
                .into(),
        ),
        (_, own) => Some(because(own)),
    };
    let relinked = match found.relinked {
        Some(Relinked::NotFound) => Some(format!(
            "After the app cut the link, it did not find the trainer again within {} seconds",
            LINK_WAIT.as_secs()
        )),
        Some(Relinked::NoControl) => {
            Some("After the app cut the link, it did not get control again".into())
        }
        _ => None,
    };
    let stop = match (judged.verdict, judged.parts[4]) {
        (Verdict::Works, Showed::NotDone | Showed::StayedOff) => Some(AFTER_THE_STOP),
        _ => None,
    };
    // The last one goes with the key under it.
    let again = (judged.verdict == Verdict::Unclear && judged.repeat).then_some("Please try again");
    let [stop, again] = [stop, again].map(|own| own.map(String::from));
    let all = [Some(own.to_string()), reason, relinked, stop, again].into_iter();
    all.flatten().collect::<Vec<_>>().join(". ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::check::tests::can_show;
    use crate::check::{Rhythm, TypedModel};

    fn view(now: Now, brake: Brake) -> View {
        View {
            now,
            brake,
            part: 3,
            left: None,
            second: 65,
            asked_w: Some(150),
            power_w: None,
            rhythm: Some(Rhythm::Cadence(85.0)),
            aim: Some(Rhythm::Cadence(102.0)),
            simulated: false,
        }
    }

    const EVERY: [Now; 21] = [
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
        Now::Over,
    ];

    /// With the table of moments, which shows that the state of the brake is
    /// right, this is what the rider reads whenever something goes wrong.
    #[test]
    fn every_moment_says_what_may_be_on_the_brake() {
        for now in EVERY {
            let doubtful = advice(&view(now, Brake::Unknown));
            assert_eq!(doubtful.doubt, DOUBT, "{now:?}");
            for part in 1..=PARTS {
                let own = advice(&View {
                    part,
                    ..view(now, Brake::Unknown)
                });
                // What it does nobody knows.
                let claims = [
                    "brakes now",
                    "brakes harder",
                    "brakes less",
                    "brakes as before",
                ];
                assert!(
                    !claims.iter().any(|claim| own.said.contains(claim)),
                    "{own:?}"
                );
            }
            for brake in [Brake::Free, Brake::Loaded, Brake::Unknown] {
                let own = advice(&view(now, brake));
                let texts = [own.heading, &*own.said, own.doubt];
                assert!(!texts.iter().any(|own| own.ends_with('.')), "{own:?}");
                assert!(!own.heading.is_empty() && !own.said.is_empty(), "{now:?}");
                assert!(own.more.is_empty());
                let all = [own.heading, &*own.said].join(" ");
                // The doubt stands in its own place and nowhere else.
                assert!(!all.contains("may still brake"), "{all}");
                // Legs can hold a target that the trainer ignores.
                assert!(!all.contains("150") && !all.contains(" W"), "{all}");
                // What nobody knows is not said.
                if brake != Brake::Free {
                    assert!(!all.contains("The load is off"), "{all}");
                    assert!(!all.contains("The brake was off"), "{all}");
                    assert!(!all.contains(OFF_THE_BIKE), "{all}");
                }
            }
        }
        // One moment names the heading of the next.
        let stands = advice(&view(Now::StopPedalling, Brake::Free));
        let goes_on = advice(&view(Now::GoOn, Brake::Free));
        assert!(stands.said.contains(goes_on.heading));
        // The page for riders has the same words.
        let page = include_str!("../../../../docs/test-your-trainer.md");
        assert!(page.contains(&plain(DOUBT)));
    }

    #[test]
    fn the_last_word_follows_from_the_brake() {
        let after = Duration::from_secs(1);
        for let_go in [LetGo::NothingAsked, LetGo::Confirmed(after)] {
            assert!(!last_word(let_go).contains("may still brake"));
            assert!(very_last_word(let_go, None).contains("get off"));
        }
        for let_go in [LetGo::NotConfirmed, LetGo::LinkGone] {
            for own in [last_word(let_go), very_last_word(let_go, None)] {
                assert!(own.contains("may still brake"), "{own}");
                assert!(own.contains("unplug it"), "{own}");
            }
        }
        // The legs know better, whatever it was.
        for let_go in [LetGo::Confirmed(after), LetGo::LinkGone] {
            assert!(very_last_word(let_go, Some(false)).contains("unplug your trainer"));
            assert!(very_last_word(let_go, Some(true)).contains("get off"));
        }
    }

    #[test]
    fn what_stops_a_check_is_named_by_whoever_shows_it() {
        for (simulated, in_doubt) in [(true, false), (false, false), (true, true), (false, true)] {
            let own = before("A click", simulated, in_doubt);
            assert!(
                own.more.contains("A click stops the test at once"),
                "{own:?}"
            );
            assert_eq!(own.doubt == DOUBT, in_doubt);
            // it is said once, and nothing goes missing
            let all = plain(&format!("{}\n{}\n{}", own.said, own.more, own.doubt));
            assert_eq!(
                all.matches("unplug").count(),
                usize::from(!simulated || in_doubt)
            );
            assert_eq!(all.contains("Nothing is sent anywhere"), !simulated);
        }
        let way = |now, brake| way_to_stop("A click", &view(now, brake));
        assert_eq!(way(Now::Hold, Brake::Loaded), "A click stops it");
        // There may be nobody who could take the load away.
        let own = way(Now::Hold, Brake::Unknown);
        assert_eq!(own, "A key ends the test, not the brake");
        assert_eq!(way(Now::LettingGo, Brake::Unknown), "");
    }

    #[test]
    fn a_part_has_a_word_for_what_it_can_show_and_for_nothing_else() {
        for part in 0..PARTS {
            for own in Showed::ALL {
                let can = can_show(part + 1).contains(&own);
                assert_eq!(showed(part, own).is_empty(), !can, "{part} {own:?}");
            }
        }
    }

    #[test]
    fn a_terminal_gets_sentences_in_plain_characters() {
        let stop = advice(&view(Now::StopPedalling, Brake::Free)).said;
        let own = plain(&stop);
        assert_eq!(own, "Keep your feet still until you see \"Pedal again\".");
        assert_eq!(plain(""), "");
        assert_eq!(plain("Did it?"), "Did it?");
        // What is said in two places is the same in both.
        let twice = [stop_pedalling().heading, UNPLUG].map(plain).join(" ");
        assert_eq!(plain(STOP_AND_UNPLUG), twice);
        for own in [
            Question::Pedalled,
            Question::TurnsEasily,
            Question::ChangedGear,
        ] {
            assert!(own.asks(false).doubt.is_empty() && plain(own.text()).ends_with('?'));
        }
    }

    #[test]
    fn a_typed_model_is_asked_for_as_a_report_takes_it() {
        let is_taken = |typed: &str| TypedModel::new(typed, Some("T2 0417")).is_some();
        assert!(is_taken("Make and model"));
        assert!(ONLY_THE_MODEL.contains("40 letters"));
        assert!(is_taken(&"a".repeat(40)) && !is_taken(&"a".repeat(41)));
        assert!(ONLY_THE_MODEL.contains("not the number in the name"));
        assert!(!is_taken("T2 0417"));
    }
}
