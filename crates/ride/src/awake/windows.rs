//! A power request, as Windows calls it: `powercfg /requests` lists it with its reason. Windows also slows a program down
//! whose window nobody sees, and is asked not to.
use super::Keeps;
use std::sync::{Mutex, PoisonError};
use windows_sys::Win32::{
    Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE},
    System::{
        Power::{
            POWER_REQUEST_TYPE, PowerClearRequest, PowerCreateRequest, PowerRequestDisplayRequired,
            PowerRequestExecutionRequired, PowerRequestSystemRequired, PowerSetRequest,
        },
        Threading::{
            GetCurrentProcess, POWER_REQUEST_CONTEXT_SIMPLE_STRING,
            PROCESS_POWER_THROTTLING_CURRENT_VERSION, PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
            PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION, PROCESS_POWER_THROTTLING_STATE,
            ProcessPowerThrottling, REASON_CONTEXT, REASON_CONTEXT_0, SetProcessInformation,
        },
    },
};

/// How many ask for the full speed. It belongs to the whole program.
static HASTES: Mutex<usize> = Mutex::new(0);

/// A request of this program, for as long as this is there.
pub struct Asked {
    /// None where Windows has refused it.
    request: Option<HANDLE>,
    keeps: Keeps,
}

// SAFETY: a handle belongs to the program and not to the thread that has made it.
#[allow(unsafe_code)]
unsafe impl Send for Asked {}

#[allow(unsafe_code)]
impl Asked {
    pub fn new(keeps: Keeps) -> Self {
        let mut why: Vec<u16> = keeps.why().encode_utf16().chain([0]).collect();
        let context = REASON_CONTEXT {
            // the only version there is
            Version: 0,
            Flags: POWER_REQUEST_CONTEXT_SIMPLE_STRING,
            Reason: REASON_CONTEXT_0 {
                SimpleReasonString: why.as_mut_ptr(),
            },
        };
        // SAFETY: the reason ends with a zero, and Windows copies it.
        let request = unsafe { PowerCreateRequest(&context) };
        let request = (request != INVALID_HANDLE_VALUE && !request.is_null()).then_some(request);
        for (own, kind) in request
            .iter()
            .flat_map(|own| kinds(keeps).iter().map(move |kind| (*own, *kind)))
        {
            // SAFETY: the request has just been made. One that is refused leaves the others as they are.
            unsafe { PowerSetRequest(own, kind) };
        }
        if keeps == Keeps::App {
            hurry(|count| count + 1);
        }
        Self { request, keeps }
    }
}

impl Drop for Asked {
    #[allow(unsafe_code)]
    fn drop(&mut self) {
        if let Some(own) = self.request {
            for kind in kinds(self.keeps) {
                // SAFETY: the request is there until it is closed below.
                unsafe { PowerClearRequest(own, *kind) };
            }
            // SAFETY: nobody else has it, and this happens once.
            unsafe { CloseHandle(own) };
        }
        if self.keeps == Keeps::App {
            hurry(|count| count - 1);
        }
    }
}

fn kinds(keeps: Keeps) -> &'static [POWER_REQUEST_TYPE] {
    match keeps {
        // the second one is for computers that never quite sleep, and is refused on others
        Keeps::App => &[PowerRequestSystemRequired, PowerRequestExecutionRequired],
        Keeps::Display => &[PowerRequestDisplayRequired],
    }
}

/// Full speed and timers in time as long as anybody asks for it, and after that whatever Windows thinks best.
#[allow(unsafe_code)]
fn hurry(count: impl FnOnce(usize) -> usize) {
    let mut hastes = HASTES.lock().unwrap_or_else(PoisonError::into_inner);
    *hastes = count(*hastes);
    let both =
        PROCESS_POWER_THROTTLING_EXECUTION_SPEED | PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION;
    let state = PROCESS_POWER_THROTTLING_STATE {
        Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
        // what is said here and not in the state is never slowed down
        ControlMask: if *hastes > 0 { both } else { 0 },
        StateMask: 0,
    };
    // SAFETY: Windows only reads the state, and is told its size. An older one that does not know it refuses.
    unsafe {
        SetProcessInformation(
            GetCurrentProcess(),
            ProcessPowerThrottling,
            (&raw const state).cast(),
            size_of_val(&state) as u32,
        )
    };
}
