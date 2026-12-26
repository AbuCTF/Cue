//! Keeps Windows from going to sleep by itself and from turning the screen off, but only while Cue listens to a call.
//! The person can still send the PC to sleep, also by closing the lid.

use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::System::Power::{PowerClearRequest, PowerCreateRequest, PowerRequestDisplayRequired, PowerRequestSystemRequired, PowerSetRequest};
use windows::Win32::System::SystemServices::POWER_REQUEST_CONTEXT_VERSION;
use windows::Win32::System::Threading::{POWER_REQUEST_CONTEXT_SIMPLE_STRING, REASON_CONTEXT, REASON_CONTEXT_0};
use windows::core::{HSTRING, PWSTR};

/// The request to Windows, which ends when this is dropped. If Cue crashes, Windows closes what it had open, and the request with it.
struct Request(HANDLE);

// SAFETY: a handle to a kernel object can be used from any thread.
unsafe impl Send for Request {}

impl Request {
    fn new() -> windows::core::Result<Self> {
        let why = HSTRING::from("Cue is listening to a call"); // powercfg /requests shows it
        let context = REASON_CONTEXT {
            Version: POWER_REQUEST_CONTEXT_VERSION,
            Flags: POWER_REQUEST_CONTEXT_SIMPLE_STRING,
            Reason: REASON_CONTEXT_0 { SimpleReasonString: PWSTR(why.as_ptr().cast_mut()) },
        };
        // SAFETY: `why` and `context` outlive the call, which only reads them.
        let request = Self(unsafe { PowerCreateRequest(&raw const context) }?);
        // SAFETY: plain calls on the handle from above. It takes both: one for the PC, one for the screen.
        unsafe {
            PowerSetRequest(request.0, PowerRequestSystemRequired)?;
            PowerSetRequest(request.0, PowerRequestDisplayRequired)?;
        }
        Ok(request)
    }
}

impl Drop for Request {
    fn drop(&mut self) {
        // SAFETY: the handle is open, and nothing uses it afterwards. Clearing what was never set does nothing.
        unsafe {
            let _ = PowerClearRequest(self.0, PowerRequestDisplayRequired);
            let _ = PowerClearRequest(self.0, PowerRequestSystemRequired);
            let _ = CloseHandle(self.0);
        }
    }
}

/// Asks Windows when it is needed and takes it back when it isn't.
#[derive(Default)]
pub struct Awake {
    now: bool,
    request: Option<Request>, // None although it is needed, if Windows refused
}

impl Awake {
    /// `anew`: the PC was asleep, and Windows ends a request when the person sends it to sleep.
    pub fn keep(&mut self, on: bool, anew: bool) {
        if on == self.now && !(on && anew) {
            return;
        }
        self.now = on;
        self.request = None;
        if on {
            self.request = Request::new().inspect_err(|e| eprintln!("the PC may go to sleep: {e}")).ok();
        }
        if crate::TESTING {
            eprintln!("awake: {}", if self.request.is_some() { "system display" } else { "off" });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Power::{CallNtPowerInformation, SystemExecutionState};

    /// What all programs on this PC ask for together: 1 the system, 2 the display.
    fn asked() -> u32 {
        let mut state = 0u32;
        // SAFETY: it writes one number of the size given with it.
        let done = unsafe { CallNtPowerInformation(SystemExecutionState, None, 0, Some((&raw mut state).cast()), 4) };
        assert!(done.is_ok());
        state & 3
    }

    #[test]
    fn windows_is_asked_and_let_go_again() {
        let (before, mut awake) = (asked(), Awake::default());
        for _ in 0..3 {
            awake.keep(true, false);
            awake.keep(true, true);
            assert_eq!(asked(), 3);
            awake.keep(false, false);
            awake.keep(false, true);
            assert!(awake.request.is_none());
        }
        awake.keep(true, false);
        drop(awake);
        // Another program may have begun or ended a request of its own meanwhile.
        if before == 0 {
            assert_eq!(asked(), 0);
        }
    }
}
