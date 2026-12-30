//! The open panel of macOS, as a sheet of the window. `runModal` would wait inside the event that asks for it: the app would
//! stand still, spin its loop and not hear that it is to end.
use super::{ENDINGS, TITLE};
use block2::RcBlock;
use objc2::{MainThreadMarker, rc::Retained};
use objc2_app_kit::{NSApplication, NSModalResponse, NSModalResponseOK, NSOpenPanel};
use objc2_foundation::{NSArray, NSString};
use std::{
    cell::{Cell, RefCell},
    path::PathBuf,
};

thread_local! {
    /// The panel that stands there.
    static OPEN: RefCell<Option<Retained<NSOpenPanel>>> = const { RefCell::new(None) };
}

pub fn choose(then: impl FnOnce(Option<Vec<PathBuf>>) + 'static) {
    let Some(main) = MainThreadMarker::new() else {
        return then(None);
    };
    let panel = NSOpenPanel::openPanel(main);
    panel.setAllowsMultipleSelection(true);
    // the panel shows no title, but this
    panel.setMessage(Some(&NSString::from_str(TITLE)));
    let endings = ENDINGS.map(NSString::from_str);
    let endings = NSArray::from_retained_slice(&endings);
    // what came after this wants a type that the system knows, and it knows none of these files
    #[expect(deprecated, reason = "it takes endings")]
    panel.setAllowedFileTypes(Some(&endings));
    // the system calls it once
    let then = Cell::new(Some(then));
    let chosen = RcBlock::new(move |answer: NSModalResponse| {
        let panel = OPEN.take();
        let Some(then) = then.take() else { return };
        let files = panel.filter(|_| answer == NSModalResponseOK);
        then(Some(files.as_deref().map(files_of).unwrap_or_default()));
    });
    OPEN.set(Some(panel.clone()));
    #[expect(clippy::disallowed_methods, reason = "this is the one place")]
    match NSApplication::sharedApplication(main).keyWindow() {
        Some(window) => panel.beginSheetModalForWindow_completionHandler(&window, &chosen),
        None => panel.beginWithCompletionHandler(&chosen),
    }
}

fn files_of(panel: &NSOpenPanel) -> Vec<PathBuf> {
    let files = panel.URLs();
    let files = files.iter().filter_map(|own| own.path());
    files.map(|own| own.to_string().into()).collect()
}

/// As if somebody had thought better of it.
pub fn put_away() {
    // the panel answers at once, and takes itself out then
    let panel = OPEN.with_borrow(Clone::clone);
    if let Some(panel) = panel {
        // SAFETY: nobody is named as the one who asks
        #[expect(unsafe_code, reason = "the system takes any object there")]
        unsafe {
            panel.cancel(None);
        }
    }
}
