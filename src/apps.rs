//! A program on this PC that Cue listens to: its name, whether it is still open, and finding it again after it was closed.
//! Its name is never logged.

use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
use windows::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
use windows::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS};
use windows::Win32::System::Threading::{OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, QueryFullProcessImageNameW, WaitForSingleObject};
use windows::core::{HSTRING, PWSTR};

#[derive(Clone)]
pub struct App {
    /// As a person knows it, such as "Zoom Meetings".
    pub name: String,
    which: Which,
}

#[derive(Clone)]
enum Which {
    /// Exactly this process and never another one.
    Process(Arc<Running>),
    /// Whatever runs from this file.
    Program(PathBuf),
}

impl App {
    /// From a process number, or from the path of a program, which doesn't have to be open yet.
    pub fn new(which: &str) -> Result<Self, String> {
        if let Ok(id) = which.parse() {
            let running = Running::open(id).ok_or("there is no such process")?;
            return Ok(Self { name: running.path().map(|p| name(&p)).unwrap_or_default(), which: Which::Process(Arc::new(running)) });
        }
        let path = PathBuf::from(which);
        if !path.is_absolute() {
            return Err("--app needs a process number or the full path of a program".into());
        }
        Ok(Self { name: name(&path), which: Which::Program(path) })
    }

    /// The process to listen to, or nothing while the app is closed.
    pub fn running(&self) -> Option<Arc<Running>> {
        match &self.which {
            Which::Process(p) => (!p.ended()).then(|| p.clone()),
            Which::Program(path) => Running::open(find(path)?).filter(|p| !p.ended()).map(Arc::new),
        }
    }
}

/// A process. While this is held, Windows gives its number to no other one, even after it has ended.
pub struct Running {
    pub id: u32,
    handle: isize,
}

impl Running {
    fn open(id: u32) -> Option<Self> {
        // SAFETY: a plain call. The handle is closed once, in `drop`.
        let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE, false, id) }.ok()?;
        Some(Self { id, handle: handle.0 as isize })
    }

    fn handle(&self) -> HANDLE {
        HANDLE(self.handle as *mut _)
    }

    pub fn ended(&self) -> bool {
        // SAFETY: a plain call on a handle this value owns. It doesn't wait.
        unsafe { WaitForSingleObject(self.handle(), 0) == WAIT_OBJECT_0 }
    }

    fn path(&self) -> Option<PathBuf> {
        let (mut text, mut n) = ([0u16; 1024], 1024);
        // SAFETY: a plain call on a handle this value owns, with the size of the buffer. It sets `n` to what it wrote.
        unsafe { QueryFullProcessImageNameW(self.handle(), PROCESS_NAME_WIN32, PWSTR(text.as_mut_ptr()), &mut n) }.ok()?;
        Some(OsString::from_wide(&text[..n as usize]).into())
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        // SAFETY: opened by `open` and closed only here.
        let _ = unsafe { CloseHandle(self.handle()) };
    }
}

/// The process of this program that started the others. Windows records it together with them, and a browser plays from a child.
fn find(path: &Path) -> Option<u32> {
    let file = path.file_name()?;
    let same = |id: u32| Running::open(id).and_then(|p| p.path()).is_some_and(|p| p.as_os_str().eq_ignore_ascii_case(path));
    let ours: Vec<_> = processes().into_iter().filter(|(id, _, exe)| exe.eq_ignore_ascii_case(file) && same(*id)).map(|(id, parent, _)| (id, parent)).collect();
    first(&ours)
}

/// The first one that none of the others started.
fn first(ours: &[(u32, u32)]) -> Option<u32> {
    ours.iter().find(|(id, parent)| parent == id || !ours.iter().any(|o| o.0 == *parent)).map(|o| o.0)
}

/// Every process: its number, the number of the one that started it, and its file.
fn processes() -> Vec<(u32, u32, OsString)> {
    let mut list = vec![];
    let mut one = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
    // SAFETY: plain calls with a value whose size is given in it. The snapshot is closed here.
    unsafe {
        let Ok(all) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return list };
        let mut more = Process32FirstW(all, &mut one).is_ok();
        while more {
            let n = one.szExeFile.iter().position(|&c| c == 0).unwrap_or(one.szExeFile.len());
            list.push((one.th32ProcessID, one.th32ParentProcessID, OsString::from_wide(&one.szExeFile[..n])));
            more = Process32NextW(all, &mut one).is_ok();
        }
        let _ = CloseHandle(all);
    }
    list
}

/// The description in the program's file, or the file's name without its ending.
fn name(path: &Path) -> String {
    description(path).map(|d| d.trim().to_string()).filter(|d| !d.is_empty()).unwrap_or_else(|| path.file_stem().unwrap_or_default().to_string_lossy().into_owned())
}

fn description(path: &Path) -> Option<String> {
    let file = HSTRING::from(path.as_os_str());
    // SAFETY: `info` is as large as Windows asked for and outlives both pointers into it, and the lengths come from Windows.
    unsafe {
        let mut info = vec![0u8; GetFileVersionInfoSizeW(&file, None) as usize];
        if info.is_empty() {
            return None;
        }
        GetFileVersionInfoW(&file, None, info.len() as u32, info.as_mut_ptr().cast()).ok()?;
        let (mut at, mut n) = (std::ptr::null_mut(), 0);
        if !VerQueryValueW(info.as_ptr().cast(), &HSTRING::from(r"\VarFileInfo\Translation"), &mut at, &mut n).as_bool() || n < 4 {
            return None;
        }
        let (language, page) = (at.cast::<u16>().read_unaligned(), at.cast::<u16>().add(1).read_unaligned());
        let key = HSTRING::from(format!(r"\StringFileInfo\{language:04x}{page:04x}\FileDescription"));
        if !VerQueryValueW(info.as_ptr().cast(), &key, &mut at, &mut n).as_bool() || n == 0 {
            return None;
        }
        let text = std::slice::from_raw_parts(at.cast::<u16>(), n as usize); // counts letters, with the 0 at the end
        Some(String::from_utf16_lossy(text.split(|&c| c == 0).next()?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_process_that_started_the_others_is_taken() {
        assert_eq!(first(&[]), None);
        assert_eq!(first(&[(20, 10), (10, 4), (30, 20)]), Some(10)); // 4 is another program
        assert_eq!(first(&[(7, 7)]), Some(7));
    }

    #[test]
    fn an_app_that_has_closed_is_noticed() {
        // Waits a while on its own and shows nothing.
        let ping = PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join(r"System32\PING.EXE");
        let mut child = std::process::Command::new(&ping).args(["-n", "20", "127.0.0.1"]).stdout(std::process::Stdio::null()).spawn().unwrap();
        let app = App::new(&child.id().to_string()).unwrap();
        assert!(app.name.to_lowercase().contains("ping") && !app.name.to_lowercase().ends_with(".exe"), "{}", app.name);
        assert_eq!(app.running().map(|p| p.id), Some(child.id()));
        assert!(App::new(ping.to_str().unwrap()).unwrap().running().is_some());
        child.kill().unwrap();
        child.wait().unwrap();
        assert!(app.running().is_none());
        assert!(App::new("ping.exe").is_err() && App::new(r"C:\nowhere\nothing.exe").unwrap().running().is_none());
        assert_eq!(App::new(r"C:\nowhere\nothing.exe").unwrap().name, "nothing");
    }
}
