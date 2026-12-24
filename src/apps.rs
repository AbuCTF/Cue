//! A program on this PC that Cue listens to: its name, whether it is still open, and finding it again after it was closed.
//! And the list of those that play sound, to pick one from. Their names are never logged.

use serde_json::{Value, json};

use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
use windows::Win32::Media::Audio::*;
use windows::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
use windows::Win32::System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx};
use windows::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS};
use windows::Win32::System::Threading::{OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, QueryFullProcessImageNameW, WaitForSingleObject};
use windows::core::{HSTRING, Interface, PWSTR};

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
    /// Whatever runs from this file, as `id` writes it.
    Program(String),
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
        Ok(Self { name: name(&path), which: Which::Program(id(&path)) })
    }

    /// Saved by `save`. The name comes along, because the file may not be there while an app is being updated.
    pub fn saved(text: &str) -> Option<Self> {
        let saved: Value = serde_json::from_str(text).ok()?;
        Some(Self { name: saved["name"].as_str()?.into(), which: Which::Program(saved["id"].as_str()?.into()) })
    }

    pub fn save(&self) -> String {
        json!({ "id": self.id(), "name": self.name }).to_string()
    }

    /// The same after a restart. Empty for a single process, which can't be found again.
    pub fn id(&self) -> &str {
        match &self.which {
            Which::Process(_) => "",
            Which::Program(id) => id,
        }
    }

    /// The process to listen to, or nothing while the app is closed.
    pub fn running(&self) -> Option<Arc<Running>> {
        match &self.which {
            Which::Process(p) => (!p.ended()).then(|| p.clone()),
            Which::Program(id) => Running::open(find(id)?).filter(|p| !p.ended()).map(Arc::new),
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

/// A program by its file, however it is written. An app from the Store lies in a folder with its version in the name, and that part is left
/// out, or an update would make it another app: Name_1.2.3_x64__maker.
fn id(path: &Path) -> String {
    let text = path.to_string_lossy().to_lowercase();
    let Some((before, after)) = text.split_once(r"\windowsapps\") else { return text };
    let Some((folder, file)) = after.split_once('\\') else { return text.clone() };
    match (folder.split_once('_'), folder.rsplit_once('_')) {
        (Some((name, _)), Some((_, maker))) => format!(r"{before}\windowsapps\{name}__{maker}\{file}"),
        _ => text.clone(),
    }
}

/// The process of this program that started the others. Windows records it together with them, and a browser plays from a child.
fn find(which: &str) -> Option<u32> {
    let file = which.rsplit('\\').next()?;
    let same = |process: u32| Running::open(process).and_then(|p| p.path()).is_some_and(|p| id(&p) == which);
    let ours: Vec<_> = processes().into_iter().filter(|(id, _, exe)| exe.eq_ignore_ascii_case(file) && same(*id)).map(|(id, parent, _)| (id, parent)).collect();
    first(&ours)
}

/// Windows can record a single app since Windows 11 and Server 2022.
pub fn supported() -> bool {
    windows_version::OsVersion::current().build >= 20348
}

/// An app in the list, in the order it turned up. It keeps its place for as long as the list is open.
#[derive(Clone, PartialEq, Debug)]
pub struct Row {
    pub id: String,
    pub name: String,
    pub state: &'static str, // "playing", "quiet" or "closed"
}

impl Row {
    pub fn view(&self) -> Value {
        json!({ "id": self.id, "name": self.name, "state": self.state })
    }

    pub fn app(&self) -> App {
        App { name: self.name.clone(), which: Which::Program(self.id.clone()) }
    }
}

/// The list as it was, with what is there now: nothing moves, new ones come at the end, and what is gone counts as closed. The chosen app is always in it.
pub fn update(mut rows: Vec<Row>, now: Vec<Row>, chosen: Option<&App>) -> Vec<Row> {
    for row in &mut rows {
        row.state = now.iter().find(|n| n.id == row.id).map_or("closed", |n| n.state);
    }
    for new in now {
        if !rows.iter().any(|r| r.id == new.id) {
            rows.push(new);
        }
    }
    if let Some(app) = chosen.filter(|a| !a.id().is_empty()) {
        let open = app.running().is_some();
        match rows.iter_mut().find(|r| r.id == app.id()) {
            // Open, but without a sound so far: Windows doesn't list it then.
            Some(row) if row.state == "closed" && open => row.state = "quiet",
            Some(_) => {}
            None => rows.insert(0, Row { id: app.id().into(), name: app.name.clone(), state: if open { "quiet" } else { "closed" } }),
        }
    }
    rows
}

/// The programs that have opened a sound output, on any speaker. Windows lists the process that plays, which is often a helper.
/// The names of those in `known` are taken from there, because reading one opens the program's file.
pub fn playing(known: &[Row]) -> Vec<Row> {
    let (all, mut rows) = (processes(), Vec::<Row>::new());
    for (process, plays) in sessions().unwrap_or_default() {
        let Some(path) = owner(process, &all).and_then(Running::open).and_then(|p| p.path()) else { continue };
        let (id, state) = (id(&path), if plays { "playing" } else { "quiet" });
        match rows.iter_mut().find(|r| r.id == id) {
            Some(row) if plays => row.state = state,
            Some(_) => {}
            None => rows.push(Row { name: known.iter().find(|r| r.id == id).map_or_else(|| name(&path), |r| r.name.clone()), id, state }),
        }
    }
    rows
}

/// Each process that has opened a sound output, and whether it plays right now. Without Windows' own sounds and Cue itself.
fn sessions() -> windows::core::Result<Vec<(u32, bool)>> {
    let mut found = vec![];
    // SAFETY: plain COM calls on objects this function owns. Starting COM again on a thread that has it changes nothing.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let speakers = devices.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
        for i in 0..speakers.GetCount()? {
            let Ok(list) = speakers.Item(i).and_then(|d| d.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None)).and_then(|m| m.GetSessionEnumerator()) else { continue };
            for n in 0..list.GetCount()? {
                let Ok(session) = list.GetSession(n).and_then(|s| s.cast::<IAudioSessionControl2>()) else { continue };
                let process = session.GetProcessId().unwrap_or(0);
                if process != 0 && process != std::process::id() && session.IsSystemSoundsSession() != windows::Win32::Foundation::S_OK {
                    found.push((process, session.GetState().is_ok_and(|s| s == AudioSessionStateActive)));
                }
            }
        }
    }
    Ok(found)
}

const HELPER: &str = "msedgewebview2.exe"; // the browser inside other apps, such as Teams

/// The app that a process belongs to: up through the processes of the same program, and through the browser that other apps have inside.
/// Nothing if only that browser is left, because "WebView2" says nothing to a person.
fn owner(process: u32, all: &[(u32, u32, OsString)]) -> Option<u32> {
    let find = |id: u32| all.iter().find(|p| p.0 == id);
    let mut at = find(process)?;
    for _ in 0..20 {
        let up = find(at.1).filter(|p| p.0 != at.0);
        let helper = at.2.eq_ignore_ascii_case(HELPER);
        match up {
            Some(p) if helper || p.2.eq_ignore_ascii_case(&at.2) => at = p,
            _ => return (!helper).then_some(at.0),
        }
    }
    None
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
    fn a_sound_belongs_to_the_app_that_a_person_knows() {
        let all: Vec<_> = [(4, 0, "System"), (10, 4, "explorer.exe"), (20, 10, "chrome.exe"), (21, 20, "Chrome.exe"), (30, 10, "ms-teams.exe"), (31, 30, "msedgewebview2.exe"), (32, 31, "msedgewebview2.exe"), (41, 999, "msedgewebview2.exe"), (50, 50, "odd.exe")]
            .map(|(id, up, exe)| (id, up, OsString::from(exe)))
            .into();
        assert_eq!([21, 20, 32, 41, 50, 7].map(|id| owner(id, &all)), [Some(20), Some(20), Some(30), None, Some(50), None]);
    }

    #[test]
    fn an_update_from_the_store_is_still_the_same_app() {
        let at = |v: &str| id(Path::new(&format!(r"C:\Program Files\WindowsApps\MSTeams_{v}_x64__8wekyb3d8bbwe\ms-teams.exe")));
        assert_eq!(at("24.1.2.3"), at("25.9.0.1"));
        assert_ne!(at("24.1.2.3"), id(Path::new(r"C:\Program Files\WindowsApps\Other_1.0_x64__8wekyb3d8bbwe\ms-teams.exe")));
        assert_eq!(id(Path::new(r"C:\Zoom\Zoom.exe")), r"c:\zoom\zoom.exe");
    }

    #[test]
    fn the_list_never_moves_and_always_has_the_chosen_app() {
        let row = |id: &str, state| Row { id: id.into(), name: id.to_uppercase(), state };
        let rows = update(vec![], vec![row("zoom", "quiet"), row("chrome", "playing")], None);
        let rows = update(rows, vec![row("vlc", "playing"), row("chrome", "quiet")], None);
        assert_eq!(rows, [row("zoom", "closed"), row("chrome", "quiet"), row("vlc", "playing")]);
        let gone = App::saved(r#"{"id":"c:\\nowhere\\nothing.exe","name":"Nothing"}"#).unwrap();
        let rows = update(vec![], vec![row("zoom", "quiet")], Some(&gone));
        assert_eq!((rows[0].name.as_str(), rows[0].state, rows.len()), ("Nothing", "closed", 2));
        assert_eq!(App::saved(&gone.save()).unwrap().id(), gone.id());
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
