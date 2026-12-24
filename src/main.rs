//! cue                       the panel, listening to everything this PC plays
//! cue --app <process id>    listens to one app only. With the path of a program instead, Cue also finds it again after it was closed
//! cue facts <file>...       reads documents into data/facts.json
//! cue text <file>           prints what Cue reads from a file
//! cue ask <file> [prompt]   asks written questions three times each and counts the right answers. See checks/questions
//! cue wav <file>...         plays recordings through the whole thing without a window or a sound, and prints what would show
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod apps;
mod clipboard;
mod document;
mod facts;
mod key;
mod live;
mod model;
mod setup;
mod sound;
mod speech;
mod window;

use facts::{Fact, Sheet};
use live::{BRIEF, Event, KEYS, Live, Soon};
use model::Model;
use serde_json::Value;
use setup::{Act, Setup};
use speech::Speech;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};
use tauri::tray::{MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, WebviewWindow, WindowEvent};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

/// The folder with models/ and data/: next to the program, or the project while developing.
fn home() -> PathBuf {
    let here = std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf)).unwrap_or_default();
    here.ancestors().find(|p| p.join("models").is_dir()).map_or(here.clone(), Path::to_path_buf)
}

/// The key, the facts and the browser's own files. Nothing is kept anywhere else.
fn data() -> PathBuf {
    home().join(match test_switch("CUE_DATA") {
        Some(1.0) => "data/test",
        Some(_) => "data/samples",
        None => "data",
    })
}

/// Switches for testing on a PC that is in use. Release builds ignore them.
/// CUE_GAIN makes a recording played very quietly loud again. CUE_ASIDE moves the panel that many pixels sideways.
/// CUE_QUIT closes the app properly after that many seconds. CUE_START presses Start listening. CUE_DATA=1 uses data/test and CUE_DATA=2 data/samples, so a test can't touch real files or a real key.
/// CUE_HEARD prints what was heard, which otherwise is never written anywhere.
/// CUE_HANG makes the first window take that many seconds longer to open.
/// CUE_SHOWN turns privacy off, to prove that the capture check can see the panel at all.
pub fn test_switch(name: &str) -> Option<f32> {
    if cfg!(debug_assertions) { std::env::var(name).ok()?.parse().ok() } else { None }
}

/// Never the real clipboard in a test, because what the person copied last is on it.
fn to_clipboard(text: &str) -> bool {
    if test_switch("CUE_ASIDE").is_some() {
        eprintln!("copied: {text}");
        return true;
    }
    clipboard::copy(text)
}

/// A key from the environment, for testing. It is used but never saved.
fn given_key() -> Option<String> {
    std::env::var("DEEPINFRA_API_KEY").ok().map(|k| k.trim().to_string()).filter(|k| !k.is_empty())
}

fn key() -> Result<String> {
    given_key().or_else(|| key::load(&data().join("key"))).ok_or_else(|| "There is no DeepInfra key yet. Open Cue and add one.".into())
}

fn load_sheet() -> Result<Sheet> {
    let path = data().join("facts.json");
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}. Run: cue facts <files>", path.display()))?;
    Ok(Sheet::new(serde_json::from_str(&text)?))
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build()?;
    match args.first().map(String::as_str) {
        Some("facts") => runtime.block_on(read_documents(&args[1..])),
        Some("text") => {
            for part in document::read(Path::new(args.get(1).ok_or("text needs a file")?))? {
                println!("[{}]\n{}", part.place, part.text.trim_end());
            }
            Ok(())
        }
        Some("ask") => runtime.block_on(ask(&args[1..])),
        Some("wav") => play_files(&args[1..], &runtime),
        Some("--app") => panel(Some(apps::App::new(args.get(1).ok_or("--app needs a process id or a program")?)?), runtime),
        None => panel(None, runtime),
        Some(other) => Err(format!("There is no command {other}").into()),
    }
}

async fn read_documents(files: &[String]) -> Result<()> {
    let model = Model::new(key()?)?;
    let work = files.iter().map(|file| {
        let (model, file) = (model.clone(), PathBuf::from(file));
        tokio::spawn(async move {
            let name = file.file_name().unwrap_or_default().to_string_lossy().to_string();
            (setup::read_file(&model, &file, &name).await, name)
        })
    });
    let mut all: Vec<Fact> = vec![];
    for w in work.collect::<Vec<_>>() {
        let (facts, name) = w.await?;
        println!("{name}: {}", facts.as_ref().map_or_else(Clone::clone, |f| format!("{} facts", f.len())));
        all.extend(facts.unwrap_or_default());
    }
    let all = facts::unique(all);
    let found = setup::compare(&model, &all).await?;
    for c in &found {
        println!("Disagree on {}: {}", c.about, c.ids.join(", "));
    }
    setup::save(&data(), &all);
    if found.is_empty() {
        setup::compared(&data()); // or the app compares them again at its next start
    }
    println!("{} facts saved", all.len());
    Ok(())
}

async fn ask(args: &[String]) -> Result<()> {
    let questions = std::fs::read_to_string(args.first().ok_or("ask needs a file")?)?;
    let prompt = args.get(1).map_or_else(|| Ok(include_str!("../prompts/answer.txt").to_string()), std::fs::read_to_string)?;
    let (model, sheet) = (Model::new(key()?)?, load_sheet()?);
    let system: Arc<str> = format!("{}\n{}", prompt.trim_end(), sheet.text).into();
    // DeepInfra allows 200 at once, also for a call that is running with the same key.
    let turns = Arc::new(tokio::sync::Semaphore::new(100));
    let work: Vec<_> = questions.lines().filter(|l| !l.starts_with('#')).filter_map(|l| l.split_once(" | ")).flat_map(|q| [q; 3]).map(|(want, said)| {
        let (model, system, want, said) = (model.clone(), system.clone(), want.to_string(), said.to_string());
        let user = said.split_once(" >> ").map_or_else(|| live::question("", &said), |(before, said)| live::question(before, said));
        let turns = turns.clone();
        tokio::spawn(async move {
            let _turn = turns.acquire().await;
            (model.ask(&system, &user, 120).await, want, said)
        })
    }).collect();
    let (mut right, mut failed, all) = (0, 0, work.len());
    for w in work {
        let (reply, want, said) = w.await?;
        let reply = match reply {
            Ok(reply) => reply,
            Err(e) => {
                failed += 1;
                println!("{said}\n    FAILED: {e}");
                continue;
            }
        };
        let (got, line, fact) = match sheet.read(&reply) {
            facts::Reply::Skip => ("SKIP".to_string(), String::new(), String::new()),
            facts::Reply::None { line } => ("NONE".into(), line, String::new()),
            // "cash+burn" if two things were asked, "arr_2025&arr_2026" for a change
            facts::Reply::Answer { id, line, fact, also: Some(b), .. } => (format!("{id}+{}", b.id), format!("{line} + {}", b.line), fact),
            facts::Reply::Answer { id, line, fact, .. } => (id, line, fact),
        };
        let fits = |x: &str| x == got || fact.contains(x) || x.strip_prefix('=').is_some_and(|x| line.contains(x)); // "=461k" has to be in the answer itself
        if want.split('/').any(fits) { right += 1 } else { println!("{said}\n    wanted {want}, got {got}: {line}") }
    }
    println!("{right} of {all} right{}", if failed > 0 { format!(", {failed} FAILED") } else { String::new() });
    Ok(())
}

fn play_files(files: &[String], runtime: &tokio::runtime::Runtime) -> Result<()> {
    let model = Model::new(key()?)?;
    runtime.spawn(model.clone().stay_open());
    let speech = Speech::load(&home().join("models/speech"))?;
    let (tx, rx) = mpsc::channel();
    let start = Instant::now();
    let mut sounds = vec![];
    for file in files {
        let sound = read_wav(Path::new(file))?;
        sounds.push((file.clone(), sound));
    }
    let feed = tx.clone();
    let gate = Arc::new(sound::Gate::new());
    let begun = gate.set(sound::Now::On);
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(2)); // connections open meanwhile
        for (name, sound) in sounds {
            let (mut all, begin) = (sound, Instant::now());
            let end = all.len();
            all.resize(end + 5 * speech::RATE, 0.0);
            println!("{:7.2}  {name} starts, ends at {:.2}", start.elapsed().as_secs_f32(), start.elapsed().as_secs_f32() + end as f32 / speech::RATE as f32);
            for (i, part) in all.chunks(sound::BLOCK).enumerate() {
                let due = Duration::from_secs_f64((i + 1) as f64 * 0.08);
                std::thread::sleep(due.saturating_sub(begin.elapsed()));
                if feed.send(Event::Sound(begun, part.to_vec())).is_err() {
                    return;
                }
            }
        }
        std::process::exit(0);
    });
    Live::new(load_sheet()?, model, speech, (gate, begun), Arc::default(), runtime.handle().clone(), tx, move |view| println!("{:7.2}  {view}", start.elapsed().as_secs_f32())).run(&rx, &mpsc::channel().1);
    Ok(())
}

/// 16-bit mono at 16 kHz, which is what the test recordings are.
fn read_wav(path: &Path) -> Result<Vec<f32>> {
    let b = std::fs::read(path)?;
    let at = b.windows(4).position(|w| w == b"data").ok_or("not a WAV file")? + 8;
    if b.get(22..28) != Some(&[1, 0, 0x80, 0x3e, 0, 0]) {
        return Err(format!("{} isn't 16 kHz mono", path.display()).into());
    }
    Ok(b[at..].chunks_exact(2).map(|x| f32::from(i16::from_le_bytes([x[0], x[1]])) / 32768.0).collect())
}

#[tauri::command]
fn size(shared: tauri::State<Arc<Shared>>, w: i32, h: i32) {
    shared.panel.resize(w, h);
}

/// A button on a setup screen.
#[tauri::command]
fn act(shared: tauri::State<Arc<Shared>>, name: &str, value: String) {
    let acts = &shared.acts;
    let _ = match name {
        "key" => acts.send(Act::Key(value)),
        "pick" => acts.send(Act::Pick(value)),
        "remove" => acts.send(Act::Remove(value)),
        "start" => acts.send(Act::Start),
        "compare" => acts.send(Act::Compare),
        "add" => {
            let (acts, owner) = (acts.clone(), shared.panel.hwnd().0 as isize);
            std::thread::spawn(move || {
                let _ = acts.send(window::pick_files(owner, document::KINDS).map_or_else(|problem| Act::NotPicked(problem.into()), Act::Add));
            });
            Ok(())
        }
        "test-add" if cfg!(debug_assertions) => acts.send(Act::Add(value.split('|').map(PathBuf::from).collect())),
        _ => Ok(()),
    };
}

/// The page is loaded and can be shown.
#[tauri::command]
fn ready(started: tauri::State<Mutex<Option<mpsc::Sender<()>>>>) {
    if let Some(tx) = started.lock().unwrap().take() {
        let _ = tx.send(());
    }
}

/// What the menu shows and changes.
struct Shared {
    panel: window::Panel,
    menu: window::Menu,
    acts: mpsc::Sender<Act>,
    events: mpsc::Sender<Event>,
    soon: mpsc::Sender<Soon>,
    /// Sound is recorded only while this is on. Changed only while `call` is locked, so the two never disagree.
    gate: Arc<sound::Gate>,
    hearing: Arc<sound::Hearing>,
    call: Mutex<Option<Call>>, // None during setup
    menu_closed: Mutex<Option<Instant>>,
    /// There has been an answer in this call, so there is something to copy.
    answered: AtomicBool,
    /// How much the panel hides of what is behind it, as a step of SOLID.
    solid: AtomicUsize,
    /// Shortcuts that Windows refused, as KEYS writes them. Mostly because another app has them.
    taken: Mutex<Vec<&'static str>>,
}

const SOLID: [f32; 4] = [0.0, 0.33, 0.67, 1.0];

struct Call {
    since: Instant,
    files: usize,
    paused: bool,
}

impl Shared {
    fn status(&self) -> Value {
        let call = self.call.lock().unwrap();
        serde_json::json!({
            "mode": call.as_ref().map_or("setup", |c| if c.paused { "paused" } else { "listening" }),
            "minutes": call.as_ref().map_or(0, |c| c.since.elapsed().as_secs() / 60),
            "files": call.as_ref().map_or(0, |c| c.files),
            "off": call.as_ref().is_some_and(|c| c.paused) && self.panel.hidden(),
            "deaf": call.as_ref().and_then(|_| self.hearing.deaf()).map(|app| serde_json::json!({ "app": app })),
            "solid": self.solid(),
            "copy": call.is_some() && self.answered.load(Relaxed),
            "hidden": self.panel.hidden(),
            "moved": self.panel.moved(),
            "taken": *self.taken.lock().unwrap(),
            "screens": window::screen_count(),
        })
    }

    fn may_take_keyboard(&self, menu: bool, start: bool) -> bool {
        let call = self.call.lock().unwrap();
        window::may_take_keyboard(call.is_some(), call.as_ref().is_some_and(|c| c.paused), test_switch("CUE_ASIDE").is_some(), menu, start)
    }

    fn solid(&self) -> f32 {
        SOLID[self.solid.load(Relaxed).min(SOLID.len() - 1)]
    }

    /// Fainter or stronger by one step, and remembered. Only while the panel is there to see it.
    fn turn(&self, app: &AppHandle, up: bool) {
        if self.panel.hidden() {
            return;
        }
        let now = self.solid.load(Relaxed);
        let next = if up { (now + 1).min(SOLID.len() - 1) } else { now.saturating_sub(1) };
        self.solid.store(next, Relaxed);
        let _ = std::fs::write(data().join("solid"), next.to_string());
        let _ = app.emit("solid", self.solid());
    }

    /// False if there was nothing to change.
    fn listen(&self, on: bool) -> bool {
        let mut call = self.call.lock().unwrap();
        let Some(call) = call.as_mut().filter(|c| c.paused == on) else { return false };
        call.paused = !on;
        self.gate.set(if on { sound::Now::On } else { sound::Now::Paused });
        let _ = self.events.send(Event::Turned);
        true
    }

    /// After sleep: what was said before it is over, and the sound is opened anew. The panel says whether Cue listens, as after a pause.
    fn begin_again(&self) {
        if let Some(call) = self.call.lock().unwrap().as_ref() {
            self.gate.set(if call.paused { sound::Now::Paused } else { sound::Now::On });
            let _ = self.events.send(Event::Turned);
        }
    }

    fn pause(&self) {
        let paused = self.call.lock().unwrap().as_ref().is_some_and(|c| c.paused);
        if !paused || self.show() {
            self.listen(paused);
        }
    }

    /// Brings the panel back if it is hidden. False if it can't be seen, because Windows doesn't confirm that it is hidden from
    /// capture. Then it stays hidden, and nothing may start to listen. Called on the window's own thread, so the answer is there at once.
    fn show(&self) -> bool {
        let hidden = self.panel.hidden();
        if hidden {
            self.panel.toggle();
        }
        let seen = self.panel.seen();
        if hidden && !seen {
            self.panel.toggle();
        }
        seen
    }

    /// Off: not listening and hidden. If the panel is hidden, however that came, it comes back and listens. Only if Cue hid it itself,
    /// because the screen changed, it listens no more than before.
    fn off_or_on(&self) {
        if !self.panel.hidden() {
            self.listen(false);
            return self.panel.toggle();
        }
        let moved = self.panel.moved();
        if self.show() {
            // A change says so by itself. Otherwise the panel says how it is.
            if moved || !self.listen(true) {
                self.say();
            }
        }
    }

    /// For a panel that comes back during a call: whether Cue is listening.
    fn say(&self) {
        if let Some(call) = self.call.lock().unwrap().as_ref() {
            let _ = self.soon.send(Soon::Say(Instant::now(), if call.paused { "paused" } else { "on" }));
        }
    }

    /// Back to a setup screen, also from the middle of a call.
    fn setup(&self, act: Act) {
        let mut call = self.call.lock().unwrap();
        if call.take().is_some() {
            self.gate.set(sound::Now::Off);
            drop(call);
            self.panel.call(false);
            let _ = self.events.send(Event::Turned);
        }
        let _ = self.acts.send(act);
    }

    fn open_menu(&self, app: &AppHandle, x: i32, y: i32) {
        // A click on the icon while the menu is open closes it first, and must not open it again.
        if self.menu_closed.lock().unwrap().is_some_and(|t| t.elapsed() < Duration::from_millis(300)) {
            return;
        }
        self.menu.aim(x, y);
        let _ = app.emit_to("menu", "open", self.status());
    }
}

/// A line of the menu.
#[tauri::command]
fn menu(app: AppHandle, shared: tauri::State<Arc<Shared>>, what: &str) {
    // These two hide it last: only while it is in front may Cue pass the keyboard on to the panel.
    if !matches!(what, "files" | "model") {
        shared.menu.close();
    }
    if matches!(what, "files" | "model" | "keys" | "screen" | "more" | "back") && shared.panel.hidden() {
        shared.panel.toggle();
    }
    match what {
        "pause" => shared.pause(),
        "hide" if !shared.panel.hidden() => shared.panel.toggle(),
        "hide" => {
            if shared.show() {
                shared.say();
            }
        }
        "off" => shared.off_or_on(),
        "files" | "model" => {
            shared.setup(if what == "files" { Act::Files } else { Act::ChangeKey });
            if shared.may_take_keyboard(true, false) {
                shared.panel.typing(true);
                shared.panel.take_keyboard();
            }
            shared.menu.close();
        }
        "keys" => drop(shared.events.send(Event::Keys)),
        // The same as the shortcuts, which another app may have.
        "more" => drop(shared.events.send(Event::More)),
        "back" => drop(shared.events.send(Event::Back)),
        "copy" => drop(shared.soon.send(Soon::Copy(Instant::now(), to_clipboard))),
        "screen" => drop(std::fs::write(data().join("screen"), shared.panel.next_screen())),
        "quit" => app.exit(0),
        "test-open" if cfg!(debug_assertions) => shared.open_menu(&app, 1000, 1000), // as a click on the icon would
        "test-more" if cfg!(debug_assertions) => drop(shared.events.send(Event::More)),
        "test-up" | "test-down" if cfg!(debug_assertions) => shared.turn(&app, what == "test-up"),
        "test-back" if cfg!(debug_assertions) => drop(shared.events.send(Event::Back)),
        "test-woke" if cfg!(debug_assertions) => window::pretend_woke(&shared.panel),
        "test-copied" | "test-moved" if cfg!(debug_assertions) => window::pretend(&shared.panel, what == "test-moved"),
        _ => {}
    }
}

#[tauri::command]
fn menu_ready(shared: tauri::State<Arc<Shared>>, h: i32) {
    shared.menu.open(h);
}

/// How long the last run may take to close before Cue gives up.
const START_WITHIN: Duration = Duration::from_secs(30);

/// How long opening may take in all, if a call to Windows never returns. A start that worked took up to 32 seconds on a PC with every core busy.
const HANG: Duration = Duration::from_secs(60);

/// How long a second Cue waits for the first one to close before it ends.
const CLOSING: Duration = Duration::from_secs(5);

/// Says that Cue couldn't open, and ends it.
fn give_up(screen: String) -> ! {
    window::notice(screen);
    std::process::exit(1)
}

/// Windows that never show up in a screen share. Nothing is visible until it is placed.
fn private_window(app: &tauri::App, name: &str, page: &str, takes_keys: bool, until: Instant) -> Result<WebviewWindow> {
    // WebView2 refuses while a browser process of the last run hangs, seen for up to 50 seconds. It is normally gone within 3.
    // Microsoft says to try again with a new environment, which every build makes.
    loop {
        let made = tauri::WebviewWindowBuilder::new(app, name, tauri::WebviewUrl::App(page.into()))
            .title("Cue")
            .data_directory(data().join("webview")) // everything stays in the app's own folder
            .inner_size(122.0, 5.0)
            .decorations(false)
            .transparent(true)
            .shadow(false)
            .resizable(false)
            .skip_taskbar(true)
            .always_on_top(true)
            .focusable(takes_keys)
            .focused(false)
            .content_protected(test_switch("CUE_SHOWN").is_none())
            .visible(false)
            .build();
        match made {
            Err(e) if Instant::now() < until => {
                eprintln!("{name}: {e}, trying again");
                std::thread::sleep(Duration::from_millis(500));
            }
            made => return Ok(made?),
        }
    }
}

/// A page made in a hidden window draws nothing until it is told that it is visible.
fn wake(page: &WebviewWindow) {
    let _ = page.with_webview(|w| unsafe {
        let c = w.controller();
        let _ = c.SetIsVisible(false);
        let _ = c.SetIsVisible(true);
    });
}

fn panel(only: Option<apps::App>, runtime: tokio::runtime::Runtime) -> Result<()> {
    let bell = match window::start_once(&data(), CLOSING) {
        window::Start::First(bell) => bell,
        window::Start::Second => {
            eprintln!("Cue is already open");
            return Ok(());
        }
    };
    let opening = window::Opening::now();
    let (acts, acted) = mpsc::channel::<Act>();
    let (tx, rx) = mpsc::channel::<Event>();
    let (soon, asked_soon) = mpsc::channel::<Soon>();
    let (page_ready, wait_for_page) = mpsc::channel::<()>();
    let handle = runtime.handle().clone();
    tauri::Builder::default()
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .manage(Mutex::new(Some(page_ready)))
        .invoke_handler(tauri::generate_handler![size, ready, act, menu, menu_ready])
        .setup(move |app| {
            let screen = std::fs::read_to_string(data().join("screen")).unwrap_or_default();
            let until = Instant::now() + START_WITHIN;
            // Opening happens on this thread, so only another one can notice that it hangs. Whoever sets this first decides.
            let decided = Arc::new(AtomicBool::new(false));
            let (late, on) = (decided.clone(), screen.clone());
            std::thread::spawn(move || {
                std::thread::sleep(HANG);
                if !late.swap(true, Relaxed) {
                    eprintln!("Cue can't open: Windows doesn't answer");
                    give_up(on);
                }
            });
            std::thread::sleep(Duration::from_secs_f32(test_switch("CUE_HANG").unwrap_or(0.0)));
            let pages = private_window(app, "menu", "menu.html", true, until)
                // Last, because its page talks to the app as soon as it loads.
                .and_then(|menu| Ok((menu, private_window(app, "panel", "panel.html", false, until)?)));
            while decided.swap(true, Relaxed) {
                std::thread::sleep(Duration::from_secs(1)); // too late: the notice is up, and Cue ends with it
            }
            let (menu_page, page) = match pages {
                Ok(pages) => pages,
                Err(e) => {
                    eprintln!("Cue can't open: {e}");
                    give_up(screen);
                }
            };
            let shared = Arc::new(Shared {
                panel: window::Panel::new(page.hwnd()?, screen),
                menu: window::Menu::new(menu_page.hwnd()?),
                acts: acts.clone(),
                events: tx.clone(),
                soon: soon.clone(),
                gate: Arc::new(sound::Gate::new()),
                hearing: Arc::default(),
                call: Mutex::new(None),
                menu_closed: Mutex::new(None),
                answered: AtomicBool::new(false),
                solid: AtomicUsize::new(std::fs::read_to_string(data().join("solid")).ok().and_then(|x| x.trim().parse().ok()).unwrap_or(2)),
                taken: Mutex::default(),
            });
            app.manage(shared.clone());

            let s = shared.clone();
            menu_page.on_window_event(move |e| {
                if let WindowEvent::Focused(false) = e {
                    s.menu.close();
                    *s.menu_closed.lock().unwrap() = Some(Instant::now());
                }
            });
            let s = shared.clone();
            TrayIconBuilder::new()
                .icon(app.default_window_icon().ok_or("the icon is missing")?.clone())
                .on_tray_icon_event(move |tray, e| {
                    if let TrayIconEvent::Click { position, rect, button_state: MouseButtonState::Up, .. } = e {
                        let (icon, size) = (rect.position.to_physical::<i32>(1.0), rect.size.to_physical::<i32>(1.0)); // both are pixels already
                        let (x, y) = window::menu_spot((position.x as i32, position.y as i32), (icon.x, icon.y), (size.width, size.height));
                        s.open_menu(tray.app_handle(), x, y);
                    }
                })
                .build(app)?;

            for ((_, name), code) in KEYS.into_iter().zip([Code::Escape, Code::Enter, Code::Backspace, Code::KeyG, Code::ArrowDown, Code::ArrowUp]) {
                let s = shared.clone();
                let taken = app.global_shortcut().on_shortcut(Shortcut::new(Some(Modifiers::CONTROL | Modifiers::ALT), code), move |app, _, e| {
                    if e.state() == ShortcutState::Pressed {
                        let _ = match code {
                            Code::KeyG if s.panel.hidden() => Ok(()), // nothing would say so
                            Code::KeyG => Ok(drop(s.soon.send(Soon::Copy(Instant::now(), to_clipboard)))),
                            Code::ArrowDown | Code::ArrowUp => Ok(s.turn(app, code == Code::ArrowUp)),
                            Code::Enter => s.events.send(Event::More),
                            Code::Backspace => s.events.send(Event::Back),
                            _ => Ok(s.off_or_on()),
                        };
                    }
                });
                if let Err(e) = taken {
                    eprintln!("{name} doesn't work: {e}");
                    shared.taken.lock().unwrap().push(name);
                }
            }

            let (page_up, page_is_up) = mpsc::channel::<()>();
            let s = shared.clone();
            std::thread::spawn(move || {
                let _ = wait_for_page.recv();
                let _ = page.emit("solid", s.solid()); // before anything is shown
                let _ = page_up.send(());
                wake(&page);
                wake(&menu_page);
                let mut last = Instant::now();
                loop {
                    let gap = std::mem::replace(&mut last, Instant::now()).elapsed();
                    if window::woke(&s.panel, gap > Duration::from_secs(5)) {
                        eprintln!("the PC was asleep");
                        s.begin_again();
                    }
                    window::watch(&s.panel, &s.menu);
                    std::thread::sleep(Duration::from_millis(200));
                }
            });

            if let Some(bell) = bell {
                let s = shared.clone();
                std::thread::spawn(move || {
                    while bell.wait() {
                        // During setup the panel itself is enough to see. In a call it can be next to nothing.
                        if s.panel.bring_back() && let Some(call) = s.call.lock().unwrap().as_ref() {
                            // The lock is held meanwhile, so a pause can't come in between.
                            let _ = soon.send(Soon::Say(Instant::now(), if call.paused { "paused" } else { "open" }));
                        }
                    }
                });
            }

            if let Some(seconds) = test_switch("CUE_QUIT") {
                let app = app.handle().clone();
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_secs_f32(seconds));
                    app.exit(0);
                });
            }

            let out = app.handle().clone();
            std::thread::spawn(move || {
                let _ = page_is_up.recv(); // a view sent before that would be lost
                let start = Instant::now();
                let (s, opened) = (shared.clone(), Arc::new(AtomicBool::new(false)));
                let show = move |mut view: Value| {
                    let state = view["state"].as_str().unwrap_or("rest").to_string();
                    let typing = matches!(state.as_str(), "key" | "files");
                    let again = view["again"] == true; // it was covered for a moment
                    if let Some(v) = view.as_object_mut() {
                        v.remove("again");
                    }
                    if state == "answer" {
                        s.answered.store(true, Relaxed);
                    }
                    // Over slides or a video the panel keeps to a single line.
                    if !typing && state != "rest" && s.panel.full_screen() {
                        view["one"] = true.into();
                    }
                    let taken = s.taken.lock().unwrap().clone();
                    if state == "files" && !taken.is_empty() {
                        view["taken"] = taken.into();
                    } else if let Some(keys) = view.get_mut("keys").and_then(Value::as_array_mut) {
                        keys.iter_mut().for_each(|k| k["taken"] = taken.iter().any(|t| k["keys"] == *t).into());
                    }
                    if cfg!(debug_assertions) {
                        eprintln!("{:7.2}  {view}", start.elapsed().as_secs_f32());
                    }
                    s.panel.typing(typing);
                    let _ = out.emit_to("panel", "view", &view);
                    s.panel.raise(state != "rest" && !again);
                    // With the first screen only. If the person has gone somewhere else meanwhile, the keyboard stays there.
                    if !opened.swap(true, Relaxed) && typing && s.may_take_keyboard(false, true) {
                        s.panel.take_keyboard_since(opening);
                    }
                };
                if test_switch("CUE_START").is_some() {
                    let _ = acts.send(Act::Start);
                }
                // Loading takes seconds, so it happens during setup and listening can start at once.
                let mut loading = Some(std::thread::spawn(|| Speech::load(&home().join("models/speech"))));
                let mut speech = None;
                let mut recording = false;
                loop {
                    let setup = Setup { data: data(), runtime: handle.clone(), tx: acts.clone(), show: show.clone() };
                    let Some((model, facts)) = setup.run(&acted, given_key()) else { return };
                    while rx.try_recv().is_ok() {} // left over from before
                    while asked_soon.try_recv().is_ok() {}
                    let files = facts.iter().map(|f| &f.file).collect::<std::collections::HashSet<_>>().len();
                    shared.panel.call(true);
                    shared.answered.store(false, Relaxed);
                    // Nothing is heard before this point. From here sound is kept even if the model is still loading, and read once it is ready.
                    let begun = {
                        let mut call = shared.call.lock().unwrap();
                        *call = Some(Call { since: Instant::now(), files, paused: false });
                        shared.gate.set(sound::Now::On)
                    };
                    show(serde_json::json!({ "state": "rest" }));
                    shared.panel.give_back();
                    let connections = handle.spawn(model.clone().stay_open());
                    if !std::mem::replace(&mut recording, true) {
                        let (hear, only, s, gain) = (tx.clone(), only.clone(), shared.clone(), test_switch("CUE_GAIN").unwrap_or(1.0));
                        std::thread::spawn(move || {
                            let send = |stretch, x: Vec<f32>| hear.send(Event::Sound(stretch, x.into_iter().map(|x| x * gain).collect())).is_ok();
                            sound::listen(only, &s.gate, &s.hearing, send);
                        });
                    }
                    if let Some(thread) = loading.take() {
                        // Until the model is there nobody reads the events, so a pause is shown from here, and leaving doesn't wait.
                        let (mut paused, mut open) = (false, None::<Instant>);
                        while !thread.is_finished() {
                            let Some(now) = shared.call.lock().unwrap().as_ref().map(|c| c.paused) else { break };
                            if now != paused {
                                (paused, open) = (now, (!now).then(Instant::now));
                                show(serde_json::json!({ "state": if now { "paused" } else { "on" } }));
                            }
                            // A second start. While it is paused the panel says so already.
                            if let Ok(Soon::Say(_, say)) = asked_soon.try_recv() && !paused {
                                open = Some(Instant::now());
                                show(serde_json::json!({ "state": say }));
                            }
                            if open.is_some_and(|t| t.elapsed() > BRIEF) {
                                open = None;
                                show(serde_json::json!({ "state": "rest" }));
                            }
                            std::thread::sleep(Duration::from_millis(50));
                        }
                        if shared.call.lock().unwrap().is_none() {
                            connections.abort();
                            loading = Some(thread);
                            continue;
                        }
                        if open.is_some() {
                            show(serde_json::json!({ "state": "rest" }));
                        }
                        match thread.join().unwrap_or_else(|_| Err("it stopped while loading".into())) {
                            Ok(s) => speech = Some(s),
                            Err(e) => {
                                eprintln!("speech: {e}");
                                return show(serde_json::json!({ "state": "problem", "line": "The speech model is missing or damaged" }));
                            }
                        }
                        eprintln!("{:7.2}  ready", start.elapsed().as_secs_f32());
                    }
                    let Some(ears) = speech.take() else { return };
                    speech = Live::new(Sheet::new(facts), model, ears, (shared.gate.clone(), begun), shared.hearing.clone(), handle.clone(), tx.clone(), show.clone()).run(&rx, &asked_soon);
                    connections.abort();
                }
            });
            Ok(())
        })
        .run(tauri::generate_context!())?;
    drop(runtime);
    Ok(())
}
