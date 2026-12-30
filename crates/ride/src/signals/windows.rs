//! Windows tells the end of a session only to the windows of a program, also of
//! one in a terminal: whatever has loaded the library for windows hears nothing
//! of it there. So there is a window that nobody sees, with a thread of its own:
//! it holds the end up while the trainer lets go, and nothing else waits for it.

use std::cell::RefCell;
use std::convert::Infallible;
use std::ptr::{null, null_mut};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

use takeapull_core::text;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, MSG, RegisterClassW,
    WM_ENDSESSION, WNDCLASSW,
};
use windows_sys::core::{PCWSTR, w};

const CLASS: PCWSTR = w!("TakeAPullEndOfSession");
/// After 5 s Windows takes a window for one that hangs, and asks the user about
/// it.
const HOLDS_UP: Duration = Duration::from_millis(4500);

/// The end of the session waits for as long as this is there, up to
/// [`HOLDS_UP`].
pub struct Session {
    told: UnboundedReceiver<()>,
    _holds: Sender<Infallible>,
}

/// Whom the window tells, and what ends when nobody has to be waited for.
type Tells = (UnboundedSender<()>, Receiver<Infallible>);

thread_local! {
    /// That of the window of this thread.
    static TELLS: RefCell<Option<Tells>> = const { RefCell::new(None) };
}

impl Session {
    pub fn new() -> Self {
        let (tells, told) = unbounded_channel();
        let (holds, ends) = channel();
        // It ends with the program.
        std::thread::spawn(move || {
            TELLS.set(Some((tells, ends)));
            if let Err(error) = listen() {
                text::note(format!("The end of the session will not be heard: {error}"));
            }
        });
        Self {
            told,
            _holds: holds,
        }
    }

    pub async fn ends(&mut self) {
        if self.told.recv().await.is_none() {
            std::future::pending().await
        }
    }
}

#[allow(unsafe_code)]
fn listen() -> std::io::Result<()> {
    // SAFETY: with no name this is the program itself, which stays.
    let program = unsafe { GetModuleHandleW(null()) };
    let class = WNDCLASSW {
        style: 0,
        lpfnWndProc: Some(hears),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: program,
        hIcon: null_mut(),
        hCursor: null_mut(),
        hbrBackground: null_mut(),
        lpszMenuName: null(),
        lpszClassName: CLASS,
    };
    // SAFETY: Windows copies the class, and its name ends with a zero. A second
    // one of the same name is refused, and the first does the same.
    unsafe { RegisterClassW(&class) };
    // One that belongs to no other window, or it would not be told. It is never
    // shown.
    // SAFETY: the class is there, and nothing here is handed over but its name.
    let window = unsafe {
        CreateWindowExW(
            0,
            CLASS,
            CLASS,
            0,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            program,
            null(),
        )
    };
    if window.is_null() {
        return Err(std::io::Error::last_os_error());
    }
    let mut message = MSG::default();
    // SAFETY: the message is ours, and the window belongs to this thread.
    while unsafe { GetMessageW(&mut message, null_mut(), 0, 0) } > 0 {
        // SAFETY: as above.
        unsafe { DispatchMessageW(&message) };
    }
    Ok(())
}

/// Everything that Windows says to the window. It is asked first whether the
/// session may end, and says yes as every window does.
#[allow(unsafe_code)]
extern "system" fn hears(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // Zero: it goes on after all, because another program has said no.
    if message == WM_ENDSESSION && w != 0 {
        TELLS.with_borrow(|own| {
            if let Some((tells, ends)) = own
                && tells.send(()).is_ok()
            {
                let _ = ends.recv_timeout(HOLDS_UP);
            }
        });
        return 0;
    }
    // SAFETY: just what Windows has said.
    unsafe { DefWindowProcW(window, message, w, l) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;
    use tokio::time::timeout;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        FindWindowExW, GetWindowThreadProcessId, SendMessageW, WM_QUERYENDSESSION,
    };

    /// The window of this program.
    #[allow(unsafe_code)]
    fn window() -> Option<HWND> {
        let mut own = null_mut();
        loop {
            // SAFETY: only looked for by the name of the class.
            own = unsafe { FindWindowExW(null_mut(), own, CLASS, null()) };
            let mut program = 0;
            // SAFETY: a window that has gone meanwhile leaves the number as it is.
            unsafe { GetWindowThreadProcessId(own, &mut program) };
            if own.is_null() || program == std::process::id() {
                return (!own.is_null()).then_some(own);
            }
        }
    }

    /// As Windows does it, and how long that takes.
    fn says(message: u32, w: WPARAM) -> (LRESULT, Duration) {
        let begun = Instant::now();
        let own = window().unwrap();
        // SAFETY: the window belongs to this program, and gets no pointer.
        #[allow(unsafe_code)]
        let answer = unsafe { SendMessageW(own, message, w, 0) };
        (answer, begun.elapsed())
    }

    #[tokio::test]
    async fn the_end_of_the_session_is_told_and_waits() {
        let mut session = Session::new();
        while window().is_none() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        // It may end, and does not after all.
        assert_eq!(says(WM_QUERYENDSESSION, 0).0, 1);
        assert_eq!(says(WM_ENDSESSION, 0).0, 0);
        let short = Duration::from_millis(200);
        assert!(timeout(short, session.ends()).await.is_err());

        // It ends, and waits for the trainer.
        let system = std::thread::spawn(|| says(WM_ENDSESSION, 1).1);
        session.ends().await;
        tokio::time::sleep(short).await;
        assert!(!system.is_finished());
        drop(session);
        let took = system.join().unwrap();
        assert!((short..HOLDS_UP).contains(&took), "{took:?}");
        // Nobody has to be waited for any more.
        assert!(says(WM_ENDSESSION, 1).1 < HOLDS_UP);
    }
}
