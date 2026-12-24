//! Copies an answer for the person. It stays out of Windows' clipboard history and off their other devices.

use std::time::Duration;
use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL};
use windows::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, RegisterClipboardFormatW, SetClipboardData};
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, HWND_MESSAGE, WINDOW_EX_STYLE, WINDOW_STYLE};
use windows::core::{PCWSTR, w};

const TEXT: u32 = 13; // CF_UNICODETEXT

/// Microsoft's names, from "Cloud Clipboard and Clipboard History Formats". The first one alone is enough, the others say it once more.
const PRIVATE: [PCWSTR; 3] = [w!("ExcludeClipboardContentFromMonitorProcessing"), w!("CanIncludeInClipboardHistory"), w!("CanUploadToCloudClipboard")];

/// Replaces what is on the clipboard. False if another app keeps it busy, and then nothing has changed.
pub fn copy(text: &str) -> bool {
    let text: Vec<u8> = text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
    // SAFETY: plain calls. The window is one for messages only, which can never be seen, and it ends here, on the thread that made it.
    unsafe {
        let Ok(owner) = CreateWindowExW(WINDOW_EX_STYLE(0), w!("STATIC"), None, WINDOW_STYLE(0), 0, 0, 0, 0, Some(HWND_MESSAGE), None, None, None) else { return false };
        let open = (0..10).any(|i| {
            if i > 0 {
                std::thread::sleep(Duration::from_millis(10));
            }
            OpenClipboard(Some(owner)).is_ok()
        });
        // The marks first: without them the text doesn't go there at all.
        let done = open && EmptyClipboard().is_ok() && PRIVATE.iter().all(|&name| put(RegisterClipboardFormatW(name), &[0; 4])) && put(TEXT, &text);
        if open {
            let _ = CloseClipboard();
        }
        let _ = DestroyWindow(owner);
        done
    }
}

/// Only while the clipboard is open.
fn put(format: u32, bytes: &[u8]) -> bool {
    // SAFETY: the memory is as long as what goes into it. Windows owns it if it takes it, otherwise it is freed here.
    unsafe {
        let Ok(memory) = GlobalAlloc(GMEM_MOVEABLE, bytes.len()) else { return false };
        let to = GlobalLock(memory).cast::<u8>();
        if !to.is_null() {
            to.copy_from_nonoverlapping(bytes.as_ptr(), bytes.len());
            let _ = GlobalUnlock(memory);
        }
        let taken = format != 0 && !to.is_null() && SetClipboardData(format, Some(HANDLE(memory.0))).is_ok();
        if !taken {
            let _ = GlobalFree(Some(HGLOBAL(memory.0)));
        }
        taken
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::DataExchange::{EnumClipboardFormats, GetClipboardData, GetClipboardFormatNameW};
    use windows::Win32::System::StationsAndDesktops::*;

    /// The person's own clipboard is never touched: this starts the test below in a process of its own.
    #[test]
    fn a_copy_stays_out_of_the_history() {
        let out = std::process::Command::new(std::env::current_exe().unwrap()).args(["--exact", "clipboard::tests::on_a_clipboard_of_its_own", "--ignored", "--nocapture"]).output().unwrap();
        let said = String::from_utf8_lossy(&out.stdout);
        assert!(out.status.success() && said.contains("1 passed"), "{said} {}", String::from_utf8_lossy(&out.stderr));
    }

    /// Every window station has its own clipboard. This one is made here and is gone when the process ends.
    #[test]
    #[ignore = "started by the test above"]
    fn on_a_clipboard_of_its_own() {
        // SAFETY: plain calls, with buffers of the sizes given.
        unsafe {
            let before = GetProcessWindowStation().unwrap();
            let own = CreateWindowStationW(None, 0, 0x37f, None).unwrap(); // every right on a window station
            SetProcessWindowStation(own).unwrap();
            let desktop = CreateDesktopW(w!("cue-test"), None, None, DESKTOP_CONTROL_FLAGS(0), 0x01ff, None).unwrap();
            SetThreadDesktop(desktop).unwrap();
            assert!(GetProcessWindowStation().unwrap() == own && own != before); // or it would be the person's clipboard

            assert!(copy("Runway is 21 months – at “today’s” burn. (deck)"));
            assert!(copy("99.9 % (deck)")); // once more, over the first one
            OpenClipboard(None).unwrap();
            let (mut names, mut format) = (vec![], EnumClipboardFormats(0));
            while format != 0 {
                let mut name = [0u16; 80];
                let n = GetClipboardFormatNameW(format, &mut name) as usize;
                names.push(if n == 0 { format.to_string() } else { String::from_utf16_lossy(&name[..n]) });
                format = EnumClipboardFormats(format);
            }
            let text = PCWSTR(GlobalLock(HGLOBAL(GetClipboardData(TEXT).unwrap().0)).cast()).to_string().unwrap();
            for name in &PRIVATE[1..] {
                let value = GetClipboardData(RegisterClipboardFormatW(*name)).unwrap();
                assert_eq!(*GlobalLock(HGLOBAL(value.0)).cast::<u32>(), 0);
            }
            CloseClipboard().unwrap();
            assert_eq!(text, "99.9 % (deck)");
            assert_eq!(names[..4], ["ExcludeClipboardContentFromMonitorProcessing", "CanIncludeInClipboardHistory", "CanUploadToCloudClipboard", "13"], "{names:?}");
        }
    }
}
