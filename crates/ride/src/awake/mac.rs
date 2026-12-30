//! An activity, as macOS calls it.
use super::Keeps;
use objc2::{
    rc::{Retained, autoreleasepool},
    runtime::{NSObjectProtocol, ProtocolObject},
};
use objc2_foundation::{NSActivityOptions, NSProcessInfo, NSString};

/// An activity of this program, for as long as this is there.
pub struct Asked(Retained<ProtocolObject<dyn NSObjectProtocol>>);

// SAFETY: the token is only kept and handed back. NSProcessInfo may be asked from every thread, and an activity may end
// on another one than it began on.
#[allow(unsafe_code)]
unsafe impl Send for Asked {}

impl Asked {
    pub fn new(keeps: Keeps) -> Self {
        let options = match keeps {
            // user initiated and latency critical
            Keeps::App => NSActivityOptions::UserInteractive,
            Keeps::Display => NSActivityOptions::IdleDisplaySleepDisabled,
        };
        autoreleasepool(|_| {
            let (process, reason) = (
                NSProcessInfo::processInfo(),
                NSString::from_str(keeps.why()),
            );
            Self(process.beginActivityWithOptions_reason(options, &reason))
        })
    }
}

impl Drop for Asked {
    fn drop(&mut self) {
        // SAFETY: this is what beginActivityWithOptions has given, and it is handed back once.
        #[allow(unsafe_code)]
        autoreleasepool(|_| unsafe { NSProcessInfo::processInfo().endActivity(&self.0) });
    }
}
