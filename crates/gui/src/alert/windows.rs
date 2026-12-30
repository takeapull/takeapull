//! The task dialog of Windows, the only one there whose keys have names of one's own. It is in the program only with the
//! manifest that `build.rs` puts there.
use slint::winit_030::{
    WinitWindowAccessor,
    winit::raw_window_handle::{HasWindowHandle, RawWindowHandle},
};
use std::{
    ptr::null_mut,
    sync::atomic::{AtomicPtr, Ordering},
};
use windows_sys::{
    Win32::{
        Foundation::{HWND, LPARAM, S_OK, WPARAM},
        UI::{
            Controls::{
                TASKDIALOG_BUTTON, TASKDIALOGCONFIG, TDF_POSITION_RELATIVE_TO_WINDOW,
                TDF_SIZE_TO_CONTENT, TDM_CLICK_BUTTON, TDN_CREATED, TDN_DESTROYED,
                TaskDialogIndirect,
            },
            WindowsAndMessaging::{
                HWND_TOPMOST, SWP_NOMOVE, SWP_NOSIZE, SendNotifyMessageW, SetForegroundWindow,
                SetWindowPos,
            },
        },
    },
    core::HRESULT,
};

/// The number of the first key.
const FIRST: i32 = 100;

/// The dialog that stands there.
static STANDS: AtomicPtr<std::ffi::c_void> = AtomicPtr::new(null_mut());

/// `over`: a window that lies under the dialog from then on, and nobody can do anything there before the answer.
#[allow(unsafe_code)]
#[expect(clippy::disallowed_methods, reason = "this is the one place")]
pub fn show(sentence: &str, keys: &[&str], over: Option<super::Over>) -> Option<usize> {
    let wide = |own: &str| own.encode_utf16().chain([0]).collect::<Vec<_>>();
    let (title, sentence) = (wide("Take a Pull"), wide(sentence));
    let names: Vec<_> = keys.iter().copied().map(wide).collect();
    let keys: Vec<_> = names
        .iter()
        .zip(FIRST..)
        .map(|(name, id)| TASKDIALOG_BUTTON {
            nButtonID: id,
            pszButtonText: name.as_ptr(),
        })
        .collect();
    // Without a word on cancelling there is no way past the keys, as on a Mac.
    let config = TASKDIALOGCONFIG {
        cbSize: size_of::<TASKDIALOGCONFIG>() as u32,
        hwndParent: over.unwrap_or_default() as HWND,
        dwFlags: TDF_POSITION_RELATIVE_TO_WINDOW | TDF_SIZE_TO_CONTENT,
        pszWindowTitle: title.as_ptr(),
        pszMainInstruction: sentence.as_ptr(),
        cButtons: keys.len() as u32,
        pButtons: keys.as_ptr(),
        nDefaultButton: FIRST,
        pfCallback: Some(hear),
        ..Default::default()
    };
    let mut pressed = 0;
    // SAFETY: every text ends with a zero, and texts and keys are there until the dialog has gone.
    let shown = unsafe { TaskDialogIndirect(&config, &mut pressed, null_mut(), null_mut()) };
    let pressed = (shown >= 0).then_some(pressed - FIRST)?;
    usize::try_from(pressed).ok()
}

/// Once our window has gone, another program is in front, and the dialog would open behind it.
#[allow(unsafe_code)]
unsafe extern "system" fn hear(own: HWND, what: u32, _: WPARAM, _: LPARAM, _: isize) -> HRESULT {
    if what == TDN_CREATED as u32 {
        STANDS.store(own, Ordering::Relaxed);
        lift(own);
    } else if what == TDN_DESTROYED as u32 {
        let gone = null_mut();
        // another one may stand there by now
        let _ = STANDS.compare_exchange(own, gone, Ordering::Relaxed, Ordering::Relaxed);
    }
    S_OK
}

#[allow(unsafe_code)]
fn lift(own: HWND) {
    // SAFETY: a window that is no longer there makes these calls fail and nothing else.
    unsafe {
        SetWindowPos(own, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE);
        SetForegroundWindow(own);
    }
}

fn standing() -> Option<HWND> {
    let own = STANDS.load(Ordering::Relaxed);
    (!own.is_null()).then_some(own)
}

pub fn come_forward() {
    standing().into_iter().for_each(lift);
}

/// Presses the first key, without waiting for what comes of it.
#[allow(unsafe_code)]
pub fn put_away() {
    if let Some(own) = standing() {
        // SAFETY: a number goes to the dialog, or to nobody.
        unsafe { SendNotifyMessageW(own, TDM_CLICK_BUTTON as u32, FIRST as usize, 0) };
    }
}

pub fn over(window: &slint::Window) -> Option<super::Over> {
    let own = window.with_winit_window(|own| match own.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(own) => Some(own.hwnd.get()),
        _ => None,
    });
    own.flatten()
}
