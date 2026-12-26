//! Which screens there are and which one Cue belongs on. Everything that decides is a plain function, because it has to be right on desks nobody here has.

use serde::{Deserialize, Serialize};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows::Win32::Devices::Display::*;
use windows::Win32::Foundation::{LPARAM, RECT};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_BINARY, RegGetValueW};
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, HSTRING, w};

/// Where the person wants Cue. Monitors go by the path Windows has for them, because a name like \\.\DISPLAY2 can go to another monitor.
#[derive(Clone, Default, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Wish {
    /// Nothing chosen yet: the main screen.
    #[default]
    Main,
    One { id: String, name: String },
    /// The screen with the window in front, but only among those that were there when this was chosen. One plugged in later may be a projector.
    Follow(Vec<String>),
}

impl Wish {
    /// Reads what was saved. Until v0.1.38 that was a name like \\.\DISPLAY2.
    pub fn saved(text: &str, all: &[Place]) -> Self {
        let old = || all.iter().find(|p| p.display == text.trim()).map(|p| Self::One { id: p.id.clone(), name: p.name.clone() });
        serde_json::from_str(text).ok().or_else(old).unwrap_or_default()
    }

    /// What the person picked from the list. None if it isn't there.
    pub fn picked(id: &str, all: &[Place]) -> Option<Self> {
        match id {
            "follow" => (all.len() > 1).then(|| Self::Follow(all.iter().map(|p| p.id.clone()).collect())),
            _ => all.iter().find(|p| p.id == id).map(|p| Self::One { id: p.id.clone(), name: p.name.clone() }),
        }
    }
}

/// A screen that Cue can be on.
#[derive(Clone, PartialEq, Debug)]
pub struct Place {
    pub id: String,
    pub display: String, // as Windows calls it today, such as \\.\DISPLAY2
    pub name: String, // for people, different for each one
    pub main: bool,
    pub all: RECT,
}

/// The screen for this wish. `now` is the one Cue is on, `front` the one the person is working on. None only if there is no screen at all.
pub fn aim<'a>(wish: &Wish, all: &'a [Place], now: &str, front: Option<&str>) -> Option<&'a Place> {
    let find = |id: &str| all.iter().find(|p| p.id == id);
    let main = || all.iter().find(|p| p.main).or(all.first());
    match wish {
        Wish::Main => main(),
        Wish::One { id, .. } => find(id).or_else(main),
        Wish::Follow(allowed) => {
            let may = |id: &str| find(id).filter(|p| allowed.contains(&p.id));
            // If none of the allowed ones is left, the main one. During a call the panel stays hidden then, until the person brings it back.
            front.and_then(may).or_else(|| may(now)).or_else(|| main().filter(|p| allowed.contains(&p.id))).or_else(|| allowed.iter().find_map(|id| find(id))).or_else(main)
        }
    }
}

/// Where to go now, or None to stay. `free`: nothing is up, or it is just being replaced by something new. `hidden`: nobody sees it, so it only gets ready.
pub fn step<'a>(wish: &Wish, all: &'a [Place], now: &str, front: Option<&str>, call: bool, hidden: bool, free: bool) -> Option<&'a Place> {
    let follows = matches!(wish, Wish::Follow(_));
    let there = all.iter().any(|p| p.id == now);
    // During a call only Follow me moves it, and only from a screen that is still there. If that is gone, the panel hides and waits for the person.
    if call && !hidden && !(follows && free && there) {
        return None;
    }
    aim(wish, all, now, front.filter(|_| free || hidden)).filter(|p| p.id != now)
}

/// How long the window in front has to be on another screen before that counts.
const SETTLED: Duration = Duration::from_secs(1);

/// The screen the person is working on.
#[derive(Default)]
pub struct Front {
    next: Option<(String, Instant)>,
    settled: Option<String>,
}

impl Front {
    /// `on`: where the window in front is right now. None if it is Cue itself, the desktop, the taskbar or the like: that changes nothing.
    pub fn see(&mut self, on: Option<String>, at: Instant) -> Option<&str> {
        self.next = match (on, self.next.take()) {
            (Some(id), Some((before, since))) if id == before => Some((id, since)),
            (Some(id), _) => Some((id, at)),
            (None, _) => None,
        };
        if let Some((id, since)) = &self.next && at.duration_since(*since) >= SETTLED {
            self.settled = Some(id.clone());
        }
        self.settled.as_deref()
    }

    pub fn screen(&self) -> Option<&str> {
        self.settled.as_deref()
    }
}

/// Whether the next view may take the panel to another screen. What is being read never moves, also not when something is added to it.
pub fn is_new(up: (&str, &str), next: (&str, &str)) -> bool {
    let answers = ["ask", "answer", "unknown", "figure", "offline", "problem"];
    match up.0 {
        "" | "rest" => true,
        "ask" => next.0 != "ask" && answers.contains(&next.0),
        _ => answers.contains(&next.0) && (up.0, up.1) != next,
    }
}

/// The screen with the biggest part of a window. None if it is on none.
fn most(all: &[Place], r: RECT) -> Option<&Place> {
    let shared = |p: &Place| i64::from((r.right.min(p.all.right) - r.left.max(p.all.left)).max(0)) * i64::from((r.bottom.min(p.all.bottom) - r.top.max(p.all.top)).max(0));
    all.iter().filter(|p| shared(p) > 0).max_by_key(|p| shared(p))
}

/// The windows that belong to Windows itself: the desktop and the taskbars.
const SHELL: [&str; 4] = ["Progman", "WorkerW", "Shell_TrayWnd", "Shell_SecondaryTrayWnd"];

/// Where the window in front is. None if it doesn't count.
pub fn in_front(all: &[Place]) -> Option<String> {
    if let Some(fake) = fake() {
        return fake.front;
    }
    // SAFETY: plain calls that only read, into values of the size given with them. A window that has just gone is allowed.
    unsafe {
        let hwnd = GetForegroundWindow();
        let (mut process, mut r, mut class, mut cloaked) = (0, RECT::default(), [0u16; 32], 0u32);
        GetWindowThreadProcessId(hwnd, Some(&mut process));
        let n = GetClassNameW(hwnd, &mut class) as usize;
        let _ = DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, (&raw mut cloaked).cast(), size_of::<u32>() as u32);
        let aside = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) & (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE).0 as isize != 0;
        let counts = process != 0 && process != GetCurrentProcessId() && !aside && cloaked == 0 && IsWindowVisible(hwnd).as_bool() && !IsIconic(hwnd).as_bool();
        if !counts || SHELL.contains(&String::from_utf16_lossy(&class[..n]).as_str()) || GetWindowRect(hwnd, &mut r).is_err() {
            return None;
        }
        most(all, r).map(|p| p.id.clone())
    }
}

/// For the list: from left to right, and from top to bottom. A chosen one that isn't connected comes last. Nothing if there is no choice to make.
pub fn rows(wish: &Wish, all: &[Place]) -> Option<serde_json::Value> {
    let gone = match wish {
        Wish::One { id, name } if all.iter().all(|p| p.id != *id) => Some(serde_json::json!({ "id": id, "name": name, "main": false, "size": "", "gone": true })),
        _ => None,
    };
    let main = all.iter().find(|p| p.main).map(|p| p.id.as_str());
    let chosen = match wish {
        Wish::Main => main,
        Wish::One { id, .. } => Some(id.as_str()),
        Wish::Follow(_) => Some("follow"),
    };
    let there = all.iter().map(|p| serde_json::json!({ "id": p.id, "name": p.name, "main": p.main, "size": format!("{} × {}", p.all.right - p.all.left, p.all.bottom - p.all.top), "gone": false }));
    (all.len() > 1 || gone.is_some()).then(|| serde_json::json!({ "screens": there.chain(gone.clone()).collect::<Vec<_>>(), "chosen": chosen }))
}

/// What the files screen and the menu say about it. None if there is only one screen.
pub fn said(wish: &Wish, all: &[Place], now: &str) -> Option<String> {
    let on = |id: &str| all.iter().find(|p| p.id == id).map(|p| p.name.clone());
    match wish {
        _ if all.len() < 2 => None,
        Wish::Follow(_) => Some("Follow me".into()),
        Wish::One { id, .. } if on(id).is_some() => on(id),
        _ => on(now),
    }
}

/// Equal names get numbers, from left to right. `found`: the display, the monitor's own name if it has one, and whether it is the laptop's.
fn names(found: &[(Option<String>, bool)]) -> Vec<String> {
    let plain: Vec<String> = found.iter().enumerate().map(|(i, (name, laptop))| match name.as_deref().map(str::trim) {
        _ if *laptop => "Laptop screen".into(),
        Some(name) if !name.is_empty() => name.to_string(),
        _ => format!("Screen {}", i + 1),
    }).collect();
    plain.iter().enumerate().map(|(i, name)| {
        let same = |range: &[String]| range.iter().filter(|x| *x == name).count();
        if same(&plain) > 1 { format!("{name} {}", same(&plain[..=i])) } else { name.clone() }
    }).collect()
}

/// One of the displays that make up the desktop.
pub struct Screen {
    pub name: String, // \\.\DISPLAY1
    pub main: bool,
    pub all: RECT,
    pub work: RECT,
    pub dpi: u32,
}

pub fn screens() -> Vec<Screen> {
    unsafe extern "system" fn add(monitor: HMONITOR, _: HDC, _: *mut RECT, list: LPARAM) -> BOOL {
        // SAFETY: `list` is the vector below, which outlives the call.
        let list = unsafe { &mut *(list.0 as *mut Vec<Screen>) };
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        let (mut x, mut y) = (96, 96);
        // SAFETY: the size above says that this is the longer structure.
        unsafe {
            if GetMonitorInfoW(monitor, (&raw mut info).cast()).as_bool() {
                let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut x, &mut y);
                let name = String::from_utf16_lossy(&info.szDevice).trim_end_matches('\0').to_string();
                // Only in a test: as if the display were scaled. The page has to be told with a flag for its browser.
                let x = crate::test_switch("CUE_SCALE").map_or(x, |s| (s * 96.0) as u32);
                list.push(Screen { name, main: info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY != 0, all: info.monitorInfo.rcMonitor, work: info.monitorInfo.rcWork, dpi: x });
            }
        }
        true.into()
    }
    if let Some(fake) = fake().filter(|f| !f.screens.is_empty()) {
        return fake.screens.iter().map(FakeScreen::real).collect();
    }
    let mut list: Vec<Screen> = vec![];
    // SAFETY: the callback only runs during this call.
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(add), LPARAM((&raw mut list) as isize));
    }
    list
}

/// All screens with their names, from left to right.
pub fn places() -> Vec<Place> {
    let mut all = screens();
    all.sort_by_key(|s| (s.all.left, s.all.top));
    let known = targets().unwrap_or_default();
    let found: Vec<_> = all.iter().map(|s| known.iter().find(|t| t.display == s.name).map_or((None, false), |t| (Some(t.name.clone()), t.laptop))).collect();
    let names = names(&found);
    // If Windows won't say which monitor it is, its display has to do.
    all.into_iter().zip(names).map(|(s, name)| Place { id: monitor_in(&known, &s.name).map_or_else(|| s.name.clone(), |path| path.clone() + &maker(&path, &known)), display: s.name, name, main: s.main, all: s.all }).collect()
}

/// The chosen display, or the main one if that display is gone.
pub fn pick_screen(name: &str) -> Option<Screen> {
    let mut all = screens();
    let at = all.iter().position(|s| s.name == name).or_else(|| all.iter().position(|s| s.main))?;
    Some(all.swap_remove(at))
}

/// A monitor, and the display it shows.
struct Target {
    display: String,
    path: String,
    name: String,
    laptop: bool,
}

/// The monitors in use. None if Windows won't say, or if one of them can't be read.
fn targets() -> Option<Vec<Target>> {
    if let Some(fake) = fake().filter(|f| !f.screens.is_empty()) {
        return Some(fake.screens.iter().map(|s| Target { display: format!(r"\\.\{}", s.id), path: s.id.clone(), name: s.name.clone(), laptop: s.laptop }).collect());
    }
    let (paths, _) = active_paths()?;
    let read = |p: &DISPLAYCONFIG_PATH_INFO| {
        let mut source = DISPLAYCONFIG_SOURCE_DEVICE_NAME::default();
        source.header = DISPLAYCONFIG_DEVICE_INFO_HEADER { r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME, size: size_of_val(&source) as u32, adapterId: p.sourceInfo.adapterId, id: p.sourceInfo.id };
        let mut target = DISPLAYCONFIG_TARGET_DEVICE_NAME::default();
        target.header = DISPLAYCONFIG_DEVICE_INFO_HEADER { r#type: DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME, size: size_of_val(&target) as u32, adapterId: p.targetInfo.adapterId, id: p.targetInfo.id };
        // SAFETY: each header says which structure it begins and how long that is.
        let done = unsafe { DisplayConfigGetDeviceInfo(&raw mut source.header) == 0 && DisplayConfigGetDeviceInfo(&raw mut target.header) == 0 };
        let text = |s: &[u16]| String::from_utf16_lossy(s).trim_end_matches('\0').to_string();
        let inside = [DISPLAYCONFIG_OUTPUT_TECHNOLOGY_INTERNAL, DISPLAYCONFIG_OUTPUT_TECHNOLOGY_LVDS, DISPLAYCONFIG_OUTPUT_TECHNOLOGY_DISPLAYPORT_EMBEDDED, DISPLAYCONFIG_OUTPUT_TECHNOLOGY_UDI_EMBEDDED];
        done.then(|| Target { display: text(&source.viewGdiDeviceName), path: text(&target.monitorDevicePath), name: text(&target.monitorFriendlyDeviceName), laptop: inside.contains(&target.outputTechnology) })
    };
    paths.iter().map(read).collect()
}

/// What Windows calls the monitor that shows this display. More than one if it is duplicated.
fn monitor_in(all: &[Target], display: &str) -> Option<String> {
    let mut paths = all.iter().filter(|t| t.display == display).map(|t| Some(t.path.as_str()).filter(|p| !p.is_empty())).collect::<Option<Vec<_>>>()?;
    paths.sort_unstable();
    Some(paths.join(" ")).filter(|x| !x.is_empty())
}

/// Tells two monitors of the same model apart that are plugged into the same socket one after the other: Windows' path is the same for both.
/// Empty if Windows has nothing about it. Read once for each monitor, until it is unplugged.
fn maker(path: &str, known: &[Target]) -> String {
    static READ: Mutex<Vec<(String, String)>> = Mutex::new(vec![]);
    let mut all = READ.lock().unwrap();
    all.retain(|(p, _)| known.iter().any(|t| t.path == *p));
    if let Some((_, unit)) = all.iter().find(|(p, _)| p == path) {
        return unit.clone();
    }
    let unit = read_maker(path);
    if !unit.is_empty() {
        all.push((path.into(), unit.clone()));
    }
    unit
}

fn read_maker(path: &str) -> String {
    let Some(place) = path.strip_prefix(r"\\?\DISPLAY#").and_then(|p| p.rsplit_once("#{")).map(|(p, _)| p.replace('#', r"\")) else { return String::new() };
    let (key, mut data) = (HSTRING::from(format!(r"SYSTEM\CurrentControlSet\Enum\DISPLAY\{place}\Device Parameters")), [0u8; 512]);
    let mut size = data.len() as u32;
    // SAFETY: a plain call that only reads, into a buffer of the size given with it.
    let read = unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, &key, w!("EDID"), RRF_RT_REG_BINARY, None, Some(data.as_mut_ptr().cast()), Some(&mut size)) };
    if read.is_ok() { unit(&data[..size as usize]) } else { String::new() }
}

/// What makes one monitor different from the next in the data it says about itself (EDID): maker, model, number and week, and the serial number if it has one as text.
/// Not the rest, which some monitors change with their settings.
fn unit(edid: &[u8]) -> String {
    let Some(first) = edid.get(..128) else { return String::new() };
    let serial = first[54..126].as_chunks::<18>().0.iter().find(|d| d[..4] == [0, 0, 0, 0xff]).map_or(&[][..], |d| &d[5..]);
    format!("|{}", first[8..18].iter().chain(serial).map(|b| format!("{b:02x}")).collect::<String>())
}

pub fn monitor_behind(display: &str) -> Option<String> {
    let found = monitor_in(&targets()?, display)?;
    Some(if crate::window::pretended_moved() { format!("{found} another") } else { found })
}

/// What one active display shows.
struct Source {
    adapter: (u32, i32),
    id: u32,
    at: Option<(i32, i32)>, // its place on the desktop, if Windows says
}

/// True if two displays show the same picture, or if that can't be ruled out. Windows duplicates in two ways: one adapter sends
/// the same source to two displays, or two sources have the same place on the desktop, also on different adapters.
fn same_picture(all: &[Source]) -> bool {
    all.is_empty() || all.len() > 1 && all.iter().enumerate().any(|(i, a)| a.at.is_none() || all[..i].iter().any(|b| a.at == b.at || (a.adapter, a.id) == (b.adapter, b.id)))
}

/// True if two displays show the same picture, or if Windows won't say. A copy for a projector isn't a capture,
/// so the privacy setting doesn't cover it.
pub fn copied() -> bool {
    if crate::window::pretended_copied() {
        return true;
    }
    let Some((paths, modes)) = active_paths() else { return true };
    let all: Vec<_> = paths
        .iter()
        .map(|p| {
            let (adapter, id) = ((p.sourceInfo.adapterId.LowPart, p.sourceInfo.adapterId.HighPart), p.sourceInfo.id);
            // Found by name and not by the path's index, whose layout depends on a flag that some builds are said to leave out.
            let mode = modes.iter().find(|m| m.infoType == DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE && (m.adapterId.LowPart, m.adapterId.HighPart) == adapter && m.id == id);
            // SAFETY: the mode was just checked to be a source mode.
            Source { adapter, id, at: mode.map(|m| unsafe { m.Anonymous.sourceMode.position }).map(|at| (at.x, at.y)) }
        })
        .collect();
    same_picture(&all)
}

/// The displays in use, or None if Windows won't say, for example in the middle of a change or in a remote session.
fn active_paths() -> Option<(Vec<DISPLAYCONFIG_PATH_INFO>, Vec<DISPLAYCONFIG_MODE_INFO>)> {
    let ask = QDC_ONLY_ACTIVE_PATHS | QDC_VIRTUAL_MODE_AWARE;
    let (mut paths, mut modes) = (0, 0);
    // SAFETY: the buffers have the sizes Windows asked for.
    unsafe {
        GetDisplayConfigBufferSizes(ask, &mut paths, &mut modes).ok().ok()?;
        let mut p = vec![DISPLAYCONFIG_PATH_INFO::default(); paths as usize];
        let mut m = vec![DISPLAYCONFIG_MODE_INFO::default(); modes as usize];
        QueryDisplayConfig(ask, &mut paths, p.as_mut_ptr(), &mut modes, m.as_mut_ptr(), None).ok().ok()?;
        p.truncate(paths as usize);
        m.truncate(modes as usize);
        Some((p, m))
    }
}

/// For tests: a desk with other screens than this PC has. Set with a word to the menu, so never in Cue.exe.
#[derive(Clone, Default, Deserialize)]
pub struct Fake {
    /// Empty: the real ones, and only `front` is made up.
    #[serde(default)]
    screens: Vec<FakeScreen>,
    front: Option<String>,
}

#[derive(Clone, Deserialize)]
struct FakeScreen {
    id: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    laptop: bool,
    #[serde(default)]
    main: bool,
    at: [i32; 4], // left, top, width, height
    #[serde(default)]
    work: Option<[i32; 4]>, // without the taskbar
    dpi: u32,
}

impl FakeScreen {
    fn real(&self) -> Screen {
        let rect = |[left, top, w, h]: [i32; 4]| RECT { left, top, right: left + w, bottom: top + h };
        Screen { name: format!(r"\\.\{}", self.id), main: self.main, all: rect(self.at), work: rect(self.work.unwrap_or(self.at)), dpi: self.dpi }
    }
}

static FAKE: Mutex<Option<Fake>> = Mutex::new(None);

fn fake() -> Option<Fake> {
    if crate::TESTING { FAKE.lock().unwrap().clone() } else { None }
}

/// True if other screens are there now, not only another window in front.
pub fn pretend(text: &str) -> bool {
    let Ok(new) = serde_json::from_str::<Fake>(text) else { return false };
    let mut now = FAKE.lock().unwrap();
    let ids = |f: &Fake| f.screens.iter().map(|s| (s.id.clone(), s.main, s.at)).collect::<Vec<_>>();
    let changed = now.as_ref().map(ids).unwrap_or_default() != ids(&new);
    *now = Some(new);
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(id: &str, main: bool, [left, top, w, h]: [i32; 4]) -> Place {
        Place { id: id.into(), display: format!("D-{id}"), name: id.to_uppercase(), main, all: RECT { left, top, right: left + w, bottom: top + h } }
    }

    /// A laptop, a screen above it, one on the left with negative coordinates that stands upright, and a projector.
    fn desk() -> Vec<Place> {
        vec![at("left", false, [-1440, -400, 1440, 2560]), at("laptop", true, [0, 0, 2880, 1800]), at("above", false, [100, -1440, 2560, 1440]), at("projector", false, [2880, 0, 1920, 1080])]
    }

    fn follow(ids: &[&str]) -> Wish {
        Wish::Follow(ids.iter().map(|x| x.to_string()).collect())
    }

    fn one(id: &str) -> Wish {
        Wish::One { id: id.into(), name: id.to_uppercase() }
    }

    fn go(wish: &Wish, all: &[Place], now: &str, front: &str, (call, hidden, free): (bool, bool, bool)) -> String {
        step(wish, all, now, Some(front).filter(|x| !x.is_empty()), call, hidden, free).map_or("stays".into(), |p| p.id.clone())
    }

    const IN_CALL: (bool, bool, bool) = (true, false, true);
    const READING: (bool, bool, bool) = (true, false, false);
    const HIDDEN: (bool, bool, bool) = (true, true, true);
    const SETUP: (bool, bool, bool) = (false, false, false);

    #[test]
    fn follow_me_goes_where_the_person_works_but_not_while_they_read() {
        let (all, wish) = (desk(), follow(&["left", "laptop", "above"]));
        for front in ["left", "above"] {
            assert_eq!(go(&wish, &all, "laptop", front, IN_CALL), front);
            assert_eq!(go(&wish, &all, "laptop", front, READING), "stays");
            assert_eq!(go(&wish, &all, "laptop", front, SETUP), "stays");
        }
        assert_eq!(go(&wish, &all, "above", "above", IN_CALL), "stays");
        assert_eq!(go(&wish, &all, "above", "", IN_CALL), "stays"); // the desktop is in front: no reason to go back to the main one
    }

    #[test]
    fn a_screen_plugged_in_later_is_never_used_by_itself() {
        let (all, wish) = (desk(), follow(&["left", "laptop", "above"]));
        for now in ["left", "laptop", "above"] {
            for how in [IN_CALL, READING, HIDDEN, SETUP] {
                assert_ne!(go(&wish, &all, now, "projector", how), "projector", "{now} {how:?}");
            }
        }
        let anew = Wish::picked("follow", &all).unwrap();
        assert_eq!(go(&anew, &all, "laptop", "projector", IN_CALL), "projector"); // once the person has picked Follow me with it there
        assert_eq!(go(&Wish::Main, &all, "laptop", "projector", IN_CALL), "stays"); // before any choice: the main one
        assert_eq!(go(&one("laptop"), &all, "laptop", "projector", IN_CALL), "stays");
    }

    #[test]
    fn a_screen_that_is_gone_never_sends_the_panel_to_another_one_during_a_call() {
        let without = |id: &str| desk().into_iter().filter(|p| p.id != id).collect::<Vec<_>>();
        for wish in [follow(&["laptop", "above"]), one("above")] {
            assert_eq!(go(&wish, &without("above"), "above", "laptop", IN_CALL), "stays"); // the window hides it, and the person brings it back
            assert_eq!(go(&wish, &without("above"), "above", "laptop", HIDDEN), "laptop"); // where it comes back then
            assert_eq!(go(&wish, &without("above"), "above", "", SETUP), "laptop"); // no call: Cue must not get lost
        }
        assert_eq!(go(&one("above"), &desk(), "laptop", "", SETUP), "above"); // it is back
        assert_eq!(go(&one("above"), &desk(), "laptop", "", IN_CALL), "stays");
    }

    #[test]
    fn with_none_of_its_screens_left_it_ends_on_the_main_one() {
        let all = [at("projector", true, [0, 0, 1920, 1080])];
        assert_eq!(go(&follow(&["left", "laptop"]), &all, "laptop", "projector", IN_CALL), "stays");
        assert_eq!(go(&follow(&["left", "laptop"]), &all, "laptop", "projector", HIDDEN), "projector"); // only once the person brings it back
        assert_eq!(aim(&Wish::Main, &[], "", None), None);
    }

    #[test]
    fn a_window_counts_after_a_second_in_front() {
        let (mut front, start) = (Front::default(), Instant::now());
        let mut see = |on: &str, ms: u64| front.see(Some(on.to_string()).filter(|x| !x.is_empty()), start + Duration::from_millis(ms)).map(str::to_string);
        assert_eq!([see("a", 0), see("a", 900)], [None, None]);
        assert_eq!(see("a", 1000).as_deref(), Some("a"));
        assert_eq!([see("b", 1200), see("b", 2100)], [Some("a".into()), Some("a".into())]); // only passing by
        assert_eq!(see("a", 2200).as_deref(), Some("a"));
        assert_eq!([see("b", 2400), see("", 2600), see("b", 3500)], [Some("a".into()), Some("a".into()), Some("a".into())]); // the taskbar in between: it begins again
        assert_eq!(see("b", 4500).as_deref(), Some("b"));
        assert_eq!(see("", 9000).as_deref(), Some("b"));
    }

    #[test]
    fn a_window_is_where_most_of_it_is() {
        let (all, on) = (desk(), |left, top, right, bottom| most(&desk(), RECT { left, top, right, bottom }).map(|p| p.id.clone()));
        assert_eq!(on(-8, -8, 2888, 1808).as_deref(), Some("laptop")); // maximized, a little over every edge
        assert_eq!(on(-1000, 100, 200, 900).as_deref(), Some("left"));
        assert_eq!(on(500, -900, 1500, 300).as_deref(), Some("above"));
        assert_eq!(on(9000, 0, 9500, 300), None);
        assert_eq!(on(-32000, -32000, -31840, -31972), None); // where Windows keeps minimized ones
        assert!(all.iter().all(|p| most(&all, p.all).map(|x| &x.id) == Some(&p.id)));
    }

    #[test]
    fn what_is_being_read_stays_and_a_new_answer_goes_along() {
        assert!(is_new(("rest", ""), ("answer", "a")) && is_new(("", ""), ("files", "")) && is_new(("rest", ""), ("paused", "")));
        assert!(is_new(("ask", ""), ("answer", "a")) && is_new(("answer", "a"), ("answer", "b")) && is_new(("copied", ""), ("answer", "a")));
        assert!(!is_new(("answer", "a"), ("answer", "a"))); // a second answer was added to it
        assert!(!is_new(("ask", ""), ("ask", "")));
        for next in ["more", "copied", "lost", "nosound", "listen", "screens", "rest"] {
            assert!(!is_new(("answer", "a"), (next, "")), "{next}");
        }
        assert!(!is_new(("files", ""), ("files", "")) && !is_new(("files", ""), ("facts", "")));
    }

    #[test]
    fn every_screen_has_a_name_of_its_own() {
        let found = |all: &[(&str, bool)]| names(&all.iter().map(|(n, l)| (Some(n.to_string()), *l)).collect::<Vec<_>>());
        assert_eq!(found(&[("DELL U2720Q", false), ("", true), ("DELL U2720Q", false)]), ["DELL U2720Q 1", "Laptop screen", "DELL U2720Q 2"]);
        assert_eq!(found(&[("", false), ("BenQ", false), (" ", false)]), ["Screen 1", "BenQ", "Screen 3"]);
        assert_eq!(names(&[(None, false)]), ["Screen 1"]);
    }

    #[test]
    fn a_choice_is_kept_by_the_monitor_and_the_old_file_is_still_read() {
        let all = desk();
        for id in ["above", "follow"] {
            let wish = Wish::picked(id, &all).unwrap();
            assert_eq!(Wish::saved(&serde_json::to_string(&wish).unwrap(), &all), wish);
        }
        assert_eq!(Wish::saved("D-above", &all), one("above")); // as v0.1.38 wrote it
        assert_eq!([Wish::saved("", &all), Wish::saved("D-gone", &all), Wish::saved("{", &all)], [Wish::Main, Wish::Main, Wish::Main]);
        assert_eq!((Wish::picked("nothing", &all), Wish::picked("follow", &all[..1])), (None, None));
    }

    #[test]
    fn the_list_says_what_is_chosen_and_what_is_missing() {
        let all = desk();
        assert_eq!(rows(&Wish::Main, &all).unwrap()["chosen"], "laptop");
        assert_eq!(rows(&follow(&["left"]), &all).unwrap()["chosen"], "follow");
        assert_eq!(rows(&Wish::Main, &all).unwrap()["screens"][1], serde_json::json!({ "id": "laptop", "name": "LAPTOP", "main": true, "size": "2880 × 1800", "gone": false }));
        assert!(rows(&Wish::Main, &all[1..2]).is_none() && said(&Wish::Main, &all[1..2], "laptop").is_none()); // nothing to choose
        let lost = rows(&one("tv"), &all[1..2]).unwrap();
        assert_eq!((lost["screens"][1]["gone"].as_bool(), lost["chosen"].as_str()), (Some(true), Some("tv")));
        assert_eq!([said(&one("above"), &all, "laptop"), said(&one("tv"), &all, "laptop"), said(&follow(&[]), &all, "laptop")].map(Option::unwrap), ["ABOVE", "LAPTOP", "Follow me"]);
    }

    #[test]
    fn two_monitors_of_the_same_model_are_told_apart() {
        let screen = |number: u8, serial: &[u8], setting: u8| {
            let mut edid = vec![0u8; 256];
            (edid[8], edid[12], edid[24], edid[200]) = (0x10, number, setting, setting);
            edid[72..77].copy_from_slice(&[0, 0, 0, 0xff, 0]);
            edid[77..77 + serial.len()].copy_from_slice(serial);
            unit(&edid)
        };
        assert_ne!(screen(1, b"", 0), screen(2, b"", 0));
        assert_ne!(screen(0, b"ABC1", 0), screen(0, b"ABC2", 0)); // many only have it as text
        assert_eq!(screen(1, b"ABC1", 0), screen(1, b"ABC1", 9)); // a setting was changed on it
        assert_eq!([unit(&[]), unit(&[1; 60]), read_maker("nonsense")], ["", "", ""]);
    }

    /// The real desk of this PC, whatever it is: reading it must work, and quickly, because it happens five times a second.
    #[test]
    fn this_desk_can_be_read() {
        let begun = Instant::now();
        let all = places();
        assert!(begun.elapsed() < Duration::from_millis(500), "{:?}", begun.elapsed());
        assert_eq!(all.iter().filter(|p| p.main).count(), 1);
        let known = targets().unwrap_or_default();
        assert!(known.iter().filter(|t| !t.path.is_empty()).all(|t| !read_maker(&t.path).is_empty()), "a monitor says nothing about itself");
        assert!(all.iter().all(|p| !p.id.is_empty() && !p.name.is_empty() && p.display.starts_with(r"\\.\")));
        let _ = in_front(&all);
    }

    fn on(adapter: u32, id: u32, at: Option<(i32, i32)>) -> Source {
        Source { adapter: (adapter, 0), id, at }
    }

    const LEFT: Option<(i32, i32)> = Some((0, 0));
    const RIGHT: Option<(i32, i32)> = Some((2560, 0));

    #[test]
    fn extended_displays_are_safe() {
        assert!(!same_picture(&[on(1, 0, LEFT)]));
        assert!(!same_picture(&[on(1, 1, RIGHT), on(1, 0, LEFT)]));
        assert!(!same_picture(&[on(1, 0, LEFT), on(2, 0, RIGHT)])); // the same number on another adapter
        assert!(!same_picture(&[on(1, 0, LEFT), on(1, 1, RIGHT), on(1, 2, Some((-1920, 300)))]));
    }

    #[test]
    fn both_kinds_of_duplicate_are_seen() {
        assert!(same_picture(&[on(1, 0, LEFT), on(1, 0, LEFT)]));
        assert!(same_picture(&[on(1, 0, LEFT), on(1, 0, RIGHT)])); // one source, whatever the places say
        assert!(same_picture(&[on(1, 0, LEFT), on(1, 1, LEFT)]));
        assert!(same_picture(&[on(1, 0, LEFT), on(2, 0, LEFT)]));
    }

    #[test]
    fn two_of_three_displays_are_enough() {
        assert!(same_picture(&[on(1, 0, LEFT), on(1, 1, RIGHT), on(2, 0, RIGHT)]));
        assert!(same_picture(&[on(1, 0, LEFT), on(1, 1, RIGHT), on(2, 0, LEFT)]));
    }

    #[test]
    fn not_knowing_counts_as_a_duplicate() {
        assert!(same_picture(&[]));
        assert!(same_picture(&[on(1, 0, LEFT), on(1, 1, None)]));
        assert!(!same_picture(&[on(1, 0, None)])); // nothing it could be a copy of
    }
}
