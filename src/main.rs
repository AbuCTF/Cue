//! cue                       the panel, listening to everything this PC plays
//! cue --app <process id>    listens to one app only. With the path of a program instead, Cue also finds it again after it was closed
//! cue facts <file>...       reads documents into data/facts.json
//! cue text <file>           prints what Cue reads from a file
//! cue ask <file> [prompt]   asks written questions three times each and counts the right answers. See checks/questions
//! cue notes <folder>...     prints the notes of written calls, without a connection. The folder holds call.json and words.jsonl
//! cue wav <file>...         plays recordings through the whole thing without a window or a sound, and prints what would show
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod apps;
mod awake;
mod calls;
mod likely;
mod clipboard;
mod document;
mod facts;
mod key;
mod live;
mod model;
mod screens;
mod setup;
mod sound;
mod speech;
mod window;

use apps::{App, Row};
use facts::{Fact, Sheet};
use live::{BRIEF, Event, KEYS, Live, Soon};
use model::Model;
use screens::{Front, Wish};
use serde_json::Value;
use std::collections::HashMap;
use setup::{Act, Setup};
use speech::Speech;
use window::Side;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, Mutex, Weak, mpsc};
use std::time::{Duration, Instant};
use tauri::tray::{MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, WebviewWindow, WindowEvent};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

/// The folder with models/ and data/: the program's own. While developing it's the project, further up.
fn home() -> PathBuf {
    let here = std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf)).unwrap_or_default();
    if TESTING { further_up(&here) } else { here }
}

fn further_up(here: &Path) -> PathBuf {
    here.ancestors().find(|p| p.join("models").is_dir()).unwrap_or(here).to_path_buf()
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
/// CUE_HANG makes the first window take that many seconds longer to open. CUE_LATE makes Cue give up opening after that many, not after three minutes.
/// CUE_SCALE=1.25 places everything as if the displays were scaled to 125%, for checks/place.sh.
/// CUE_SHOWN turns privacy off, to prove that the capture check can see the panel at all.
pub fn test_switch(name: &str) -> Option<f32> {
    if TESTING { std::env::var(name).ok()?.parse().ok() } else { None }
}

/// Off in Cue.exe. release.sh and pack.sh look into the finished program, where the names of the switches are only there if this is on.
pub const TESTING: bool = cfg!(any(debug_assertions, feature = "check"));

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
            for part in document::read(Path::new(args.get(1).ok_or("text needs a file")?))?.0 {
                println!("[{}]\n{}", part.place, part.text.trim_end());
            }
            Ok(())
        }
        Some("ask") => runtime.block_on(ask(&args[1..])),
        Some("notes") => notes(&args[1..]),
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

fn notes(folders: &[String]) -> Result<()> {
    for folder in folders {
        println!("{}", serde_json::to_string_pretty(&calls::of_folder(Path::new(folder))?)?);
    }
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
        let user = live::as_asked(&said);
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
        let (got, line, fact) = match live::read_asked(&sheet, &said, &reply) {
            facts::Reply::Skip => ("SKIP".to_string(), String::new(), String::new()),
            facts::Reply::None { line } => ("NONE".into(), line, String::new()),
            // "cash+burn" if two things were asked, "arr_2025&arr_2026" for a change
            facts::Reply::Answer { id, line, fact, also: Some(b), .. } => (format!("{id}+{}", b.id), format!("{line} + {}", b.line), fact),
            facts::Reply::Answer { id, line, fact, .. } => (id, line, fact),
        };
        if live::as_wanted(&want, &got, &line, &fact) { right += 1 } else { println!("{said}\n    wanted {want}, got {got}: {line}") }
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
    Live::new(load_sheet()?, model, speech, (gate, begun), Arc::default(), Arc::default(), runtime.handle().clone(), tx, move |view| println!("{:7.2}  {view}", start.elapsed().as_secs_f32())).run(&rx, &mpsc::channel().1);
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
fn size(shared: tauri::State<Arc<Shared>>, w: i32, h: i32, side: Option<String>, moved: Option<u32>) {
    shared.panel.resize(w, h, side.and_then(|s| Side::named(&s)).unwrap_or_default(), moved.unwrap_or(0));
}

/// A button on a setup screen.
#[tauri::command]
fn act(app: AppHandle, shared: tauri::State<Arc<Shared>>, name: &str, value: String) {
    let acts = &shared.acts;
    let _ = match name {
        "key" => acts.send(Act::Key(value)),
        "pick" => acts.send(Act::Pick(value)),
        "remove" => acts.send(Act::Remove(value)),
        "facts" => acts.send(Act::Facts(value)),
        "start" => acts.send(Act::Start),
        "past" => acts.send(Act::Past),
        "likely" => acts.send(Act::Likely),
        "guess" => acts.send(Act::Guess(value)),
        "fill" => acts.send(Act::Fill(value)),
        "drop" => acts.send(Act::Drop(value)),
        "notes" => acts.send(Act::Notes(value)),
        "copy" => acts.send(Act::Copy(value)),
        "keep" => acts.send(Act::Keep(value)),
        "delete" => acts.send(Act::Delete(value)),
        "goon" => acts.send(Act::GoOn(value)),
        "done" => acts.send(Act::Done),
        "compare" => acts.send(Act::Compare),
        "length" => return aside(app, shared.inner(), move |s, app| s.plan(app, &value)),
        "listen" => return aside(app, shared.inner(), |s, app| s.open_page(app, Page::Apps)),
        "screens" => return aside(app, shared.inner(), |s, app| s.open_page(app, Page::Screens)),
        "call" => return aside(app, shared.inner(), |s, app| s.open_page(app, Page::Call)),
        "app" => return aside(app, shared.inner(), move |s, app| s.choose(app, &value)),
        "screen" => return aside(app, shared.inner(), move |s, app| s.choose_screen(app, &value)),
        // From one of the pages that lie over the others, or else from the facts of a file.
        "back" => {
            return aside(app, shared.inner(), |s, app| {
                if !s.go_back(app) {
                    let _ = s.acts.send(Act::Back);
                }
            });
        }
        "add" => {
            let (acts, owner) = (acts.clone(), shared.panel.hwnd().0 as isize);
            std::thread::spawn(move || {
                let _ = acts.send(window::pick_files(owner, document::KINDS).map_or_else(|problem| Act::NotPicked(problem.into()), Act::Add));
            });
            Ok(())
        }
        "test-add" if TESTING => acts.send(Act::Add(value.split('|').map(PathBuf::from).collect())),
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
    /// How long the next call is planned to be, in minutes. 0 for no end. Not remembered.
    planned: AtomicU32,
    /// The call that is going on or was the last one, for the notes when the person quits. It is gone once nothing else needs it any more.
    last: Mutex<Weak<calls::Now>>,
    menu_closed: Mutex<Option<Instant>>,
    /// There has been an answer in this call, so there is something to copy.
    answered: AtomicBool,
    /// How much the panel hides of what is behind it, as a step of SOLID.
    solid: AtomicUsize,
    /// Where the person wants the panel, for each monitor.
    sides: Mutex<HashMap<String, Side>>,
    /// The app that Cue listens to, or nothing for everything.
    only: Mutex<Option<App>>,
    list: Mutex<List>,
    /// Held from deciding what goes on the panel until it is there, or the list could cover an answer that came at the same moment.
    /// Never taken on the window's own thread, which the others may need meanwhile.
    drawing: Mutex<()>,
    begun: Instant,
    /// What the page was last told about that.
    told: Mutex<Option<(Side, Option<i32>)>>,
    /// Shortcuts that Windows refused, as KEYS writes them. Mostly because another app has them.
    taken: Mutex<Vec<&'static str>>,
    /// The screen the person wants Cue on, and the one they are working on.
    wish: Mutex<Wish>,
    front: Mutex<Front>,
    /// What the panel shows, and its line. Changed only while `drawing` is held.
    up: Mutex<(String, String)>,
    /// How big everything is, as a step of SIZES.
    scale: AtomicUsize,
    /// Counts the samples of a new size, so an older one doesn't end a newer one.
    samples: AtomicUsize,
}

const SIZES: [&str; 3] = ["small", "medium", "large"];
/// How long a line in the new size is up.
const SAMPLE: Duration = Duration::from_secs(3);

/// What the person chose, and the display to begin on.
fn first_screen() -> (Wish, String) {
    let all = screens::places();
    let wish = Wish::saved(&std::fs::read_to_string(data().join("screen")).unwrap_or_default(), &all);
    let display = match &wish {
        Wish::Main => String::new(), // whichever is the main one
        _ => screens::aim(&wish, &all, "", screens::in_front(&all).as_deref()).map(|p| p.display.clone()).unwrap_or_default(),
    };
    (wish, display)
}

const SOLID: [f32; 4] = [0.0, 0.33, 0.67, 1.0];

/// For the pages over the others: not on the window's own thread, because asking Windows about every sound output can take a moment.
fn aside(app: AppHandle, shared: &Arc<Shared>, what: impl FnOnce(&Shared, &AppHandle) + Send + 'static) {
    let shared = shared.clone();
    std::thread::spawn(move || what(&shared, &app));
}

/// What can lie over the other views.
#[derive(Clone, Copy, PartialEq, Default)]
enum Page {
    #[default]
    Apps,
    Screens,
    /// How this call is set. The two lists can be opened from there, and lead back to it.
    Call,
}

/// One of these pages. It lies over whatever is showing, which goes on underneath and is kept here until the page closes.
#[derive(Default)]
struct List {
    page: Page,
    from_call: bool,
    touched: Option<Instant>, // open since then, or clicked last
    looked: Option<Instant>,
    rows: Vec<Row>,
    shown: Value,
    under: Value,
}

/// How long it stays open during a call if nobody clicks.
const LIST: Duration = Duration::from_secs(25);

/// What `shift` has saved.
fn sides() -> HashMap<String, Side> {
    let saved: HashMap<String, String> = std::fs::read(data().join("places")).ok().and_then(|x| serde_json::from_slice(&x).ok()).unwrap_or_default();
    saved.into_iter().filter_map(|(m, s)| Some((m, Side::named(&s)?))).collect()
}

struct Call {
    now: Arc<calls::Now>,
    files: usize,
    paused: bool,
}

impl Shared {
    fn status(&self) -> Value {
        let call = self.call.lock().unwrap();
        let mut status = serde_json::json!({
            "mode": call.as_ref().map_or("setup", |c| if c.paused { "paused" } else { "listening" }),
            "minutes": call.as_ref().map_or(0, |c| calls::gone(c.now.begun).as_secs() / 60),
            "files": call.as_ref().map_or(0, |c| c.files),
            "off": call.as_ref().is_some_and(|c| c.paused) && self.panel.hidden(),
            "deaf": call.as_ref().and_then(|_| self.hearing.deaf()).map(|app| serde_json::json!({ "app": app })),
            "solid": self.solid(),
            "app": self.only.lock().unwrap().as_ref().map(|a| a.name.clone()),
            "copy": call.is_some() && self.answered.load(Relaxed),
            "hidden": self.panel.hidden(),
            "moved": self.panel.moved(),
            "taken": *self.taken.lock().unwrap(),
            "size": self.size(),
        });
        match &*call {
            Some(c) => status["of"] = c.now.planned.load(Relaxed).into(),
            None => status["past"] = calls::past(&data())["calls"].as_array().map_or(0, Vec::len).into(),
        }
        if !apps::supported() {
            status.as_object_mut().unwrap().remove("app");
        }
        if let Some(name) = self.screen() {
            status["screen"] = name.into();
        }
        status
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

    fn size(&self) -> &'static str {
        SIZES[self.scale.load(Relaxed).min(SIZES.len() - 1)]
    }

    /// Smaller or bigger, and remembered. The page changes with its next view, so if nothing is up in a call, a line shows what it looks like.
    fn resize(&self, app: &AppHandle, size: &str) {
        let Some(step) = SIZES.iter().position(|s| *s == size) else { return };
        self.scale.store(step, Relaxed);
        let _ = std::fs::write(data().join("size"), size);
        let _ = app.emit("scale", size);
        let this = self.samples.fetch_add(1, Relaxed) + 1;
        {
            let _one = self.drawing.lock().unwrap();
            let free = matches!(self.up.lock().unwrap().0.as_str(), "rest" | "sample") && self.call.lock().unwrap().is_some();
            if !free || self.panel.hidden() {
                return;
            }
            self.draw(app, serde_json::json!({ "state": "sample" }));
        }
        std::thread::sleep(SAMPLE);
        let _one = self.drawing.lock().unwrap();
        if self.samples.load(Relaxed) == this && self.up.lock().unwrap().0 == "sample" {
            let under = self.list.lock().unwrap().under.clone();
            self.draw(app, under);
        }
    }

    /// The name of the screen Cue is on, or that it follows. None if there is only one.
    fn screen(&self) -> Option<String> {
        let all = screens::places();
        screens::said(&self.wish.lock().unwrap(), &all, &self.on(&all))
    }

    /// The screen Cue is on right now.
    fn on(&self, all: &[screens::Place]) -> String {
        let display = self.panel.display();
        all.iter().find(|p| p.display == display).or_else(|| all.iter().find(|p| p.main)).map(|p| p.id.clone()).unwrap_or_default()
    }

    /// Takes the panel to the screen it belongs on, if it may go there now. Only while `drawing` is held, so no answer comes in between.
    /// True if it goes.
    fn go_along(&self, all: &[screens::Place], free: bool) -> bool {
        let wish = self.wish.lock().unwrap().clone();
        let front = self.front.lock().unwrap().screen().map(str::to_string);
        let (call, hidden) = (self.call.lock().unwrap().is_some(), self.panel.hidden());
        let to = screens::step(&wish, all, &self.on(all), front.as_deref(), call, hidden, free);
        if let Some(to) = to {
            self.panel.go(&to.display, false);
        }
        to.is_some()
    }

    /// Called a few times a second.
    fn follow(&self) {
        let open = self.list.lock().unwrap().touched.is_some();
        // On the main screen Windows' own word is enough. While the list is open the person may be about to choose Follow me.
        if !open && matches!(*self.wish.lock().unwrap(), Wish::Main) {
            return;
        }
        let all = screens::places();
        self.front.lock().unwrap().see(screens::in_front(&all), Instant::now());
        let _one = self.drawing.lock().unwrap();
        let free = matches!(self.up.lock().unwrap().0.as_str(), "" | "rest") && self.list.lock().unwrap().touched.is_none();
        self.go_along(&all, free);
    }

    /// A screen from the list, or "follow". It counts for this call too, and for every one after it.
    fn choose_screen(&self, app: &AppHandle, id: &str) {
        let all = screens::places();
        let Some(wish) = Wish::picked(id, &all) else { return };
        let _ = std::fs::write(data().join("screen"), serde_json::to_string(&wish).unwrap_or_default());
        let front = self.front.lock().unwrap().screen().map(str::to_string);
        let to = screens::aim(&wish, &all, &self.on(&all), front.as_deref()).map(|p| p.display.clone());
        *self.wish.lock().unwrap() = wish;
        if let Some(to) = to {
            self.panel.go(&to, true);
        }
        self.go_back(app);
        if self.may_take_keyboard(true, false) {
            self.panel.done(); // it was hidden while it moved, and lost the keyboard with that
            self.panel.take_keyboard();
        }
    }

    /// Puts a view on the panel. While one of the pages is open, only what matters more takes its place, and the rest waits under it.
    /// True if it is a setup screen.
    fn put(&self, app: &AppHandle, view: Value) -> bool {
        let _one = self.drawing.lock().unwrap();
        let state = view["state"].as_str().unwrap_or("rest").to_string();
        if state == "answer" {
            self.answered.store(true, Relaxed);
        }
        {
            let mut list = self.list.lock().unwrap();
            list.under = view.clone();
            if list.touched.is_some() && matches!(state.as_str(), "files" | "facts" | "rest" | "nosound" | "ask" | "on") {
                return false;
            }
            list.touched = None;
        }
        self.draw(app, view)
    }

    fn draw(&self, app: &AppHandle, mut view: Value) -> bool {
        let state = view["state"].as_str().unwrap_or("rest").to_string();
        let line = view["line"].as_str().unwrap_or_default().to_string();
        let new = {
            let up = self.up.lock().unwrap();
            screens::is_new((&up.0, &up.1), (&state, &line))
        };
        let elsewhere = !matches!(*self.wish.lock().unwrap(), Wish::Main);
        if new && state != "rest" && elsewhere && self.go_along(&screens::places(), true) { // before anything that depends on the screen
            view["moved"] = self.panel.wait_for_page().into();
        }
        *self.up.lock().unwrap() = (state.clone(), line);
        let list = matches!(state.as_str(), "listen" | "screens");
        let typing = matches!(state.as_str(), "key" | "files" | "facts" | "call" | "notes" | "past" | "likely") || list && self.call.lock().unwrap().is_none();
        let again = view["again"] == true; // it was covered for a moment
        if let Some(v) = view.as_object_mut() {
            v.remove("again");
        }
        // Over slides or a video the panel keeps to a single line.
        if !typing && !list && state != "rest" && self.panel.full_screen() {
            view["one"] = true.into();
        }
        if state == "files" {
            view["call"] = self.how();
        }
        let taken = self.taken.lock().unwrap().clone();
        if state == "files" && !taken.is_empty() {
            view["taken"] = taken.into();
        } else if let Some(keys) = view.get_mut("keys").and_then(Value::as_array_mut) {
            keys.iter_mut().for_each(|k| k["taken"] = taken.iter().any(|t| k["keys"] == *t).into());
        }
        if TESTING {
            // The names of the apps on this PC and what is in the files are nobody's business, also not in a test's log.
            let text = if list || matches!(state.as_str(), "facts" | "call" | "notes" | "past" | "likely") { format!(r#"{{"state":"{state}"}}"#) } else { view.to_string() };
            eprintln!("{:7.2}  {text}", self.begun.elapsed().as_secs_f32());
        }
        if self.panel.typing(typing, list) {
            self.tell_place(app); // before the view, so the page draws it in the right place at once
        }
        let _ = app.emit_to("panel", "view", &view);
        self.panel.raise(state != "rest" && !again);
        typing
    }

    /// How this call is set. What this PC has no choice in is left out.
    fn how(&self) -> Value {
        let mut how = serde_json::json!({});
        if apps::supported() {
            how["app"] = self.only.lock().unwrap().as_ref().map(|a| a.name.clone()).into();
        }
        if let Some(name) = self.screen() {
            how["screen"] = name.into();
        }
        how["minutes"] = self.planned.load(Relaxed).into();
        how
    }

    /// The planned length of the next call, from the page that says how it is set.
    fn plan(&self, app: &AppHandle, minutes: &str) {
        let Some(minutes) = minutes.parse().ok().filter(|m| [0, 30, 45, 60].contains(m)) else { return };
        self.planned.store(minutes, Relaxed);
        let _one = self.drawing.lock().unwrap();
        if self.list.lock().unwrap().touched.is_some() {
            self.draw_page(app, true);
        }
    }

    /// The page that is open. None if it has nothing to show any more.
    fn page(&self, page: Page) -> Option<Value> {
        let mut view = match page {
            Page::Apps => {
                let rows: Vec<Value> = self.list.lock().unwrap().rows.iter().map(Row::view).collect();
                serde_json::json!({ "apps": rows, "chosen": self.only.lock().unwrap().as_ref().map(|a| a.id().to_string()) })
            }
            Page::Screens => screens::rows(&self.wish.lock().unwrap(), &screens::places())?,
            Page::Call => self.how(),
        };
        view["state"] = ["listen", "screens", "call"][page as usize].into();
        Some(view)
    }

    /// Draws the open page, unless it is up like that already. Only while `drawing` is held. False if it has nothing to show any more.
    fn draw_page(&self, app: &AppHandle, again: bool) -> bool {
        let page = self.list.lock().unwrap().page;
        let Some(view) = self.page(page) else { return false };
        if again && std::mem::replace(&mut self.list.lock().unwrap().shown, view.clone()) == view {
            return true;
        }
        self.list.lock().unwrap().shown = view.clone();
        self.draw(app, { let mut v = view; v["again"] = again.into(); v });
        true
    }

    fn open_page(&self, app: &AppHandle, page: Page) {
        if page == Page::Apps && !apps::supported() || page == Page::Call && self.call.lock().unwrap().is_some() {
            return;
        }
        let only = self.only.lock().unwrap().clone();
        let rows = if page == Page::Apps { apps::update(vec![], apps::playing(&[]), only.as_ref()) } else { vec![] };
        if self.page(page).is_none() {
            return;
        }
        let _one = self.drawing.lock().unwrap();
        {
            let mut list = self.list.lock().unwrap();
            list.from_call = page != Page::Call && list.touched.is_some() && (list.page == Page::Call || list.from_call);
            (list.page, list.touched, list.looked, list.rows) = (page, Some(Instant::now()), Some(Instant::now()), rows);
        }
        self.draw_page(app, false);
    }

    /// To where the open page was opened from. False if none is open.
    fn go_back(&self, app: &AppHandle) -> bool {
        let to_call = {
            let list = self.list.lock().unwrap();
            list.touched.is_some() && list.from_call
        };
        if to_call {
            self.open_page(app, Page::Call);
        }
        to_call || self.close_list(app)
    }

    /// What was under it comes back. False if it isn't open, for example because something else has taken its place.
    fn close_list(&self, app: &AppHandle) -> bool {
        let _one = self.drawing.lock().unwrap();
        let mut under = {
            let mut list = self.list.lock().unwrap();
            if list.touched.take().is_none() {
                return false;
            }
            list.under.clone()
        };
        under["again"] = true.into();
        self.draw(app, under);
        true
    }

    /// An app from the list, or everything if `id` is empty. It counts even if an answer has just taken the list's place.
    fn choose(&self, app: &AppHandle, id: &str) {
        let row = self.list.lock().unwrap().rows.iter().find(|r| r.id == id).map(Row::app);
        if row.is_none() && !id.is_empty() {
            return;
        }
        let file = data().join("app");
        let _ = row.as_ref().map_or_else(|| std::fs::remove_file(&file), |a| std::fs::write(&file, a.save()));
        let changed = {
            let mut only = self.only.lock().unwrap();
            let before = only.as_ref().map(|a| a.id().to_string());
            let changed = before.as_deref() != row.as_ref().map(|a| a.id());
            *only = row;
            changed
        };
        self.go_back(app);
        if changed {
            self.begin_again();
        }
    }

    /// Called a few times a second. Brings the open page up to date once a second, and closes it if it is forgotten in a call.
    fn keep_list(&self, app: &AppHandle) {
        let (page, old, touched) = {
            let mut list = self.list.lock().unwrap();
            let (Some(touched), Some(looked)) = (list.touched, list.looked) else { return };
            if looked.elapsed() < Duration::from_secs(1) {
                return;
            }
            list.looked = Some(Instant::now());
            (list.page, list.rows.clone(), touched)
        };
        if touched.elapsed() > LIST && self.call.lock().unwrap().is_some() {
            self.close_list(app);
            return;
        }
        let only = self.only.lock().unwrap().clone();
        let new = if page == Page::Apps { apps::update(old.clone(), apps::playing(&old), only.as_ref()) } else { old };
        let there = {
            let _one = self.drawing.lock().unwrap();
            let mut list = self.list.lock().unwrap();
            if list.touched != Some(touched) {
                return; // closed, or opened anew, meanwhile
            }
            list.rows = new;
            drop(list);
            self.draw_page(app, true)
        };
        if !there {
            self.go_back(app); // only one screen is left
        }
    }

    /// One step to the left or the right, remembered for this monitor. Only in a call and while the panel is there to see it.
    fn shift(&self, app: &AppHandle, to: impl Fn(Side) -> Side) {
        let in_call = self.call.lock().unwrap().is_some();
        let Some(monitor) = self.panel.monitor().filter(|_| in_call && !self.panel.hidden()) else { return };
        {
            let mut sides = self.sides.lock().unwrap();
            let side = sides.entry(monitor).or_default();
            *side = to(*side);
            let text: serde_json::Map<String, Value> = sides.iter().map(|(m, s)| (m.clone(), s.name().into())).collect();
            let _ = std::fs::write(data().join("places"), Value::from(text).to_string());
        }
        self.tell_place(app);
    }

    /// Tells the page where to draw the panel, if that has changed. The window follows once the page has.
    fn tell_place(&self, app: &AppHandle) {
        let wish = self.panel.monitor().and_then(|m| self.sides.lock().unwrap().get(&m).copied()).unwrap_or_default();
        let place = self.panel.room(wish);
        if self.told.lock().unwrap().replace(place) != Some(place) {
            let _ = app.emit_to("panel", "place", serde_json::json!({ "side": place.0.name(), "room": place.1 }));
        }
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

    /// Whether the PC has to stay awake: Cue listens, and the call isn't over.
    fn busy(&self) -> bool {
        self.call.lock().unwrap().as_ref().is_some_and(|c| !c.paused && !c.now.over.load(Relaxed))
    }

    /// Back to a setup screen, also from the middle of a call. Without an act it is the notes of that call.
    fn setup(&self, act: Option<Act>) {
        self.list.lock().unwrap().touched = None;
        let mut call = self.call.lock().unwrap();
        if let Some(ended) = call.take() {
            self.gate.set(sound::Now::Off);
            if TESTING {
                eprintln!("call ended {}", ended.now.id);
            }
            drop(call);
            self.panel.call(false);
            let _ = self.events.send(Event::Turned);
        }
        if let Some(act) = act {
            let _ = self.acts.send(act);
        }
    }

    /// Before Cue closes, or Windows does: nothing is heard any more, and the notes of the call are saved.
    fn save(&self) {
        self.gate.set(sound::Now::Off);
        if let Some(now) = self.last.lock().unwrap().upgrade() {
            now.end();
        }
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
    // The first ones hide it last: only while it is in front may Cue pass the keyboard on to the panel. After a new size it stays open.
    if !matches!(what, "end" | "past" | "files" | "model") && !what.starts_with("size:") {
        shared.menu.close();
    }
    if matches!(what, "end" | "past" | "files" | "model" | "keys" | "screens" | "more" | "back" | "listen") && shared.panel.hidden() {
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
        "past" if shared.call.lock().unwrap().is_some() => shared.menu.close(), // it has begun meanwhile
        "end" | "past" | "files" | "model" => {
            shared.setup(match what {
                "end" => None,
                "past" => Some(Act::Past),
                "files" => Some(Act::Files),
                _ => Some(Act::ChangeKey),
            });
            if shared.may_take_keyboard(true, false) {
                shared.panel.typing(true, false);
                shared.tell_place(&app);
                shared.panel.take_keyboard();
            }
            shared.menu.close();
        }
        "keys" => drop(shared.events.send(Event::Keys)),
        // The same as the shortcuts, which another app may have.
        "more" => drop(shared.events.send(Event::More)),
        "back" => drop(shared.events.send(Event::Back)),
        "listen" => aside(app, shared.inner(), |s, app| s.open_page(app, Page::Apps)),
        "screens" => aside(app, shared.inner(), |s, app| s.open_page(app, Page::Screens)),
        "size:small" | "size:medium" | "size:large" => {
            let size = what[5..].to_string();
            aside(app, shared.inner(), move |s, app| s.resize(app, &size));
        }
        "copy" => drop(shared.soon.send(Soon::Copy(Instant::now(), to_clipboard))),
        "quit" => {
            shared.save();
            app.exit(0);
        }
        "test-open" if TESTING => shared.open_menu(&app, 1000, 1000), // as a click on the icon would
        "test-more" if TESTING => drop(shared.events.send(Event::More)),
        "test-left" | "test-right" if TESTING => shared.shift(&app, |s| s.next(what == "test-right")),
        "test-below" if TESTING => shared.shift(&app, |_| Side::Below), // for a screen that has room beside the bar
        "test-up" | "test-down" if TESTING => shared.turn(&app, what == "test-up"),
        "test-back" if TESTING => drop(shared.events.send(Event::Back)),
        "test-ending" if TESTING => window::pretend_ending(&shared.panel),
        "test-woke" if TESTING => window::pretend_woke(&shared.panel),
        "test-copied" | "test-moved" if TESTING => window::pretend(&shared.panel, what == "test-moved"),
        _ if TESTING && what.starts_with("test-screens:") => {
            if screens::pretend(&what[13..]) {
                window::pretend_change(&shared.panel);
            }
        }
        _ => {}
    }
}

#[tauri::command]
fn menu_ready(shared: tauri::State<Arc<Shared>>, w: Option<i32>, h: i32) {
    shared.menu.open(w.unwrap_or(window::MENU_WIDTH), h);
}

/// How long the reason stays when Cue can't open at all.
const SAY_WHY: Duration = Duration::from_secs(15);

/// What has to be put right before Cue can open, for example on a PC where it has just been unpacked. Looked at first, because trying again never helps there.
fn trouble() -> Option<&'static str> {
    speech::trouble(&home().join("models/speech"))
        .or_else(|| no_saving(try_to_save(&data())))
        .or_else(|| tauri::webview_version().is_err().then_some(window::NO_WEBVIEW))
}

fn try_to_save(folder: &Path) -> std::io::Result<()> {
    let file = folder.join("try");
    let done = std::fs::create_dir_all(folder).and_then(|()| std::fs::write(&file, "Cue"));
    let _ = std::fs::remove_file(&file);
    done
}

fn no_saving(tried: std::io::Result<()>) -> Option<&'static str> {
    tried.err().map(|e| if e.kind() == std::io::ErrorKind::StorageFull { window::DISK_FULL } else { window::NO_WRITING })
}

/// How long the last run may take to close before Cue gives up. It has been seen to take 50 seconds.
const START_WITHIN: Duration = Duration::from_secs(90);

/// After this long, one line says that Cue is opening. A normal start is over by then.
const SAY_AFTER: Duration = Duration::from_secs(5);

/// How long opening may take in all, if a call to Windows never returns. A start that worked took up to 32 seconds on a PC with every core busy, and 60 weren't always enough.
const HANG: Duration = Duration::from_secs(180);

/// How far opening is. It happens on the window's own thread, so only another one can notice that it hangs. Whoever changes this first decides.
#[derive(Default)]
struct Launch(AtomicU8);

impl Launch {
    const WAITING: u8 = 0;
    const READY: u8 = 1; // the page is there, but not yet on the screen
    const UP: u8 = 2;
    const FAILED: u8 = 3;

    fn step(&self, from: u8, to: u8) -> bool {
        self.0.compare_exchange(from, to, Relaxed, Relaxed).is_ok()
    }

    fn at(&self) -> u8 {
        self.0.load(Relaxed)
    }

    /// Says what is going on for as long as nothing else can, and ends Cue if it can't open.
    fn watch(&self, screen: String, begun: Instant) {
        // Once the page is ready the line doesn't begin any more, or it would flash up right before the panel.
        while self.at() == Self::READY || self.at() == Self::WAITING && begun.elapsed() < SAY_AFTER {
            std::thread::sleep(Duration::from_millis(50));
        }
        let (mut failed, patience) = (None, test_switch("CUE_LATE").map_or(HANG, Duration::from_secs_f32));
        let mut say = || {
            if begun.elapsed() > patience && self.step(Self::WAITING, Self::FAILED) {
                eprintln!("Cue can't open: Windows doesn't answer");
            }
            match self.at() {
                Self::UP => None,
                Self::FAILED => (failed.get_or_insert_with(Instant::now).elapsed() < Duration::from_secs(10)).then_some(window::NOT_OPEN),
                _ => Some(window::OPENING),
            }
        };
        window::notice(screen, &mut say);
        while say().is_some() {
            std::thread::sleep(Duration::from_millis(200)); // Windows refused the line
        }
        if self.at() == Self::FAILED {
            std::process::exit(1);
        }
    }
}

/// Stops this thread for good, because Cue is about to end.
fn stand_still() -> ! {
    loop {
        std::thread::sleep(Duration::from_secs(1));
    }
}

/// How long a second Cue waits for the first one to close before it ends.
const CLOSING: Duration = Duration::from_secs(5);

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
    if !window::can_hide() {
        eprintln!("Cue needs Windows 10 version 2004 or newer. An older one can't keep it out of a screen share, so it shows nothing");
        return Ok(());
    }
    if let Some(line) = trouble() {
        eprintln!("Cue can't open: {line}");
        window::before_tauri();
        let since = Instant::now();
        window::notice(first_screen().1, || (since.elapsed() < SAY_WHY).then_some(line));
        std::process::exit(1);
    }
    let (opening, begun) = (window::Opening::now(), Instant::now());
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
            window::hide_helpers();
            let (wish, screen) = first_screen();
            let until = Instant::now() + START_WITHIN;
            let launch = Arc::new(Launch::default());
            let (late, on) = (launch.clone(), screen.clone());
            std::thread::spawn(move || late.watch(on, begun));
            std::thread::sleep(Duration::from_secs_f32(test_switch("CUE_HANG").unwrap_or(0.0)));
            let pages = private_window(app, "menu", "menu.html", true, until)
                // Last, because its page talks to the app as soon as it loads.
                .and_then(|menu| Ok((menu, private_window(app, "panel", "panel.html", false, until)?)));
            let (menu_page, page) = match pages {
                Ok(pages) => pages,
                Err(e) => {
                    eprintln!("Cue can't open: {e}");
                    launch.step(Launch::WAITING, Launch::FAILED);
                    stand_still();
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
                planned: AtomicU32::new(0),
                last: Mutex::default(),
                menu_closed: Mutex::new(None),
                answered: AtomicBool::new(false),
                // Given for a test, or picked before.
                only: Mutex::new(only.or_else(|| App::saved(&std::fs::read_to_string(data().join("app")).ok()?).filter(|_| apps::supported()))),
                list: Mutex::default(),
                drawing: Mutex::default(),
                begun: Instant::now(),
                sides: Mutex::new(sides()),
                told: Mutex::default(),
                solid: AtomicUsize::new(std::fs::read_to_string(data().join("solid")).ok().and_then(|x| x.trim().parse().ok()).unwrap_or(2)),
                taken: Mutex::default(),
                wish: Mutex::new(wish),
                front: Mutex::default(),
                up: Mutex::default(),
                scale: AtomicUsize::new(std::fs::read_to_string(data().join("size")).ok().and_then(|x| SIZES.iter().position(|s| *s == x.trim())).unwrap_or(0)),
                samples: AtomicUsize::new(0),
            });
            app.manage(shared.clone());
            let s = shared.clone();
            window::before_windows_ends(move || s.save());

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

            for ((_, name), code) in KEYS.into_iter().zip([Code::Escape, Code::Enter, Code::Backspace, Code::KeyG, Code::ArrowDown, Code::ArrowUp, Code::ArrowLeft, Code::ArrowRight]) {
                let s = shared.clone();
                let taken = app.global_shortcut().on_shortcut(Shortcut::new(Some(Modifiers::CONTROL | Modifiers::ALT), code), move |app, _, e| {
                    if e.state() == ShortcutState::Pressed {
                        match code {
                            Code::KeyG if s.panel.hidden() => {} // nothing would say so
                            Code::KeyG => drop(s.soon.send(Soon::Copy(Instant::now(), to_clipboard))),
                            Code::ArrowDown | Code::ArrowUp => s.turn(app, code == Code::ArrowUp),
                            Code::ArrowLeft | Code::ArrowRight => s.shift(app, |s| s.next(code == Code::ArrowRight)),
                            Code::Enter => drop(s.events.send(Event::More)),
                            Code::Backspace => drop(s.events.send(Event::Back)),
                            _ => s.off_or_on(),
                        }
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
                if !launch.step(Launch::WAITING, Launch::READY) {
                    stand_still(); // too late: the line that Cue couldn't open is up
                }
                let ready = Instant::now();
                let _ = page.emit("solid", s.solid()); // before anything is shown
                let _ = page.emit("scale", s.size());
                let _ = page_up.send(());
                wake(&page);
                wake(&menu_page);
                let (mut last, mut awake) = (Instant::now(), awake::Awake::default());
                loop {
                    let gap = std::mem::replace(&mut last, Instant::now()).elapsed();
                    let woke = window::woke(&s.panel, gap > Duration::from_secs(5));
                    awake.keep(s.busy(), woke);
                    if woke {
                        eprintln!("the PC was asleep");
                        s.begin_again();
                    }
                    window::watch(&s.panel, &s.menu);
                    s.follow();
                    s.keep_list(page.app_handle());
                    s.tell_place(page.app_handle()); // the screen or its scaling can change at any time
                    // Not before the panel is really there, so the line and the panel follow without a gap. It may not be allowed to show now.
                    if launch.at() == Launch::READY && (s.panel.visible() || ready.elapsed() > SAY_AFTER) {
                        launch.step(Launch::READY, Launch::UP);
                    }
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
                let (app, s) = (app.handle().clone(), shared.clone());
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_secs_f32(seconds));
                    s.save();
                    app.exit(0);
                });
            }

            let out = app.handle().clone();
            std::thread::spawn(move || {
                let _ = page_is_up.recv(); // a view sent before that would be lost
                let start = shared.begun;
                let (s, opened) = (shared.clone(), Arc::new(AtomicBool::new(false)));
                let show = move |view: Value| {
                    let typing = s.put(&out, view);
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
                let mut ended = None;
                loop {
                    let setup = Setup { data: data(), runtime: handle.clone(), tx: acts.clone(), show: show.clone(), ended: ended.take(), copy: to_clipboard };
                    let Some((model, facts, on)) = setup.run(&acted, given_key()) else { return };
                    while rx.try_recv().is_ok() {} // left over from before
                    while asked_soon.try_recv().is_ok() {}
                    let files = facts.iter().map(|f| &f.file).collect::<std::collections::HashSet<_>>().len();
                    let names = facts.iter().map(|f| f.file.clone()).collect::<std::collections::BTreeSet<_>>().into_iter().collect();
                    let now = on.unwrap_or_else(|| Arc::new(calls::Now::begin(&data(), shared.planned.load(Relaxed), names)));
                    shared.planned.store(0, Relaxed); // the next one is asked anew
                    *shared.last.lock().unwrap() = Arc::downgrade(&now);
                    shared.panel.call(true);
                    shared.answered.store(false, Relaxed);
                    // Nothing is heard before this point. From here sound is kept even if the model is still loading, and read once it is ready.
                    let begun = {
                        let mut call = shared.call.lock().unwrap();
                        *call = Some(Call { now: now.clone(), files, paused: false });
                        shared.gate.set(sound::Now::On)
                    };
                    show(serde_json::json!({ "state": "rest" }));
                    shared.panel.give_back();
                    let connections = handle.spawn(model.clone().stay_open());
                    if !std::mem::replace(&mut recording, true) {
                        let (hear, s, gain) = (tx.clone(), shared.clone(), test_switch("CUE_GAIN").unwrap_or(1.0));
                        std::thread::spawn(move || {
                            let send = |stretch, x: Vec<f32>| hear.send(Event::Sound(stretch, x.into_iter().map(|x| x * gain).collect())).is_ok();
                            // A test never hears the whole PC, where a real call may be going on. It gets an app that is never open instead.
                            let nobody = test_switch("CUE_ASIDE").and_then(|_| App::saved(r#"{"id":"nowhere","name":"Everything"}"#));
                            sound::listen(|| s.only.lock().unwrap().clone().or_else(|| nobody.clone()), &s.gate, &s.hearing, send);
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
                            ended = Some(now);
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
                    speech = Live::new(Sheet::new(facts), model, ears, (shared.gate.clone(), begun), shared.hearing.clone(), now.clone(), handle.clone(), tx.clone(), show.clone()).run(&rx, &asked_soon);
                    ended = Some(now);
                    connections.abort();
                }
            });
            Ok(())
        })
        .run(tauri::generate_context!())?;
    drop(runtime);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_full_disk_and_a_closed_folder_are_told_apart() {
        let error = |code| Err(std::io::Error::from_raw_os_error(code)); // as Windows numbers them
        assert_eq!([112, 39, 5].map(|code| no_saving(error(code))), [Some(window::DISK_FULL), Some(window::DISK_FULL), Some(window::NO_WRITING)]);
        assert_eq!(no_saving(try_to_save(&std::env::temp_dir().join(format!("cue-save-test-{}", std::process::id())))), None);
        let _ = std::fs::remove_dir(std::env::temp_dir().join(format!("cue-save-test-{}", std::process::id())));
    }
}
