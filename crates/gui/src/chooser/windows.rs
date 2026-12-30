//! The open dialog of Windows. This is the old call for it, which shows the present dialog.
use super::{ENDINGS, FILES, TITLE};
use std::{os::windows::ffi::OsStringExt, path::PathBuf};
use windows_sys::Win32::{
    Foundation::HWND,
    UI::Controls::Dialogs::{
        CommDlgExtendedError, GetOpenFileNameW, OFN_ALLOWMULTISELECT, OFN_EXPLORER,
        OFN_FILEMUSTEXIST, OFN_HIDEREADONLY, OFN_NOCHANGEDIR, OPENFILENAMEW,
    },
};

/// Room for the paths of some thousand files.
const ROOM: usize = 1 << 18;

/// `over`: a window that lies under the dialog from then on, and nobody can do anything there before the answer.
#[allow(unsafe_code)]
pub fn choose(over: Option<crate::alert::Over>) -> Option<Vec<PathBuf>> {
    let endings = ENDINGS.map(|own| format!("*.{own}")).join(";");
    let wide = |own: &str| own.encode_utf16().chain([0]).collect::<Vec<_>>();
    let (title, filter) = (wide(TITLE), wide(&format!("{FILES}\0{endings}\0")));
    let mut files = vec![0_u16; ROOM];
    let mut dialog = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: over.unwrap_or_default() as HWND,
        lpstrFilter: filter.as_ptr(),
        lpstrFile: files.as_mut_ptr(),
        nMaxFile: ROOM as u32,
        lpstrTitle: title.as_ptr(),
        Flags: OFN_ALLOWMULTISELECT
            | OFN_EXPLORER
            | OFN_FILEMUSTEXIST
            | OFN_HIDEREADONLY
            | OFN_NOCHANGEDIR,
        ..Default::default()
    };
    // SAFETY: every text ends with a zero, the last one of a row with two, and all of them and the room for the files are
    // there until the dialog has gone.
    #[expect(clippy::disallowed_methods, reason = "this is the one place")]
    let chosen = unsafe { GetOpenFileNameW(&mut dialog) };
    if chosen != 0 {
        return Some(paths(&files));
    }
    // SAFETY: it only says what was wrong with the last dialog of this thread.
    let error = unsafe { CommDlgExtendedError() };
    (error == 0).then(Vec::new)
}

/// One file is its path. Several are their folder and then their names, with a zero after each.
fn paths(files: &[u16]) -> Vec<PathBuf> {
    let words = files
        .split(|own| *own == 0)
        .take_while(|own| !own.is_empty());
    let mut words = words.map(|own| PathBuf::from(std::ffi::OsString::from_wide(own)));
    let Some(first) = words.next() else {
        return Vec::new();
    };
    let names: Vec<_> = words.map(|own| first.join(own)).collect();
    if names.is_empty() { vec![first] } else { names }
}
