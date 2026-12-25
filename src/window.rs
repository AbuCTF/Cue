//! The panel's window: only you see it, it never takes the keyboard, and what is there of it is never bigger than the panel.

use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering::Relaxed};
use std::time::{Duration, Instant};
use windows::Win32::Devices::Display::*;
use windows::Win32::Foundation::{COLORREF, HANDLE, HWND, LPARAM, LRESULT, POINT, RECT, WAIT_ABANDONED, WAIT_OBJECT_0, WPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::{CLSCTX_ALL, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoCreateInstance, CoInitializeEx, CoTaskMemFree};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::System::Threading::{CreateEventW, CreateMutexW, GetCurrentProcessId, GetCurrentThreadId, INFINITE, ResetEvent, SetEvent, WaitForSingleObject};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{FOS_ALLOWMULTISELECT, FOS_DONTADDTORECENT, FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, DefSubclassProc, FileOpenDialog, IFileOpenDialog, RemoveWindowSubclass, SIGDN_FILESYSPATH, SetWindowSubclass};
use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForMonitor, GetDpiForWindow, MDT_EFFECTIVE_DPI, SetProcessDpiAwarenessContext};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, HSTRING, PCWSTR, w};

pub struct Panel {
    hwnd: isize,
    state: &'static Mutex<State>, // one panel, for as long as the app runs
}

/// Where the panel hangs. Zoom, Teams and Meet put a bar of their own at the top centre while the screen is shared.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Side {
    Left,
    #[default]
    Middle,
    Right,
    /// In the middle, but under the bar, because there is no room beside it.
    Below,
}

impl Side {
    pub fn name(self) -> &'static str {
        ["left", "middle", "right", "below"][self as usize]
    }

    pub fn named(name: &str) -> Option<Self> {
        [Self::Left, Self::Middle, Self::Right, Self::Below].into_iter().find(|s| s.name() == name)
    }

    /// One step to the left or the right.
    pub fn next(self, right: bool) -> Self {
        match (self, right) {
            (Self::Left, true) | (Self::Right, false) => Self::Middle,
            (_, true) => Self::Right,
            (_, false) => Self::Left,
        }
    }
}

// All before the display's scaling. The bar's size is a guess: nobody has measured it in a real call yet.
const HALF_BAR: i32 = 320;
const BAR_HEIGHT: i32 = 56;
const GAP: i32 = 16;
/// Stays free at the edge of the screen, for the buttons of the window there.
const BUTTONS: i32 = 150;
/// The least room beside the bar that is of any use.
const LEAST: i32 = 300;
/// The page leaves this much around the panel for its shadow.
const SHADOW: i32 = 8;

/// How the panel should be. Any thread may change it, but only the window's own thread acts on it. The lock is never held while
/// Windows is asked to do something, because Windows may wait for that thread, which may be waiting for the lock.
#[derive(Clone, Default)]
struct State {
    size: (i32, i32), // as the page measures it, before the display's scaling
    room: i32, // the window is always at least this wide and cut to `size`, so the page's text stays on its pixels. 0 for no cut
    wanted: bool,
    moved: bool, // not wanted because the screen changed, not because the person hid it
    screen: String, // the display's name, or empty for the main one
    call: Option<Monitors>, // where the panel was when the call began, or when it was last brought back
    side: Side, // where the page has drawn it for, so the window moves only once the page has
    typing: bool, // a setup screen is up: it can be clicked and typed into
    clicks: bool, // the list of apps is up during a call: it can be clicked, but the keyboard stays where it is
    changes: u32,
}

/// Tells the window's thread that the state has changed. wParam is 1 to raise the panel.
const PLACE: u32 = WM_APP + 1;

/// Asks the window's thread to take the keyboard, if the person is still where they opened Cue: in front of the window in wParam, at the time in lParam.
/// Posted, so it comes after what was sent.
const TAKE: u32 = WM_APP + 2;

/// The last window in front that belongs to somebody else. It gets the keyboard back.
static OTHER: AtomicIsize = AtomicIsize::new(0);

impl Panel {
    /// Takes over a window that has never been shown. Called on the thread that made it.
    pub fn new(hwnd: HWND, screen: String) -> Self {
        let state: &'static _ = Box::leak(Box::new(Mutex::new(State { size: (122, 5), room: ROOM, wanted: true, moved: false, screen, call: None, side: Side::Middle, typing: false, clicks: false, changes: 0 })));
        // SAFETY: plain calls on a window this app owns. The state is never freed, so `on_message` can always read it.
        unsafe {
            let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            // Layered from the start and always solid, because only a layered window can let the mouse through. The page's own see-through parts stay.
            let more = AWAY | (WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST).0 as isize;
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, (style | more) & !(WS_EX_APPWINDOW.0 as isize));
            let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA);
            let _ = SetWindowSubclass(hwnd, Some(on_message), 1, &raw const *state as usize);
        }
        Self { hwnd: hwnd.0 as isize, state }
    }

    /// Changes the state and has the panel placed: at once on the window's own thread, and without waiting on any other. Windows
    /// delivers this ahead of what is queued, just as it does for a call that waits.
    fn change(&self, raise: bool, what: impl FnOnce(&mut State)) {
        {
            let mut s = self.state.lock().unwrap();
            what(&mut s);
            s.changes += 1;
        }
        // SAFETY: a plain call on a window this app owns.
        let _ = unsafe { SendNotifyMessageW(self.hwnd(), PLACE, WPARAM(raise.into()), LPARAM(0)) };
    }

    pub fn hwnd(&self) -> HWND {
        HWND(self.hwnd as *mut _)
    }

    /// Setup screens can be clicked, and need the keyboard then. During a call the panel can never take it, and the mouse passes through.
    /// True if that has changed something.
    pub fn typing(&self, on: bool, clicks: bool) -> bool {
        let changes = {
            let s = self.state.lock().unwrap();
            (s.typing, s.clicks) != (on, clicks)
        };
        if changes {
            self.change(false, |s| (s.typing, s.clicks) = (on, clicks));
        }
        changes
    }

    /// Takes the keyboard for the setup screens. Only after `may_take_keyboard` said yes. Windows can refuse, and that is the end of it.
    pub fn take_keyboard(&self) {
        take(self.hwnd());
    }

    /// Whether it is really there right now.
    pub fn visible(&self) -> bool {
        shown(self.hwnd())
    }

    /// The same as `take_keyboard` when Cue opens, but only if the person has gone nowhere else since `opened`.
    pub fn take_keyboard_since(&self, opened: Opening) {
        // SAFETY: a plain call on a window this app owns.
        let _ = unsafe { PostMessageW(Some(self.hwnd()), TAKE, WPARAM(opened.front as usize), LPARAM(opened.tick as isize)) };
    }

    /// Gives the keyboard back when a call starts, if the panel has it.
    pub fn give_back(&self) {
        let other = HWND(OTHER.load(Relaxed) as *mut _);
        // SAFETY: plain calls. Windows checks whether the other window still exists.
        unsafe {
            if front() == self.hwnd && IsWindowVisible(other).as_bool() && !IsIconic(other).as_bool() {
                let _ = SetForegroundWindow(other);
            }
        }
    }

    pub fn resize(&self, w: i32, h: i32, side: Side) {
        self.change(false, |s| (s.size, s.side) = ((w.clamp(1, 2000), h.clamp(1, 1200)), side));
    }

    /// Where the page should draw it if the person wants it there, and how wide it may get. Nothing if it has all the room it needs.
    /// The setup screens are always in the middle, because they are wider and there is no call yet.
    pub fn room(&self, wish: Side) -> (Side, Option<i32>) {
        let s = self.state.lock().unwrap().clone();
        let beside = if s.typing || s.clicks || wish == Side::Middle { None } else { pick_screen(&s.screen).map(|x| x.beside()) };
        match beside {
            None => (Side::Middle, None),
            Some(room) if room < LEAST || wish == Side::Below => (Side::Below, None),
            Some(room) => (wish, Some(room)),
        }
    }

    /// The monitor that the panel is on, as Windows calls it.
    pub fn monitor(&self) -> Option<String> {
        let name = self.state.lock().unwrap().screen.clone();
        pick_screen(&name).and_then(|s| monitor_behind(&s.name))
    }

    /// For a window without a page, which is always exactly as wide as what it shows.
    fn no_room(&self) {
        self.state.lock().unwrap().room = 0;
    }

    /// Raised once each time an answer appears, never in a loop: another app keeps its own panel at the top of the screen.
    pub fn raise(&self, busy: bool) {
        self.change(busy, |_| {});
    }

    pub fn hidden(&self) -> bool {
        !self.state.lock().unwrap().wanted
    }

    /// Whether the panel is really there, not only wanted.
    pub fn seen(&self) -> bool {
        shown(self.hwnd())
    }

    /// True if Cue hid the panel itself, because the screen changed during a call.
    pub fn moved(&self) -> bool {
        self.state.lock().unwrap().moved
    }

    /// Goes to the next display and returns its name.
    pub fn next_screen(&self) -> String {
        let (all, now) = (screens(), self.state.lock().unwrap().screen.clone());
        let at = all.iter().position(|x| x.name == now).or_else(|| all.iter().position(|x| x.main)).unwrap_or(0);
        let next = all.get((at + 1) % all.len().max(1)).map(|x| x.name.clone()).unwrap_or_default();
        let here = Monitors::now(&next);
        self.change(true, |s| {
            s.call = s.call.is_some().then_some(here);
            s.screen = next.clone();
        });
        next
    }

    /// True if another app fills the panel's display: slides, a video, a full-screen call.
    pub fn full_screen(&self) -> bool {
        let Some(screen) = pick_screen(&self.state.lock().unwrap().screen) else { return false };
        // SAFETY: plain calls that only read.
        unsafe {
            let front = GetForegroundWindow();
            let (mut r, mut class) = (RECT::default(), [0u16; 32]);
            let n = GetClassNameW(front, &mut class) as usize;
            let desktop = ["Progman", "WorkerW"].contains(&String::from_utf16_lossy(&class[..n]).as_str());
            !desktop && GetWindowRect(front, &mut r).is_ok() && r.left <= screen.all.left && r.top <= screen.all.top && r.right >= screen.all.right && r.bottom >= screen.all.bottom && !IsZoomed(front).as_bool()
        }
    }

    pub fn toggle(&self) {
        let screen = self.state.lock().unwrap().screen.clone();
        let here = Monitors::now(&screen);
        self.change(true, |s| {
            (s.wanted, s.moved) = (!s.wanted, false);
            s.call = s.call.is_some().then_some(here); // brought back here on purpose
        });
    }

    /// Cue was started a second time. That brings back a panel the person hid, but not one that Cue hid because the screen changed.
    /// False if it stays hidden.
    pub fn bring_back(&self) -> bool {
        let screen = self.state.lock().unwrap().screen.clone();
        let here = Monitors::now(&screen);
        let mut back = false;
        self.change(true, |s| back = s.bring_back(here));
        back
    }

    /// During a call the panel never turns up on another monitor by itself. It stays hidden until the person brings it back.
    pub fn call(&self, on: bool) {
        let screen = self.state.lock().unwrap().screen.clone();
        let here = Monitors::now(&screen);
        self.change(false, |s| s.call = on.then_some(here));
    }

    /// Called a few times a second, for a screen that was just copied to a projector or changed its size.
    pub fn check(&self) {
        let (safe, shown, s) = (!exposed(), shown(self.hwnd()), self.state.lock().unwrap().clone());
        if shown && (!safe || s.moved()) || !shown && s.wanted && safe {
            self.change(false, |_| {});
        }
    }
}

/// Runs on the window's own thread. Windows can let another change in while it works, so it ends only when the newest one is done.
fn place(hwnd: HWND, state: &Mutex<State>, mut raise: bool) {
    loop {
        let mut s = state.lock().unwrap().clone();
        let exposed = exposed();
        if s.wanted && !exposed && s.moved() {
            if waking() {
                return hide(hwnd); // `check` looks again
            }
            if !stay_away(state, s.changes) {
                continue;
            }
            s.wanted = false;
        }
        place_once(hwnd, &s, raise, exposed);
        if state.lock().unwrap().changes == s.changes {
            return;
        }
        raise = false;
    }
}

/// Keeps the panel hidden until the person brings it back. False if the state has changed since it was looked at, for example
/// because the person just did that: asking Windows about the monitors takes a moment, and the newer wish counts.
fn stay_away(state: &Mutex<State>, seen: u32) -> bool {
    let mut s = state.lock().unwrap();
    if s.changes == seen {
        (s.wanted, s.moved) = (false, true);
    }
    s.changes == seen
}

/// How the panel is during a call: it never takes the keyboard, and whatever the mouse, a finger or a pen does goes to the window behind it.
const AWAY: isize = (WS_EX_NOACTIVATE.0 | WS_EX_TRANSPARENT.0) as isize;

/// Looked at every time the panel is placed, so nothing that changes the window's style can undo it for long.
fn stay_out(hwnd: HWND, typing: bool, clicks: bool) {
    // SAFETY: plain calls on a window this app owns.
    unsafe {
        let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let away = if typing { 0 } else if clicks { WS_EX_NOACTIVATE.0 as isize } else { AWAY };
        let next = style & !AWAY | away;
        if next != style {
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, next);
        }
    }
}

fn place_once(hwnd: HWND, s: &State, raise: bool, exposed: bool) {
    stay_out(hwnd, s.typing, s.clicks);
    if !s.wanted || exposed || !private(hwnd) {
        return hide(hwnd);
    }
    let Some(screen) = pick_screen(&s.screen) else { return };
    let m = screen.all;
    let aside = crate::test_switch("CUE_ASIDE").unwrap_or(0.0) as i32;
    let (mut spot, next) = screen.lay(s.side, s.size, s.room);
    (spot.left, spot.right) = (spot.left + aside, spot.right + aside);
    let was = spot_of(hwnd);
    let elsewhere = !(m.left..m.right).contains(&((was.left + was.right) / 2 - aside)); // on another display everything about it can be another size
    if shown(hwnd) && (elsewhere || (was.left, was.right, was.top) != (spot.left, spot.right, spot.top)) {
        hide(hwnd); // the window and the cut can't move in one step, so nobody sees it in between
    }
    let showing = shown(hwnd);
    if !showing && !put(hwnd, spot, SWP_NOACTIVATE | SWP_NOZORDER) {
        return;
    }
    // Growing: the window first, then the cut. Otherwise the cut first. A hidden window is cut before it is ever seen.
    let now = cut(hwnd);
    let grows = showing && now.is_some_and(|n| next.left <= n.left && next.right >= n.right && next.bottom >= n.bottom);
    if s.room > 0 && now != Some(next) && !grows && !set_cut(hwnd, next) {
        return hide(hwnd); // without the cut it would lie over what is beside the panel
    }
    if !still_private(hwnd) {
        return hide(hwnd); // read back last, after everything that Tauri may have done to the window meanwhile
    }
    let mut flags = SWP_NOACTIVATE | SWP_SHOWWINDOW;
    if showing && !raise {
        flags |= SWP_NOZORDER;
    }
    if !put(hwnd, spot, flags) || s.room > 0 && grows && now != Some(next) && !set_cut(hwnd, next) || !still_private(hwnd) {
        hide(hwnd); // `check` tries again
    }
}

fn spot_of(hwnd: HWND) -> RECT {
    let mut r = RECT::default();
    // SAFETY: a plain call that writes to this stack.
    let _ = unsafe { GetWindowRect(hwnd, &mut r) };
    r
}

/// Moves the window. On a display with another scaling Tauri answers by scaling the size once more, so this looks and moves it again.
/// Raises it once at most. False if it still isn't where it should be.
fn put(hwnd: HWND, spot: RECT, mut flags: SET_WINDOW_POS_FLAGS) -> bool {
    for _ in 0..3 {
        // SAFETY: a plain call on a window this app owns.
        let _ = unsafe { SetWindowPos(hwnd, Some(HWND_TOPMOST), spot.left, spot.top, spot.right - spot.left, spot.bottom - spot.top, flags) };
        if spot_of(hwnd) == spot {
            return true;
        }
        flags |= SWP_NOZORDER;
    }
    false
}

/// As wide as the widest thing on the panel, before the display's scaling.
const ROOM: i32 = 708;

/// The part of the window that is there at all. The rest is neither drawn nor clicked.
fn cut(hwnd: HWND) -> Option<RECT> {
    let mut r = RECT::default();
    // SAFETY: a plain call that writes to this stack.
    (unsafe { GetWindowRgnBox(hwnd, &mut r) } == SIMPLEREGION).then_some(r)
}

fn set_cut(hwnd: HWND, r: RECT) -> bool {
    // SAFETY: a plain call on a window this app owns. Windows takes the region over if it accepts it, otherwise it is freed here.
    unsafe {
        let region = CreateRectRgn(r.left, r.top, r.right, r.bottom);
        let done = !region.is_invalid() && SetWindowRgn(hwnd, Some(region), true) != 0;
        if !done {
            let _ = DeleteObject(region.into());
        }
        done
    }
}

/// Reads the privacy setting back, without setting it.
fn still_private(hwnd: HWND) -> bool {
    let mut now = 0;
    // SAFETY: a plain call on a window this app owns.
    crate::test_switch("CUE_SHOWN").is_some() || unsafe { GetWindowDisplayAffinity(hwnd, &mut now) }.is_ok() && now == WDA_EXCLUDEFROMCAPTURE.0
}

const HIDE: SET_WINDOW_POS_FLAGS = SET_WINDOW_POS_FLAGS(SWP_HIDEWINDOW.0 | SWP_NOMOVE.0 | SWP_NOSIZE.0 | SWP_NOZORDER.0 | SWP_NOACTIVATE.0);

fn hide(hwnd: HWND) {
    // SAFETY: a plain call on a window this app owns.
    let _ = unsafe { SetWindowPos(hwnd, None, 0, 0, 0, 0, HIDE) };
}

fn shown(hwnd: HWND) -> bool {
    // SAFETY: a plain call that only reads.
    unsafe { IsWindowVisible(hwnd) }.as_bool()
}

/// Whether the panel may take the keyboard by itself. Only for setup, and only right after the person asked for it: with a line
/// of the menu, or by opening Cue. Never during a call, also not while it is paused, and never in a test, where the person is working.
pub fn may_take_keyboard(call: bool, paused: bool, test: bool, menu: bool, start: bool) -> bool {
    !call && !paused && !test && (menu || start)
}

/// Who was in front when the person opened Cue, and when that was.
#[derive(Clone, Copy)]
pub struct Opening {
    front: isize,
    tick: u32,
}

impl Opening {
    pub fn now() -> Self {
        // SAFETY: a plain call that only reads.
        Self { front: front(), tick: unsafe { GetTickCount() } }
    }
}

/// Letting go of the key or button that opened Cue may count as input. Microsoft doesn't say, so this much is allowed.
const LET_GO: u32 = 1000;

/// Whether the person is still where they opened Cue. The Start menu closes by itself, so then the window in front has changed
/// without them going anywhere, and what counts is that they touched nothing since. All times in milliseconds that start over after 49 days.
fn still_there(same_front: bool, front_gone: bool, opened: u32, last_input: u32) -> bool {
    let after = last_input.wrapping_sub(opened) as i32; // below 0: before Cue was opened
    same_front || front_gone && after <= LET_GO as i32
}

fn untouched(front_then: isize, opened: u32) -> bool {
    let hwnd = HWND(front_then as *mut _);
    let mut last = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    let mut cloaked = 0u32;
    // SAFETY: plain calls that only read, into values of the size given with them. A window that is gone is allowed.
    let (known, gone) = unsafe {
        let _ = DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, (&raw mut cloaked).cast(), size_of::<u32>() as u32);
        (GetLastInputInfo(&mut last).as_bool(), !IsWindowVisible(hwnd).as_bool() || cloaked != 0) // the Start menu is cloaked, not hidden
    };
    still_there(front() == front_then, gone && known, opened, last.dwTime)
}

/// The window in front, or 0.
fn front() -> isize {
    // SAFETY: a plain call that only reads.
    unsafe { GetForegroundWindow() }.0 as isize
}

fn take(hwnd: HWND) {
    // SAFETY: plain calls on a window this app owns.
    unsafe {
        // During a call it has WS_EX_NOACTIVATE. So even a wish that comes late can't take the keyboard then.
        let never = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) & WS_EX_NOACTIVATE.0 as isize != 0;
        if shown(hwnd) && !never {
            let _ = SetForegroundWindow(hwnd);
        }
    }
}

/// Remembers who else is in front. Not the taskbar and the like, which nobody types into.
fn remember_front() {
    let other = front();
    let (hwnd, mut process) = (HWND(other as *mut _), 0);
    // SAFETY: plain calls that only read. A window that is gone gives 0.
    unsafe {
        GetWindowThreadProcessId(hwnd, Some(&mut process));
        if process != 0 && process != GetCurrentProcessId() && GetWindowLongPtrW(hwnd, GWL_EXSTYLE) & (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE).0 as isize == 0 {
            OTHER.store(other, Relaxed);
        }
    }
}

/// When the PC last woke up.
static WOKE: Mutex<Option<Instant>> = Mutex::new(None);
/// Not told to `woke` yet.
static AWAKE: AtomicBool = AtomicBool::new(false);

/// After sleep the monitors come back one by one. Until then another main screen doesn't count as a change, but nothing is shown on it.
const WAKING: Duration = Duration::from_secs(20);

fn waking() -> bool {
    WOKE.lock().unwrap().is_some_and(|t| t.elapsed() < WAKING)
}

fn wake_up() {
    *WOKE.lock().unwrap() = Some(Instant::now());
    AWAKE.store(true, Relaxed);
}

/// True once after the PC was asleep. Windows announces that, but not on every PC, so `asleep` says whether the caller itself stood still.
pub fn woke(panel: &Panel, asleep: bool) -> bool {
    if asleep && !waking() {
        wake_up();
    }
    let woke = AWAKE.swap(false, Relaxed);
    if woke {
        panel.change(false, |_| {}); // placed again, and with that the hiding from capture is set and read back
    }
    woke
}

/// Called a few times a second, because nothing announces every duplicate.
pub fn watch(panel: &Panel, menu: &Menu) {
    remember_front();
    panel.check();
    if shown(HWND(menu.hwnd as *mut _)) && exposed() {
        menu.close();
    }
    if PICKER.load(Relaxed) != 0 && (CLOSING.load(Relaxed) || exposed()) {
        close_picker();
    }
}

/// For the panel, and for the menu, which has no state.
unsafe extern "system" fn on_message(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM, id: usize, state: usize) -> LRESULT {
    // SAFETY: Windows passes a valid window on its own thread, and `state` is what `Panel::new` gave it, or 0.
    unsafe {
        match msg {
            PLACE => {
                place(hwnd, &*(state as *const Mutex<State>), wp.0 != 0);
                return LRESULT(0);
            }
            TAKE => {
                if untouched(wp.0 as isize, lp.0 as u32) {
                    take(hwnd);
                }
                return LRESULT(0);
            }
            // Hidden at once. It comes back after `SETTLE`.
            WM_DISPLAYCHANGE => {
                *TROUBLE.lock().unwrap() = Some(Instant::now());
                hide(hwnd);
                close_picker();
            }
            // It can come twice for one sleep: at first by itself, and again once somebody touches the PC.
            WM_POWERBROADCAST if state != 0 && [PBT_APMRESUMEAUTOMATIC, PBT_APMRESUMESUSPEND].contains(&(wp.0 as u32)) && !waking() => wake_up(),
            // The display's scaling was changed. Tauri picks a size of its own, and once it is done the panel is placed again.
            WM_DPICHANGED if state != 0 => _ = PostMessageW(Some(hwnd), PLACE, WPARAM(0), LPARAM(0)),
            WM_NCDESTROY => _ = RemoveWindowSubclass(hwnd, Some(on_message), id),
            _ => {}
        }
        DefSubclassProc(hwnd, msg, wp, lp)
    }
}

pub const OPENING: &str = "Cue is opening";
pub const NOT_OPEN: &str = "Cue couldn’t open. Wait a minute, then start it again";
pub const NO_WRITING: &str = "Cue can’t save in its folder. Move the whole folder to Downloads"; // not Documents, which is often synced to a cloud
pub const DISK_FULL: &str = "The disk is full. Make some room, then start Cue again";
pub const NO_WEBVIEW: &str = "Cue needs WebView2 from Microsoft. Install it, then start Cue again";

/// Before Windows 10 version 2004, asking to be left out of captures gives a weaker setting without an error, and a window can be in a share as a black box.
pub fn can_hide() -> bool {
    windows_version::OsVersion::current().build >= 19041
}

/// What Tauri does first of all, for a notice that comes before it: sharp letters on an enlarged display.
pub fn before_tauri() {
    // SAFETY: a plain call. If it fails, the notice is only blurred.
    let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
}

/// One line in the panel's place, for as long as the pages aren't there. Drawn by Windows, but shown by `Panel`, so the same rules
/// hold: hidden from capture first, never the keyboard, clicks go through. `say` is asked again and again what it should say, and it ends with nothing.
pub fn notice(screen: String, mut say: impl FnMut() -> Option<&'static str>) {
    let Some(mut text) = say() else { return };
    // SAFETY: the class and the window belong to this thread, and `draw_notice` has the signature Windows expects.
    let made = unsafe {
        let class = WNDCLASSW { lpfnWndProc: Some(draw_notice), hInstance: GetModuleHandleW(None).unwrap_or_default().into(), lpszClassName: w!("CueNotice"), ..Default::default() };
        RegisterClassW(&class);
        // On top from the start. Asked for later, Windows says yes and leaves the window under everything else, because Cue isn't in front.
        CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, class.lpszClassName, &HSTRING::from(text), WS_POPUP, 0, 0, 0, 0, None, None, Some(class.hInstance), None)
    };
    let Ok(hwnd) = made else { return };
    let panel = Panel::new(hwnd, screen.clone());
    panel.no_room();
    let mut sized = None;
    loop {
        let dpi = pick_screen(&screen).map_or(96, |s| s.dpi);
        if sized.replace((text, dpi)) != Some((text, dpi)) {
            let (w, h) = notice_size(text, dpi);
            let plain = |v: i32| (v * 96 + dpi as i32 - 1) / dpi as i32;
            // SAFETY: plain calls on a window of this thread.
            unsafe {
                let _ = SetWindowTextW(hwnd, &HSTRING::from(text));
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            panel.resize(plain(w), plain(h), Side::Middle);
        }
        let mut msg = MSG::default();
        // SAFETY: `msg` lives on this stack and the window is this thread's own.
        while unsafe { PeekMessageW(&mut msg, Some(hwnd), 0, 0, PM_REMOVE) }.as_bool() {
            unsafe { DispatchMessageW(&msg) };
        }
        panel.check();
        std::thread::sleep(Duration::from_millis(50));
        match say() {
            Some(next) => text = next,
            None => break,
        }
    }
    // SAFETY: made above, on this thread.
    let _ = unsafe { DestroyWindow(hwnd) };
}

fn round(v: i32, dpi: u32) -> i32 {
    (f64::from(v) * f64::from(dpi) / 96.0).round() as i32
}

/// The font of the notice. To be released with `DeleteObject`.
fn notice_font(dpi: u32) -> HFONT {
    // SAFETY: a plain call. If the font is missing, Windows takes another one.
    unsafe { CreateFontW(-round(17, dpi), 0, 0, 0, FW_NORMAL.0 as i32, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, 0, w!("Cambria")) }
}

/// How big the notice is with this text, in pixels.
fn notice_size(text: &str, dpi: u32) -> (i32, i32) {
    let (mut text, mut all): (Vec<u16>, _) = (text.encode_utf16().collect(), RECT::default());
    // SAFETY: only measures, on a place to draw in memory. What is made here is released here.
    unsafe {
        let (dc, font) = (CreateCompatibleDC(None), notice_font(dpi));
        let before = SelectObject(dc, font.into());
        DrawTextW(dc, &mut text, &mut all, DT_CALCRECT | DT_SINGLELINE);
        SelectObject(dc, before);
        let _ = (DeleteObject(font.into()), DeleteDC(dc));
    }
    (all.right + 2 * round(16, dpi), round(32, dpi))
}

unsafe extern "system" fn draw_notice(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // SAFETY: Windows passes a valid window, and with WM_PRINTCLIENT a place to draw.
    unsafe {
        if ![WM_PAINT, WM_PRINTCLIENT].contains(&msg) {
            return DefWindowProcW(hwnd, msg, wp, lp);
        }
        let (mut paint, mut all, mut text) = (PAINTSTRUCT::default(), RECT::default(), [0; 200]);
        let n = GetWindowTextW(hwnd, &mut text) as usize;
        let _ = GetClientRect(hwnd, &mut all);
        let dc = if msg == WM_PAINT { BeginPaint(hwnd, &mut paint) } else { HDC(wp.0 as *mut _) };
        draw_line(dc, all, &mut text[..n], GetDpiForWindow(hwnd));
        if msg == WM_PAINT {
            let _ = EndPaint(hwnd, &paint);
        }
        LRESULT(0)
    }
}

/// Light text in the middle of black.
fn draw_line(dc: HDC, mut all: RECT, text: &mut [u16], dpi: u32) {
    // SAFETY: plain calls on a place to draw that the caller owns. What is made here is released here.
    unsafe {
        let (frame, white) = (CreateSolidBrush(COLORREF(0x00cd_cccb)), HBRUSH(GetStockObject(WHITE_BRUSH).0)); // colours are blue, green, red
        FillRect(dc, &all, frame);
        FillRect(dc, &RECT { left: 1, top: 1, right: all.right - 1, bottom: all.bottom - 1 }, white);
        let font = notice_font(dpi);
        let before = SelectObject(dc, font.into());
        SetBkMode(dc, TRANSPARENT);
        SetTextColor(dc, COLORREF(0x001b_1814));
        DrawTextW(dc, text, &mut all, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
        SelectObject(dc, before);
        let _ = (DeleteObject(font.into()), DeleteObject(frame.into()));
    }
}

/// Rings when somebody starts Cue again on the same folder.
pub struct Bell(isize);

impl Bell {
    /// Waits until it rings. False if Windows can't wait for it.
    pub fn wait(&self) -> bool {
        // SAFETY: the handle stays open for as long as the app runs.
        unsafe { WaitForSingleObject(HANDLE(self.0 as *mut _), INFINITE) == WAIT_OBJECT_0 }
    }
}

pub enum Start {
    /// The only Cue on this folder. No bell if Windows refused one, then a second Cue isn't noticed.
    First(Option<Bell>),
    /// Another one is open and was told.
    Second,
}

/// Makes sure that only one Cue uses a folder. The other one may just be closing, so this waits a while for it.
/// The lock belongs to the calling thread, and Windows frees it when that thread or the app ends, however it ends.
pub fn start_once(folder: &Path, patience: Duration) -> Start {
    let name = lock_name(folder);
    // SAFETY: plain calls with names that outlive them. Both handles stay open on purpose until the app ends.
    unsafe {
        let Ok(bell) = CreateEventW(None, false, false, &HSTRING::from(format!("Local\\{name}-bell"))) else { return Start::First(None) };
        let Ok(lock) = CreateMutexW(None, false, &HSTRING::from(format!("Local\\{name}-lock"))) else { return Start::First(None) };
        let mine = |wait: Duration| [WAIT_OBJECT_0, WAIT_ABANDONED].contains(&WaitForSingleObject(lock, wait.as_millis() as u32));
        if !mine(Duration::ZERO) {
            let _ = SetEvent(bell);
            if !mine(patience) {
                return Start::Second;
            }
            let _ = ResetEvent(bell); // it was meant for the one that has gone
        }
        Start::First(Some(Bell(bell.0 as isize)))
    }
}

/// Says nothing about the folder, only whether it is the same one. The hash is FNV-1a, which every build of Cue makes alike.
fn lock_name(folder: &Path) -> String {
    let hash = folder.to_string_lossy().to_lowercase().bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3));
    format!("Cue-{hash:016x}")
}

/// Turns the privacy setting on and reads it back. Without it a window stays hidden.
fn private(hwnd: HWND) -> bool {
    // SAFETY: a plain call on a window this app owns.
    crate::test_switch("CUE_SHOWN").is_some() || unsafe { SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE) }.is_ok() && still_private(hwnd)
}

/// Tauri's window library keeps a window of 16 x 16 pixels at the top left of the main display, only to receive messages. Nothing is drawn there,
/// but Windows calls it visible, so it is kept out of screen sharing like all the others. To be called on the thread that made it, before the first real window.
pub fn hide_helpers() {
    unsafe extern "system" fn each(hwnd: HWND, _: LPARAM) -> BOOL {
        // SAFETY: a plain call on a window that Windows has just named.
        if unsafe { IsWindowVisible(hwnd) }.as_bool() && !private(hwnd) {
            eprintln!("a helper window can't be hidden from capture");
        }
        true.into()
    }
    // SAFETY: the callback only runs during this call.
    let _ = unsafe { EnumThreadWindows(GetCurrentThreadId(), Some(each), LPARAM(0)) };
}

struct Screen {
    name: String,
    main: bool,
    all: RECT,
    work: RECT,
    dpi: u32,
}

impl Screen {
    fn scale(&self, v: i32) -> i32 {
        (f64::from(v) * f64::from(self.dpi) / 96.0).ceil() as i32
    }

    /// The width that is free on each side of a sharing bar, before the scaling.
    fn beside(&self) -> i32 {
        (self.all.right - self.all.left) * 96 / self.dpi as i32 / 2 - HALF_BAR - GAP - BUTTONS
    }

    /// Where the window goes, and which part of it is there at all. Beside the bar, the panel's edge next to it never moves.
    fn lay(&self, side: Side, size: (i32, i32), room: i32) -> (RECT, RECT) {
        let (m, wide) = (self.all, self.all.right - self.all.left);
        // Never bigger than the display, because Windows may refuse that and then it would never be right.
        let (w, h) = (self.scale(size.0).min(wide), self.scale(size.1).min(m.bottom - m.top));
        let (middle, off) = (m.left + wide / 2, self.scale(HALF_BAR + GAP) - self.scale(SHADOW));
        // With a little to spare: the page rounds up, and a window that is one pixel wider would have to be moved, which hides it for a moment.
        let beside = self.scale(self.beside() + 2 * SHADOW + 4).max(w);
        let (left, room, cut) = match side {
            Side::Left => (middle - off - beside, beside, beside - w),
            Side::Right => (middle + off, beside, 0),
            Side::Middle | Side::Below => {
                let room = self.scale(room).min(wide).max(w);
                (m.left + (wide - room) / 2, room, (room - w) / 2)
            }
        };
        let top = m.top + if side == Side::Below { self.scale(BAR_HEIGHT) } else { 0 };
        let right = if matches!(side, Side::Middle | Side::Below) { room - cut } else { cut + w };
        (RECT { left, top, right: left + room, bottom: top + h }, RECT { left: cut, top: 0, right, bottom: h })
    }
}

fn screens() -> Vec<Screen> {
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
    let mut list: Vec<Screen> = vec![];
    // SAFETY: the callback only runs during this call.
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(add), LPARAM((&raw mut list) as isize));
    }
    list
}

pub fn screen_count() -> usize {
    screens().len()
}

/// The chosen display, or the main one if that display is gone.
fn pick_screen(name: &str) -> Option<Screen> {
    let mut all = screens();
    let at = all.iter().position(|s| s.name == name).or_else(|| all.iter().position(|s| s.main))?;
    Some(all.swap_remove(at))
}

/// Where the menu opens: at the mouse, or at the icon itself if that was reached with the keyboard and the mouse is somewhere else.
pub fn menu_spot(mouse: (i32, i32), icon: (i32, i32), size: (i32, i32)) -> (i32, i32) {
    let on = (icon.0..icon.0 + size.0).contains(&mouse.0) && (icon.1..icon.1 + size.1).contains(&mouse.1);
    if on { mouse } else { (icon.0 + size.0 / 2, icon.1 + size.1 / 2) }
}

/// The menu next to the clock. Unlike the panel it takes the keyboard, because the person just clicked for it.
pub struct Menu {
    hwnd: isize,
    at: Mutex<POINT>,
}

const MENU_WIDTH: i32 = 268;

impl Menu {
    pub fn new(hwnd: HWND) -> Self {
        // SAFETY: plain calls on a window this app owns.
        unsafe {
            let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, (style | (WS_EX_TOOLWINDOW | WS_EX_TOPMOST).0 as isize) & !(WS_EX_APPWINDOW.0 as isize));
            let _ = SetWindowSubclass(hwnd, Some(on_message), 1, 0);
        }
        Self { hwnd: hwnd.0 as isize, at: Mutex::default() }
    }

    /// Not through Tauri: it takes the menu for hidden, because `open` shows it, and would do nothing.
    pub fn close(&self) {
        // SAFETY: a plain call on a window this app owns. It also hands the keyboard on to the next window.
        let _ = unsafe { ShowWindow(HWND(self.hwnd as *mut _), SW_HIDE) };
    }

    /// Where the icon was clicked. The menu opens once the page says how tall it is.
    pub fn aim(&self, x: i32, y: i32) {
        *self.at.lock().unwrap() = POINT { x, y };
    }

    pub fn open(&self, height: i32) {
        let (hwnd, at) = (HWND(self.hwnd as *mut _), *self.at.lock().unwrap());
        if exposed() || !private(hwnd) {
            return;
        }
        let Some(s) = screens().into_iter().find(|s| (s.all.left..s.all.right).contains(&at.x) && (s.all.top..s.all.bottom).contains(&at.y)) else { return };
        let (w, h, gap) = (s.scale(MENU_WIDTH), s.scale(height), s.scale(8));
        let x = (at.x - w / 2).clamp(s.work.left + gap, s.work.right - w - gap);
        let y = (at.y - h - gap).clamp(s.work.top + gap, s.work.bottom - h - gap);
        let aside = crate::test_switch("CUE_ASIDE").unwrap_or(0.0) as i32;
        // SAFETY: plain calls on a window this app owns.
        unsafe {
            let quiet = if aside == 0 { SET_WINDOW_POS_FLAGS(0) } else { SWP_NOACTIVATE };
            let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), x + aside, y, w, h, SWP_SHOWWINDOW | quiet);
            if aside == 0 {
                let _ = SetForegroundWindow(hwnd);
            }
        }
    }
}

/// How long the displays must look safe again after a duplicate or a change.
const SETTLE: Duration = Duration::from_secs(1);

/// When a duplicate or a change of displays was last seen. None until the first one, so an answer never waits for nothing.
static TROUBLE: Mutex<Option<Instant>> = Mutex::new(None);

/// True while a display is duplicated, and until that has been over for `SETTLE`. Nothing is shown meanwhile.
fn exposed() -> bool {
    let copied = copied(); // before the lock, because it asks Windows
    let mut last = TROUBLE.lock().unwrap();
    if copied {
        *last = Some(Instant::now());
    }
    last.is_some_and(|t| t.elapsed() < SETTLE)
}

/// The monitors behind the main display and behind the panel's. Not their \\.\DISPLAY names, which can stay the same when the
/// picture goes to another monitor.
#[derive(Clone)]
struct Monitors {
    main: Option<String>,
    panel: Option<String>,
    seen: Instant,
}

impl Monitors {
    fn now(screen: &str) -> Self {
        let on = |name: &str| pick_screen(name).and_then(|s| monitor_behind(&s.name));
        Self { main: on(""), panel: on(screen), seen: Instant::now() }
    }
}

impl State {
    fn bring_back(&mut self, here: Monitors) -> bool {
        if !self.wanted && !self.moved {
            self.wanted = true;
            self.call = self.call.is_some().then_some(here);
        }
        self.wanted
    }

    /// True if the panel would now be on another monitor than the one the person last saw it on in this call.
    fn moved(&self) -> bool {
        self.call.as_ref().is_some_and(|then| {
            let (now, changed) = (Monitors::now(&self.screen), TROUBLE.lock().unwrap().is_some_and(|t| t > then.seen));
            moved(&then.main, &now.main, changed) || moved(&then.panel, &now.panel, changed)
        })
    }
}

/// A monitor that can't be read counts as another one. If it never could be, that holds only once the displays have changed.
/// Otherwise the panel could never be brought back.
fn moved(then: &Option<String>, now: &Option<String>, changed: bool) -> bool {
    then != now || then.is_none() && changed
}

/// For tests, which must not touch the displays: act as if Windows said that they are duplicated, or that the main monitor is another one.
static PRETEND_COPIED: AtomicBool = AtomicBool::new(false);
static PRETEND_MOVED: AtomicBool = AtomicBool::new(false);

/// Tells the panel what Windows tells every window when the PC wakes up.
pub fn pretend_woke(panel: &Panel) {
    // SAFETY: a plain call on a window this app owns.
    let _ = unsafe { SendNotifyMessageW(panel.hwnd(), WM_POWERBROADCAST, WPARAM(PBT_APMRESUMEAUTOMATIC as usize), LPARAM(0)) };
}

/// Switches one of them on or off. A release build never looks at them.
pub fn pretend(panel: &Panel, moved: bool) {
    if !moved {
        PRETEND_COPIED.fetch_xor(true, Relaxed);
        return;
    }
    PRETEND_MOVED.fetch_xor(true, Relaxed);
    // SAFETY: a plain call on a window this app owns. Windows sends the same message after a real change.
    let _ = unsafe { SendNotifyMessageW(panel.hwnd(), WM_DISPLAYCHANGE, WPARAM(0), LPARAM(0)) };
}

fn pretended(what: &AtomicBool) -> bool {
    crate::TESTING && what.load(Relaxed)
}

/// What Windows calls the monitor that shows this display. More than one if it is duplicated.
fn monitor_behind(name: &str) -> Option<String> {
    let (paths, _) = active_paths()?;
    let mut all = vec![];
    for p in paths {
        let mut source = DISPLAYCONFIG_SOURCE_DEVICE_NAME::default();
        source.header = DISPLAYCONFIG_DEVICE_INFO_HEADER { r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME, size: size_of_val(&source) as u32, adapterId: p.sourceInfo.adapterId, id: p.sourceInfo.id };
        let mut target = DISPLAYCONFIG_TARGET_DEVICE_NAME::default();
        target.header = DISPLAYCONFIG_DEVICE_INFO_HEADER { r#type: DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME, size: size_of_val(&target) as u32, adapterId: p.targetInfo.adapterId, id: p.targetInfo.id };
        // SAFETY: each header says which structure it begins and how long that is.
        let read = unsafe { DisplayConfigGetDeviceInfo(&raw mut source.header) == 0 && DisplayConfigGetDeviceInfo(&raw mut target.header) == 0 };
        if !read {
            return None;
        }
        let text = |s: &[u16]| String::from_utf16_lossy(s).trim_end_matches('\0').to_string();
        if text(&source.viewGdiDeviceName) == name {
            all.push(Some(text(&target.monitorDevicePath)).filter(|path| !path.is_empty())?);
        }
    }
    all.sort();
    if pretended(&PRETEND_MOVED) {
        all.push("another".into());
    }
    Some(all.join(" ")).filter(|x| !x.is_empty())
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
fn copied() -> bool {
    if pretended(&PRETEND_COPIED) {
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

/// The thread of the open file picker, or 0.
static PICKER: AtomicU32 = AtomicU32::new(0);
/// Once closing has begun it goes on until the picker is gone, because it may already be hidden.
static CLOSING: AtomicBool = AtomicBool::new(false);

/// Set if Windows didn't confirm that the picker is hidden from capture.
static REFUSED: AtomicBool = AtomicBool::new(false);

/// Cancels the file picker, and first any question it has open. Never waits for it, so it can't get stuck.
fn close_picker() {
    let thread = PICKER.load(Relaxed);
    if thread != 0 {
        CLOSING.store(true, Relaxed);
        // SAFETY: the callback only runs during this call.
        let _ = unsafe { EnumThreadWindows(thread, Some(close_dialog), LPARAM(0)) };
    }
}

/// Only dialogs are told to close, and one with a question in front of it waits until that is gone. The thread has other windows,
/// which belong to Windows.
fn can_cancel(class: &str, waiting: bool) -> bool {
    class == "#32770" && !waiting
}

/// Asks again for a moment, in case Windows is only slow to confirm.
fn confirmed(mut ask: impl FnMut() -> bool) -> bool {
    (0..5).any(|i| {
        if i > 0 {
            std::thread::sleep(Duration::from_millis(10));
        }
        ask()
    })
}

unsafe extern "system" fn close_dialog(hwnd: HWND, _: LPARAM) -> BOOL {
    // SAFETY: Windows passes a valid window. These calls only read, or leave the work to the window's own thread.
    unsafe {
        let mut class = [0u16; 32];
        let n = GetClassNameW(hwnd, &mut class) as usize;
        if shown(hwnd) {
            let _ = SetWindowPos(hwnd, None, 0, 0, 0, 0, HIDE | SWP_ASYNCWINDOWPOS);
        }
        let waiting = GetWindowLongPtrW(hwnd, GWL_STYLE) & WS_DISABLED.0 as isize != 0; // for the question in front of it
        if can_cancel(&String::from_utf16_lossy(&class[..n]), waiting) {
            let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }
    true.into()
}

/// Windows' own file picker, hidden from screen shares like the panel. Blocks until it is closed. No files if it is cancelled, also
/// by a display that is duplicated. An error if Windows didn't confirm that it is hidden: then it is closed and nothing was chosen.
pub fn pick_files(owner: isize, kinds: &[&str]) -> Result<Vec<PathBuf>, &'static str> {
    const PROBLEM: &str = "Windows couldn’t keep it private";
    if exposed() {
        return Ok(vec![]);
    }
    // SAFETY: called on a thread of its own. All COM objects are used and dropped here.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
        let hidden = SetWindowsHookExW(WH_CBT, Some(hide_new_window), None, GetCurrentThreadId());
        if hidden.is_err() {
            return Err(PROBLEM);
        }
        CLOSING.store(false, Relaxed);
        REFUSED.store(false, Relaxed);
        PICKER.store(GetCurrentThreadId(), Relaxed);
        let picked = (|| {
            let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_ALL)?;
            let spec = HSTRING::from(kinds.iter().map(|k| format!("*.{k}")).collect::<Vec<_>>().join(";"));
            dialog.SetFileTypes(&[COMDLG_FILTERSPEC { pszName: w!("Documents"), pszSpec: PCWSTR(spec.as_ptr()) }])?;
            dialog.SetOptions(dialog.GetOptions()? | FOS_ALLOWMULTISELECT | FOS_FILEMUSTEXIST | FOS_FORCEFILESYSTEM | FOS_DONTADDTORECENT)?;
            dialog.SetTitle(w!("Files for this meeting"))?;
            dialog.Show(Some(HWND(owner as *mut _)))?; // cancelling is an error, which means no files
            let items = dialog.GetResults()?;
            (0..items.GetCount()?)
                .map(|i| {
                    let name = items.GetItemAt(i)?.GetDisplayName(SIGDN_FILESYSPATH)?;
                    let path = PathBuf::from(OsString::from_wide(name.as_wide()));
                    CoTaskMemFree(Some(name.0 as *const _));
                    Ok(path)
                })
                .collect::<windows::core::Result<Vec<_>>>()
        })();
        PICKER.store(0, Relaxed);
        if let Ok(h) = hidden {
            let _ = UnhookWindowsHookEx(h);
        }
        if REFUSED.load(Relaxed) { Err(PROBLEM) } else { Ok(picked.unwrap_or_default()) }
    }
}

/// Runs when a window of the picker is about to be activated, before anyone can see it.
unsafe extern "system" fn hide_new_window(code: i32, window: WPARAM, more: LPARAM) -> LRESULT {
    // SAFETY: Windows passes a valid window for this code.
    unsafe {
        if code == HCBT_ACTIVATE as i32 {
            let root = GetAncestor(HWND(window.0 as *mut _), GA_ROOT);
            let hidden = confirmed(|| private(root));
            if crate::TESTING {
                eprintln!("file picker: {}", if hidden { "Windows confirms that it is hidden from capture" } else { "not confirmed, closing it" });
            }
            if !hidden {
                REFUSED.store(true, Relaxed);
                close_picker();
                return LRESULT(1); // it isn't activated
            }
        }
        CallNextHookEx(None, code, window, more)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicU32;
    use std::sync::{Arc, mpsc};

    /// The page says its size on the window's thread, just when an answer raises the panel from another one.
    #[test]
    fn the_page_and_an_answer_never_wait_for_each_other() {
        let (done, finished) = mpsc::channel();
        let raised = Arc::new(AtomicU32::new(0));
        let count = raised.clone();
        std::thread::spawn(move || {
            // SAFETY: a window of a class Windows brings along, made and used on this thread.
            let hwnd = unsafe { CreateWindowExW(WS_EX_NOACTIVATE, w!("STATIC"), w!("Cue test"), WS_POPUP, 0, 0, 0, 0, None, None, None, None) }.unwrap();
            let panel = Arc::new(Panel::new(hwnd, String::new()));
            panel.toggle(); // not wanted, so nothing ever shows
            let call = panel.clone();
            let answers = std::thread::spawn(move || {
                for _ in 0..5000 {
                    call.raise(true);
                    count.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                }
            });
            for i in 0.. {
                panel.resize(100 + i % 50, 40, Side::Middle);
                let mut msg = MSG::default();
                // SAFETY: `msg` lives on this stack and the window is this thread's own.
                while unsafe { PeekMessageW(&mut msg, Some(hwnd), 0, 0, PM_REMOVE) }.as_bool() {}
                if answers.is_finished() {
                    break;
                }
            }
            let _ = done.send(());
        });
        // Slow is fine, for example on a busy PC. Standing still is not.
        let mut before = 0;
        while finished.recv_timeout(Duration::from_secs(5)).is_err() {
            let now = raised.load(std::sync::atomic::Ordering::Relaxed);
            assert!(now > before, "both threads are waiting for each other after {now} of 5000 answers");
            before = now;
        }
    }

    fn on(adapter: u32, id: u32, at: Option<(i32, i32)>) -> Source {
        Source { adapter: (adapter, 0), id, at }
    }

    const LEFT: Option<(i32, i32)> = Some((0, 0));
    const RIGHT: Option<(i32, i32)> = Some((2560, 0));

    #[test]
    fn beside_a_sharing_bar_the_near_edge_never_moves() {
        let screen = |w: i32, dpi: u32| Screen { name: String::new(), main: true, all: RECT { left: 100, top: 0, right: 100 + w, bottom: 1080 }, work: RECT::default(), dpi };
        // On the page the panel is SHADOW away from what is cut out.
        let ends = |s: &Screen, side, w| {
            let (window, cut) = s.lay(side, (w + 2 * SHADOW, 47), ROOM);
            assert!(cut.left >= 0 && cut.right <= window.right - window.left && window.left >= s.all.left && window.right <= s.all.right, "{side:?} {w}: {window:?} {cut:?}");
            (window.left + cut.left + s.scale(SHADOW), window.left + cut.right - s.scale(SHADOW), window.top)
        };
        let plain = screen(1920, 96);
        assert_eq!(plain.beside(), 474);
        for w in [60, 200, 474] {
            assert_eq!(ends(&plain, Side::Right, w), (100 + 960 + 336, 100 + 960 + 336 + w, 0));
            assert_eq!(ends(&plain, Side::Left, w), (100 + 960 - 336 - w, 100 + 960 - 336, 0));
        }
        assert_eq!(ends(&plain, Side::Middle, 200), (100 + 860, 100 + 1060, 0));
        assert_eq!(ends(&plain, Side::Below, 200), (100 + 860, 100 + 1060, BAR_HEIGHT));
        let large = screen(3840, 144); // 2560 wide before the scaling
        assert_eq!((large.beside(), ends(&large, Side::Right, 400).0), (794, 100 + 1920 + 504));
        assert!(screen(1920, 144).beside() < LEAST);
        for (s, side) in [96, 120, 144, 168].into_iter().flat_map(|dpi| [Side::Left, Side::Right].map(|side| (screen(3440, dpi), side))) {
            let window = |w| s.lay(side, (w, 47), ROOM).0;
            assert_eq!(window(60), window(s.beside() + 2 * SHADOW + 2), "{side:?} at {}", s.dpi);
        }
    }

    #[test]
    fn a_step_goes_to_the_next_side_and_no_further() {
        use Side::*;
        assert_eq!([Left, Middle, Right].map(|s| s.next(true)), [Middle, Right, Right]);
        assert_eq!([Left, Middle, Right].map(|s| s.next(false)), [Left, Left, Middle]);
        assert!([Left, Middle, Right, Below].iter().all(|s| Side::named(s.name()) == Some(*s)) && Side::named("top").is_none());
    }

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

    #[test]
    fn only_the_dialog_in_front_is_cancelled() {
        assert!(can_cancel("#32770", false));
        assert!(!can_cancel("#32770", true));
        assert!(!can_cancel("OleMainThreadWndClass", false));
    }

    #[test]
    fn a_picker_needs_a_yes_from_windows() {
        let mut asked = 0;
        assert!(confirmed(|| { asked += 1; asked == 3 }));
        assert_eq!(asked, 3); // no more than needed
        assert!(!confirmed(|| { asked += 1; false }));
        assert_eq!(asked, 8);
    }

    #[test]
    fn no_picker_opens_while_a_display_is_duplicated() {
        PRETEND_COPIED.store(true, Relaxed);
        assert!(exposed()); // first, because without it a real picker would open here
        assert_eq!(pick_files(0, &["md"]), Ok(vec![]));
        assert_eq!(PICKER.load(Relaxed), 0);
        PRETEND_COPIED.store(false, Relaxed);
    }

    #[test]
    fn the_keyboard_is_taken_only_for_setup_and_only_when_asked() {
        for n in 0..32 {
            let [call, paused, test, menu, start] = [1, 2, 4, 8, 16].map(|bit| n & bit != 0);
            let yes = may_take_keyboard(call, paused, test, menu, start);
            // The three times it may: the menu, opening Cue, or both. With a call, a pause or a test it never may.
            assert_eq!(yes, [8, 16, 24].contains(&n), "call {call} paused {paused} test {test} menu {menu} start {start}");
        }
    }

    #[test]
    fn opening_cue_takes_the_keyboard_only_from_where_it_was_opened() {
        assert!(still_there(true, false, 5000, 9000)); // the same window is in front
        assert!(still_there(false, true, 5000, 4990)); // the Start menu has closed, and nothing was touched
        assert!(still_there(false, true, 5000, 5400)); // only the key that opened Cue was let go
        assert!(!still_there(false, true, 5000, 6500)); // typing somewhere else meanwhile
        assert!(!still_there(false, false, 5000, 4990)); // another window came to the front, and the old one is still there
        assert!(still_there(false, true, u32::MAX - 100, 300)); // the clock starts over
        assert!(!still_there(false, true, u32::MAX - 100, 2000));
    }

    #[test]
    fn the_notice_can_be_read_and_fits() {
        for (words, dpi) in [OPENING, NOT_OPEN, NO_WRITING, DISK_FULL, NO_WEBVIEW, crate::speech::MISSING, crate::speech::DAMAGED].into_iter().flat_map(|t| [(t, 96), (t, 120), (t, 144), (t, 192)]) {
            let ((w, h), mut text) = (notice_size(words, dpi), words.encode_utf16().collect::<Vec<u16>>());
            // SAFETY: a picture in memory, made and released here.
            let (dark, corner, inside): (Vec<(i32, i32)>, _, _) = unsafe {
                let screen = GetDC(None);
                let (dc, picture) = (CreateCompatibleDC(Some(screen)), CreateCompatibleBitmap(screen, w, h));
                let before = SelectObject(dc, picture.into());
                draw_line(dc, RECT { left: 0, top: 0, right: w, bottom: h }, &mut text, dpi);
                let dark = (0..w * h).map(|i| (i % w, i / w)).filter(|&(x, y)| GetPixel(dc, x, y).0 & 0xff < 110).collect();
                let seen = (dark, GetPixel(dc, 0, 0).0, GetPixel(dc, 2, 2).0);
                SelectObject(dc, before);
                let _ = (DeleteObject(picture.into()), DeleteDC(dc), ReleaseDC(None, screen));
                seen
            };
            let (left, right) = (dark.iter().map(|p| p.0).min().unwrap(), dark.iter().map(|p| p.0).max().unwrap());
            assert_eq!((corner, inside), (0x00cd_cccb, 0x00ff_ffff));
            assert!(dark.len() as i32 > w * h / 40, "only {} dark pixels of {}", dark.len(), w * h);
            assert!(left > 8 && right < w - 8, "the text reaches from {left} to {right} of {w}");
        }
    }

    #[test]
    fn the_menu_opens_at_the_icon() {
        assert_eq!(menu_spot((1010, 1005), (1000, 1000), (24, 24)), (1010, 1005));
        assert_eq!(menu_spot((-300, 40), (1000, 1000), (24, 24)), (1012, 1012)); // Win+B and Enter, the mouse is on another screen
        assert_eq!(menu_spot((1024, 1000), (1000, 1000), (24, 24)), (1012, 1012)); // just beside it
    }

    #[test]
    fn a_second_start_rings_and_gives_up_and_a_later_one_goes_on() {
        let folder = std::env::temp_dir().join(format!("cue-test-{}", std::process::id())); // only its name is used
        let start = |patience| {
            let folder = folder.clone();
            std::thread::spawn(move || matches!(start_once(&folder, Duration::from_millis(patience)), Start::First(Some(_))))
        };
        let (go, gone) = mpsc::channel::<()>();
        let (rang, rings) = mpsc::channel();
        let (first, up) = (folder.clone(), mpsc::channel());
        let holder = std::thread::spawn(move || {
            let Start::First(Some(bell)) = start_once(&first, Duration::ZERO) else { panic!("somebody else has the lock") };
            up.0.send(()).unwrap();
            std::thread::spawn(move || rang.send(bell.wait()));
            let _ = gone.recv();
        });
        up.1.recv().unwrap();
        assert!(!start(50).join().unwrap());
        assert_eq!(rings.recv_timeout(Duration::from_secs(5)), Ok(true));
        let next = start(5000); // the first one is just closing
        std::thread::sleep(Duration::from_millis(100));
        go.send(()).unwrap();
        holder.join().unwrap();
        assert!(next.join().unwrap());
    }

    #[test]
    fn a_lock_belongs_to_one_folder_and_does_not_name_it() {
        let name = |p: &str| lock_name(Path::new(p));
        assert_eq!(name("C:\\Main\\Cue\\data"), name("c:\\main\\cue\\DATA"));
        assert_ne!(name("C:\\Main\\Cue\\data"), name("C:\\Main\\Cue\\data\\samples"));
        assert!(!name("C:\\Main\\Cue\\data").contains("Main"));
    }

    #[test]
    fn a_second_start_brings_back_only_what_the_person_hid() {
        let here = || Monitors { main: None, panel: None, seen: Instant::now() };
        let mut hidden = State { wanted: false, ..State::default() };
        assert!(hidden.bring_back(here()) && hidden.wanted);
        let mut moved = State { wanted: false, moved: true, ..State::default() };
        assert!(!moved.bring_back(here()) && !moved.wanted && moved.moved);
    }

    #[test]
    fn a_newer_wish_is_not_overwritten() {
        let state = Mutex::new(State { wanted: true, changes: 7, ..State::default() });
        assert!(!stay_away(&state, 6)); // the person was quicker
        assert!(state.lock().unwrap().wanted);
        assert!(stay_away(&state, 7));
        assert!(state.lock().unwrap().moved);
        assert!(!state.lock().unwrap().wanted);
    }

    #[test]
    fn another_monitor_is_noticed() {
        let (desk, projector) = (Some("desk".to_string()), Some("projector".to_string()));
        assert!(!moved(&desk, &desk, false));
        assert!(!moved(&desk, &desk, true)); // a new resolution, or a duplicate that is over
        assert!(moved(&desk, &projector, true));
        assert!(moved(&desk, &projector, false)); // nobody announced it
        assert!(moved(&desk, &None, false));
        assert!(moved(&None, &projector, false));
        assert!(moved(&None, &None, true));
        assert!(!moved(&None, &None, false)); // never readable, and nothing has changed
    }

    #[test]
    fn this_windows_can_hide_a_window() {
        assert!(can_hide());
    }
}
