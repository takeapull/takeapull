//! The terminal that the app was started in, if there was one.

/// Windows opens a console for every program that is made for one, also after a double click. So this one is not, and finds
/// the console of whoever has started it by itself. That may put the console where a file or another program was to hear
/// what is said, as after `--version > file` in cmd, so whatever led there before is put back.
#[cfg(windows)]
#[allow(unsafe_code)]
pub fn find() {
    use windows_sys::Win32::{
        Storage::FileSystem::{FILE_TYPE_UNKNOWN, GetFileType},
        System::Console::{
            ATTACH_PARENT_PROCESS, AttachConsole, GetConsoleMode, GetStdHandle, STD_ERROR_HANDLE,
            STD_OUTPUT_HANDLE, SetStdHandle,
        },
    };
    // SAFETY: a handle that leads nowhere makes these calls fail and does nothing else, and `mode` is there while it is
    // written to. Nothing has been said yet, so nobody else has one of the handles. Without a console it finds none.
    unsafe {
        let ways = [STD_OUTPUT_HANDLE, STD_ERROR_HANDLE].map(|way| (way, GetStdHandle(way)));
        AttachConsole(ATTACH_PARENT_PROCESS);
        for (way, before) in ways {
            let mut mode = 0;
            let is_console = GetConsoleMode(before, &mut mode) != 0;
            if !is_console && GetFileType(before) != FILE_TYPE_UNKNOWN {
                SetStdHandle(way, before);
            }
        }
    }
}

#[cfg(not(windows))]
pub fn find() {}
