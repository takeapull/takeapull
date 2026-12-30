//! The alert of macOS.
use block2::RcBlock;
use objc2::{MainThreadMarker, rc::Retained};
use objc2_app_kit::{
    NSAlert, NSAlertFirstButtonReturn, NSApplication, NSApplicationActivationOptions,
    NSApplicationActivationPolicy, NSModalResponse, NSRunningApplication,
};
use objc2_foundation::NSString;
use std::cell::{Cell, RefCell};

thread_local! {
    /// The question that stands on the window.
    static OPEN: RefCell<Option<Retained<NSAlert>>> = const { RefCell::new(None) };
}

pub fn show(sentence: &str, keys: &[&str], _: Option<super::Over>) -> Option<usize> {
    let main = MainThreadMarker::new()?;
    // before the window there is no application yet that could come to the front
    let app = NSApplication::sharedApplication(main);
    app.setActivationPolicy(NSApplicationActivationPolicy::Regular);
    app.activate();
    let alert = made(main, sentence, keys);
    #[expect(clippy::disallowed_methods, reason = "this is the one place")]
    let pressed = alert.runModal();
    which(pressed)
}

fn made(main: MainThreadMarker, sentence: &str, keys: &[&str]) -> Retained<NSAlert> {
    let alert = NSAlert::new(main);
    alert.setMessageText(&NSString::from_str(sentence));
    for key in keys {
        alert.addButtonWithTitle(&NSString::from_str(key));
    }
    alert
}

fn which(pressed: NSModalResponse) -> Option<usize> {
    usize::try_from(pressed - NSAlertFirstButtonReturn).ok()
}

/// As a sheet of the window, which goes on under it, and `then` hears which key was pressed. `runModal` would wait inside the
/// event that asks for it: the app would stand still, spin its loop and not hear that it is to end.
pub fn show_beside(sentence: &str, keys: &[&str], then: impl FnOnce(Option<usize>) + 'static) {
    let window = MainThreadMarker::new().and_then(|main| {
        let app = NSApplication::sharedApplication(main);
        Some((main, app.keyWindow().or_else(|| app.mainWindow())?))
    });
    let Some((main, window)) = window else {
        return then(show(sentence, keys, None));
    };
    let alert = made(main, sentence, keys);
    // the system calls it once
    let then = Cell::new(Some(then));
    let pressed = RcBlock::new(move |pressed: NSModalResponse| {
        OPEN.take();
        if let Some(then) = then.take() {
            then(which(pressed));
        }
    });
    OPEN.set(Some(alert.clone()));
    #[expect(clippy::disallowed_methods, reason = "this is the one place")]
    alert.beginSheetModalForWindow_completionHandler(&window, Some(&pressed));
}

/// Since macOS 14 no app takes the front by itself: the one that has it lets the other one have it. One that has lost it meanwhile
/// has nothing to give.
pub fn give_way(process: u32) {
    let other = i32::try_from(process).ok();
    let other = other.and_then(NSRunningApplication::runningApplicationWithProcessIdentifier);
    let own = MainThreadMarker::new().map(NSApplication::sharedApplication);
    if let (Some(own), Some(other)) = (own.filter(|own| own.isActive()), other) {
        own.yieldActivationToApplication(&other);
        other.activateWithOptions(NSApplicationActivationOptions::ActivateAllWindows);
    }
}

pub fn come_forward() {
    if let Some(main) = MainThreadMarker::new() {
        NSApplication::sharedApplication(main).activate();
    }
}

pub fn put_away() {
    // the sheet answers at once, and takes itself out then
    let alert = OPEN.with_borrow(Clone::clone);
    let Some(alert) = alert else { return };
    let sheet = alert.window();
    if let Some(window) = sheet.sheetParent() {
        window.endSheet_returnCode(&sheet, NSAlertFirstButtonReturn);
    }
}
