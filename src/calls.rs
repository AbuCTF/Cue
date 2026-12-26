//! One call from its beginning to its notes: what was heard and shown, kept in memory only, and the folder that the notes are saved in.
//! Without a recording the words themselves are never written anywhere.

mod notes;

pub use notes::Notes;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// A shorter call has no notes and isn't kept.
const SHORT: Duration = Duration::from_secs(120);
/// So long after its end, whatever ended it, a call can go on. Then what was heard is forgotten.
pub const OPEN: Duration = Duration::from_secs(600);
const NOTES_FILE: &str = "notes.json";
const ABOUT: &str = "call.json";
const WORDS: &str = "words.jsonl";

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Who {
    Them,
    You,
    /// What the panel showed for the line of the other side before it.
    Cue,
}

/// One line of words.jsonl. `t` is in seconds since the call began. A line of Cue without a source had nothing in the files.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Line {
    pub t: f64,
    pub who: Who,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Shown {
    pub line: String,
    pub source: Option<String>,
}

/// What somebody said up to a pause, and what Cue showed for it: nothing, one line, or two for two questions.
#[derive(Clone, Debug, PartialEq)]
pub struct Said {
    pub t: f64,
    pub who: Who,
    pub text: String,
    pub shown: Vec<Shown>,
}

/// call.json
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct About {
    /// Local time: "2026-12-26T14:02"
    pub begun: String,
    /// While it is going on, until when it was seen going on.
    pub ended: String,
    /// It is going on. Still true if Cue crashed in the middle.
    pub open: bool,
    /// In minutes. None for no end.
    pub planned: Option<u32>,
    pub files: Vec<String>,
    pub recorded: bool,
    pub keep: bool,
    /// Cue was started again during the call, and the notes begin here: "14:31"
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
}

impl About {
    fn load(folder: &Path) -> Option<Self> {
        load(&folder.join(ABOUT))
    }

    fn minute(time: &str) -> Option<u32> {
        let (h, m) = time.get(11..16)?.split_once(':')?;
        Some(h.parse::<u32>().ok()? * 60 + m.parse::<u32>().ok()?)
    }

    /// The time by the clock, so many seconds after the beginning.
    pub fn clock(&self, t: f64) -> String {
        let at = Self::minute(&self.begun).unwrap_or(0) + (t.max(0.0) / 60.0) as u32;
        format!("{:02}:{:02}", at / 60 % 24, at % 60)
    }

    /// The same with the day. A call that ends after midnight ends today.
    fn time(&self, t: f64) -> String {
        let over = Self::minute(&self.begun).unwrap_or(0) + (t / 60.0) as u32 >= 1440;
        let day = if over { local().0 } else { self.begun.clone() };
        format!("{}T{}", day.get(..10).unwrap_or_default(), self.clock(t))
    }

    /// How long it was. A call over midnight counts on.
    pub fn minutes(&self) -> u32 {
        match (Self::minute(&self.begun), Self::minute(&self.ended)) {
            (Some(a), Some(z)) => (z + 1440 - a) % 1440,
            _ => 0,
        }
    }
}

/// How much faster a call goes by in a test: with CUE_CLOCK=60 a second counts as a minute. Never in Cue.exe.
fn speed() -> f64 {
    f64::from(crate::test_switch("CUE_CLOCK").unwrap_or(1.0).max(1.0))
}

/// How long ago something was, by the clock of the call.
pub fn gone(since: Instant) -> Duration {
    since.elapsed().mul_f64(speed())
}

/// How long to wait for so much of a call.
pub fn wait(so_long: Duration) -> Duration {
    so_long.div_f64(speed())
}

/// For the checks in the real app. Never a word of what was said.
fn note(what: &str) {
    if crate::TESTING {
        eprintln!("call {what}");
    }
}

/// Local time as call.json has it, and the name of a folder: "2026-12-26T14:02" and "2026-12-26 14-02-31".
fn local() -> (String, String) {
    // SAFETY: a plain call without arguments.
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    let day = format!("{:04}-{:02}-{:02}", t.wYear, t.wMonth, t.wDay);
    (format!("{day}T{:02}:{:02}", t.wHour, t.wMinute), format!("{day} {:02}-{:02}-{:02}", t.wHour, t.wMinute, t.wSecond))
}

/// The call that is going on, or that has just ended. What was heard is only here.
pub struct Now {
    pub id: String,
    pub begun: Instant,
    /// In minutes, 0 for no end. Can change during the call.
    pub planned: AtomicU32,
    /// It counts as over: its app has been closed for a while, or nobody has spoken for long. Cue still listens, and it goes on when somebody speaks.
    pub over: AtomicBool,
    folder: PathBuf,
    about: Mutex<About>,
    said: Mutex<Vec<(u32, Said)>>, // with the number that live.rs gives to each turn
    last: Mutex<f64>, // when somebody spoke last, in seconds since the call began
    earlier: Notes, // what is there from before Cue was closed in the middle of the call
    notes: Mutex<Notes>,
    heard: AtomicU32, // goes up with everything that is heard or shown
    saved: Mutex<u32>, // the notes are made of so much. Held while they are being saved.
}

impl Default for Now {
    /// Never saved. For recordings that are played through, and for tests.
    fn default() -> Self {
        Self::with(String::new(), PathBuf::new(), Instant::now(), About::default())
    }
}

impl Now {
    fn with(id: String, folder: PathBuf, begun: Instant, about: About) -> Self {
        let planned = about.planned.unwrap_or(0).into();
        let earlier: Notes = load(&folder.join(NOTES_FILE)).filter(|_| !id.is_empty()).unwrap_or_default();
        Self { id, begun, planned, over: false.into(), folder, last: Mutex::new(0.0), about: about.into(), said: Mutex::default(), notes: earlier.clone().into(), earlier, heard: 1.into(), saved: 0.into() }
    }

    /// A new call. call.json is there from the beginning, so that the call can go on after a crash.
    pub fn begin(data: &Path, planned: u32, files: Vec<String>) -> Self {
        let (begun, id) = local();
        let folder = data.join("calls").join(&id);
        let now = Self::with(id, folder, Instant::now(), About { begun, open: true, planned: Some(planned).filter(|m| *m > 0), files, ..About::default() });
        now.alive();
        note(&format!("begun {}", now.id));
        now
    }

    #[cfg(test)]
    pub fn for_test(data: &Path, minutes: u64) -> Self {
        Self { begun: Instant::now().checked_sub(Duration::from_secs(minutes * 60)).unwrap(), ..Self::begin(data, 0, vec![]) }
    }

    /// A call from before Cue was closed. After a crash there are no notes of what was heard before it, and they say so.
    pub fn after_crash(data: &Path, id: &str) -> Option<Self> {
        let folder = folder(data, id)?;
        let mut about = About::load(&folder)?;
        // The name of the folder has the seconds too.
        let second = |id: &str| Some(id.get(11..13)?.parse::<u32>().ok()? * 3600 + id.get(14..16)?.parse::<u32>().ok()? * 60 + id.get(17..19)?.parse::<u32>().ok()?);
        let gone = f64::from((second(&local().1)? + 86_400 - second(id)?) % 86_400);
        if about.open {
            about.from = Some(about.clock(gone * speed()));
        }
        about.open = true;
        let begun = Instant::now().checked_sub(Duration::from_secs_f64(gone)).unwrap_or_else(Instant::now);
        note(&format!("goes on {id}"));
        Some(Self::with(id.into(), folder, begun, about))
    }

    /// Says that the call is still going on. Now and then during a call, so that the time of a crash is known.
    pub fn alive(&self) {
        let mut about = self.about.lock().unwrap(); // held while writing, so that the end can't be overtaken
        about.planned = Some(self.planned.load(Relaxed)).filter(|m| *m > 0);
        if about.open && !self.over.load(Relaxed) {
            about.ended = about.time(gone(self.begun).as_secs_f64());
            self.save(ABOUT, &*about);
        }
    }

    /// The person goes on with a call that they had ended.
    pub fn go_on(&self) {
        self.over.store(false, Relaxed);
        *self.saved.lock().unwrap() = 0;
        self.about.lock().unwrap().open = true;
        self.alive();
        note(&format!("goes on {}", self.id));
    }

    fn save(&self, name: &str, what: &impl Serialize) {
        if self.id.is_empty() {
            return;
        }
        if let Err(e) = std::fs::create_dir_all(&self.folder).and_then(|()| write(&self.folder.join(name), what)) {
            eprintln!("{name} couldn't be saved: {e}"); // the notes can still be read until Cue is closed
        }
    }

    /// The number for the first thing that is said from here on.
    pub fn next_turn(&self) -> u32 {
        self.said.lock().unwrap().iter().map(|s| s.0 + 1).max().unwrap_or(0)
    }

    /// All that was heard of this turn so far, so that nothing is missing when the call ends in the middle of a word.
    pub fn heard(&self, turn: u32, text: &str) {
        let mut said = self.said.lock().unwrap();
        match said.iter_mut().rev().find(|s| s.0 == turn) {
            Some(s) => text.clone_into(&mut s.1.text),
            None => said.push((turn, Said { t: gone(self.begun).as_secs_f64(), who: Who::Them, text: text.into(), shown: vec![] })),
        }
        self.heard.fetch_add(1, Relaxed);
        *self.last.lock().unwrap() = gone(self.begun).as_secs_f64();
        drop(said);
        if self.over.swap(false, Relaxed) {
            self.about.lock().unwrap().open = true;
            note(&format!("goes on {}", self.id));
        }
    }

    /// It counts as over from now on. True the first time.
    pub fn is_over(&self, why: &str) -> bool {
        let first = !self.over.swap(true, Relaxed);
        if first {
            note(&format!("over {}: {why}", self.id));
        }
        first
    }

    /// The line that a reply is for. If the person asked for an answer after the other side had finished, it is the one before.
    fn answer(&self, turn: u32, asked: &str, change: impl FnOnce(&mut Vec<Shown>)) {
        let mut said = self.said.lock().unwrap();
        let at = said.iter().rposition(|s| s.0 == turn).or_else(|| said.iter().rposition(|s| s.1.text.contains(asked)));
        if let Some(at) = at {
            change(&mut said[at].1.shown);
            self.heard.fetch_add(1, Relaxed);
        }
    }

    /// What the panel showed for this turn. It takes the place of what was shown for the first half of the question.
    pub fn shown(&self, turn: u32, asked: &str, shown: Vec<Shown>) {
        self.answer(turn, asked, |s| *s = shown);
    }

    /// A question without an answer, because there was no connection or the call was over first. It is something to check.
    pub fn unanswered(&self, turn: u32, asked: &str) {
        self.answer(turn, asked, |s| {
            if s.is_empty() {
                s.push(Shown { line: String::new(), source: None });
            }
        });
    }

    /// It was no question after all.
    pub fn nothing(&self, turn: u32, asked: &str) {
        self.answer(turn, asked, |s| s.retain(|x| !x.line.is_empty()));
    }

    pub fn said(&self) -> Vec<Said> {
        self.said.lock().unwrap().iter().map(|s| s.1.clone()).collect()
    }

    /// Too short to be kept.
    pub fn short(&self) -> bool {
        gone(self.begun) < SHORT
    }

    /// The end of the call: writes down when it was, and the notes. Without a connection, on this thread, and only once for the same words.
    /// Nothing is kept of a call that was too short or silent. Also when it only counts as over, and again if it goes on after that.
    pub fn end(&self) {
        let mut saved = self.saved.lock().unwrap(); // a second one waits until everything is written
        let heard = self.heard.load(Relaxed);
        if *saved == heard {
            return;
        }
        *saved = heard;
        let said = self.said();
        let about = {
            let mut about = self.about.lock().unwrap();
            about.ended = about.time(if self.over.load(Relaxed) { *self.last.lock().unwrap() } else { gone(self.begun).as_secs_f64() });
            about.open = false;
            about.clone()
        };
        let nothing = self.short() || said.is_empty() && self.earlier == Notes::default();
        if nothing && !about.recorded {
            if !self.id.is_empty() {
                let _ = std::fs::remove_dir_all(&self.folder);
            }
            return;
        }
        if !nothing {
            let notes = notes::make(&self.earlier, &said, |t| about.clock(t));
            self.save(NOTES_FILE, &notes);
            *self.notes.lock().unwrap() = notes;
        }
        self.save(ABOUT, &about);
    }

    /// For the page of the call that has just ended.
    pub fn view(&self) -> Value {
        let mut view = view(&self.id, &self.about.lock().unwrap(), &self.notes.lock().unwrap());
        let silent = !self.said.lock().unwrap().iter().any(|s| s.1.text.contains(char::is_alphanumeric)) && self.earlier == Notes::default();
        view["silent"] = silent.into();
        view
    }

    /// For the files screen: this call can go on.
    pub fn open(&self) -> Value {
        note(&format!("offered {}", self.id));
        json!({ "id": self.id, "begun": self.about.lock().unwrap().begun })
    }
}

/// Never half a file: a crash while writing leaves the old one.
fn write(path: &Path, what: &impl Serialize) -> std::io::Result<()> {
    let new = path.with_extension("new");
    std::fs::write(&new, serde_json::to_string_pretty(what)?)?;
    std::fs::rename(new, path)
}

fn load<T: for<'a> Deserialize<'a>>(path: &Path) -> Option<T> {
    serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()
}

fn view(id: &str, about: &About, notes: &Notes) -> Value {
    let mut view = json!(notes);
    let more = json!({ "state": "notes", "id": id, "begun": about.begun, "minutes": about.minutes(), "from": about.from, "keep": about.keep });
    if let (Some(v), Value::Object(more)) = (view.as_object_mut(), more) {
        v.extend(more);
    }
    view
}

/// The page of a call from before.
pub fn past_view(data: &Path, id: &str) -> Option<Value> {
    let folder = folder(data, id)?;
    let mut view = view(id, &About::load(&folder)?, &load(&folder.join(NOTES_FILE)).unwrap_or_default());
    view["past"] = true.into();
    Some(view)
}

/// The names of all calls, the newest first.
fn names(data: &Path) -> Vec<String> {
    let all = std::fs::read_dir(data.join("calls")).into_iter().flatten().flatten();
    let mut names: Vec<String> = all.filter_map(|e| e.file_name().into_string().ok()).filter(|n| folder(data, n).is_some_and(|f| f.is_dir())).collect();
    names.sort_by(|a, b| b.cmp(a));
    names
}

/// The list of past calls, for the page. `size` is the sound, which is nearly all of it.
pub fn past(data: &Path) -> Value {
    let one = |id: &String| {
        let folder = folder(data, id)?;
        let about = About::load(&folder).filter(|a| !a.open)?;
        let written = |name: &std::ffi::OsStr| Path::new(name).extension().is_some_and(|e| e == "json" || e == "jsonl" || e == "new");
        let size: u64 = std::fs::read_dir(&folder).ok()?.flatten().filter(|f| !written(&f.file_name())).filter_map(|f| Some(f.metadata().ok()?.len())).sum();
        Some(json!({ "id": id, "begun": about.begun, "minutes": about.minutes(), "size": size, "recorded": about.recorded, "keep": about.keep, "notes": folder.join(NOTES_FILE).exists() }))
    };
    json!({ "state": "past", "calls": names(data).iter().filter_map(one).collect::<Vec<_>>() })
}

/// The whole folder of one call.
pub fn delete(data: &Path, id: &str) {
    if let Some(Err(e)) = folder(data, id).map(std::fs::remove_dir_all) {
        eprintln!("the call couldn't be deleted: {e}");
    }
}

/// Its sound stays longer than 30 days, or not any more.
pub fn keep(data: &Path, id: &str) {
    let Some(folder) = folder(data, id) else { return };
    if let Some(mut about) = About::load(&folder) {
        about.keep = !about.keep;
        let _ = write(&folder.join(ABOUT), &about);
    }
}

/// When Cue starts: the call that was going on a few minutes ago, whatever ended it. It is only offered, so one too many does no harm.
/// A call that broke off longer ago gets its end, or goes if there is nothing in it.
pub fn last(data: &Path) -> Option<Value> {
    let mut open = None;
    for (i, id) in names(data).iter().enumerate() {
        let Some(folder) = folder(data, id) else { continue };
        let Some(mut about) = About::load(&folder) else { continue };
        // call.json is written now and then during the call, and again when its sound is to be kept. The notes only at the end.
        let written = folder.join(if about.open { ABOUT } else { NOTES_FILE });
        let ago = std::fs::metadata(written).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok());
        if i == 0 && ago.is_some_and(|t| t.mul_f64(speed()) < OPEN) {
            note(&format!("offered {id}"));
            open = Some(json!({ "id": id, "begun": about.begun }));
        } else if about.open && (about.recorded || folder.join(NOTES_FILE).exists()) {
            about.open = false;
            let _ = write(&folder.join(ABOUT), &about);
        } else if about.open {
            let _ = std::fs::remove_dir_all(&folder);
        }
    }
    open
}

/// The notes as text, to be pasted anywhere. From the same view that the page shows.
pub fn plain(view: &Value) -> String {
    let say = |v: &Value| v.as_str().unwrap_or_default().to_string();
    let mut out = format!("Call on {}, {} minutes\n", say(&view["begun"]).replace('T', ", "), view["minutes"]);
    if view["only"] == true {
        out += "Only the other side was heard.\n";
    }
    for (list, name) in [("check", "To check"), ("asked", "They asked")] {
        let items = view[list].as_array().filter(|l| !l.is_empty());
        if items.is_some() {
            out += &format!("\n{name}\n");
        }
        for i in items.into_iter().flatten() {
            let big = |t: &str| t.chars().take(1).flat_map(char::to_uppercase).chain(t.chars().skip(1)).collect::<String>(); // speech without full stops starts small
            let shown = i["shown"].as_str().filter(|_| list == "asked").map(|s| format!(" {s}")).unwrap_or_default();
            out += &format!("- “{}”{shown}\n", big(&say(&i["quote"]))); // the page cuts a long one, here all of it is wanted
        }
    }
    out
}

/// words.jsonl, with what Cue showed put to the line that it was for.
pub fn read_words(text: &str) -> Result<Vec<Said>, String> {
    let mut out: Vec<Said> = vec![];
    for (i, line) in text.lines().enumerate().filter(|l| !l.1.trim().is_empty()) {
        let l: Line = serde_json::from_str(line).map_err(|e| format!("line {}: {e}", i + 1))?;
        match l.who {
            Who::Cue => {
                if let Some(s) = out.iter_mut().rfind(|s| s.who == Who::Them) {
                    s.shown.push(Shown { line: l.text, source: l.source });
                }
            }
            who => out.push(Said { t: l.t, who, text: l.text, shown: vec![] }),
        }
    }
    Ok(out)
}

/// The notes of a written call, for `cue notes <folder>`. Saves nothing.
pub fn of_folder(folder: &Path) -> Result<Notes, String> {
    let read = |name: &str| std::fs::read_to_string(folder.join(name)).map_err(|e| format!("{name}: {e}"));
    let about: About = serde_json::from_str(&read(ABOUT)?).map_err(|e| format!("call.json: {e}"))?;
    Ok(notes::make(&Notes::default(), &read_words(&read(WORDS)?)?, |t| about.clock(t)))
}

/// The folder of one call. None for anything that isn't the name of one, so that no button can reach another folder.
pub fn folder(data: &Path, id: &str) -> Option<PathBuf> {
    let fits = id.len() == 19 && id.chars().zip("0000-00-00 00-00-00".chars()).all(|(c, p)| if p == '0' { c.is_ascii_digit() } else { c == p });
    fits.then(|| data.join("calls").join(id))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_cue_showed_goes_to_the_line_it_was_for() {
        let text = r#"{"t": 1, "who": "them", "text": "What does it cost?"}
{"t": 2, "who": "you", "text": "One moment."}
{"t": 3, "who": "cue", "text": "$1,900 a month.", "source": "deck"}

{"t": 4, "who": "cue", "text": "I'll check the date."}
{"t": 9, "who": "them", "text": "Good."}"#;
        let said = read_words(text).unwrap();
        assert_eq!(said.iter().map(|s| s.shown.len()).collect::<Vec<_>>(), [2, 0, 0]);
        assert!(said[0].shown[0].source.is_some() && said[0].shown[1].source.is_none());
        assert!(read_words("hello").is_err());
    }

    #[test]
    fn a_call_can_go_over_midnight() {
        let about = About { begun: "2026-12-26T23:50".into(), ended: "2026-12-27T00:35".into(), ..About::default() };
        assert_eq!((about.minutes(), about.clock(0.0), about.clock(1260.0)), (45, "23:50".into(), "00:11".into()));
        assert_eq!(About { begun: "2026-12-26T14:02".into(), ..About::default() }.time(1800.0), "2026-12-26T14:32");
        assert_eq!(About { begun: "2026-12-26 14:02".into(), ..About::default() }.clock(59.0), "14:02");
    }

    #[test]
    fn a_turn_keeps_its_last_words_and_its_last_answer() {
        let now = Now::default();
        let line = |l: &str| vec![Shown { line: l.into(), source: None }];
        now.heard(0, "How long");
        now.shown(0, "How long", line("a"));
        now.heard(0, "How long is it?");
        now.heard(1, "Good.");
        now.shown(0, "How long is it?", line("b")); // late
        now.shown(2, "Good.", line("c")); // asked for by the person afterwards
        now.unanswered(1, "Good."); // there is an answer already
        let said = now.said();
        assert_eq!(said.iter().map(|s| s.text.as_str()).collect::<Vec<_>>(), ["How long is it?", "Good."]);
        assert_eq!([&said[0].shown, &said[1].shown], [&line("b"), &line("c")]);
        assert_eq!(now.next_turn(), 2);
        now.heard(2, "And who?");
        now.unanswered(2, "And who?");
        assert_eq!(now.said()[2].shown, line(""));
        now.nothing(2, "And who?");
        assert!(now.said()[2].shown.is_empty());
    }

    fn ask(now: &Now, turn: u32, text: &str) {
        now.heard(turn, text);
        now.unanswered(turn, text);
    }

    #[test]
    fn a_call_is_saved_listed_and_deleted() {
        let data = std::env::temp_dir().join(format!("cue-calls-test-{}", std::process::id()));
        let now = Now::for_test(&data, 5);
        now.heard(0, "How many customers do you have?");
        now.shown(0, "How many customers do you have?", vec![Shown { line: "We have 138.".into(), source: Some("deck".into()) }]);
        ask(&now, 1, "and the ISO?");
        assert_eq!(past(&data)["calls"], json!([])); // it is still going on
        now.end();
        let list = past(&data);
        assert_eq!((&list["calls"][0]["id"], &list["calls"][0]["notes"]), (&json!(now.id), &json!(true)));
        // The words themselves are nowhere.
        let page = past_view(&data, &now.id).unwrap();
        assert_eq!((page["asked"][0]["shown"].as_str(), page["check"][0]["text"].as_str(), now.view()["silent"].as_bool()), (Some("We have 138."), Some("And the ISO?"), Some(false)));
        assert!(!now.folder.join(WORDS).exists());
        assert!(plain(&page).ends_with("\nTo check\n- “And the ISO?”\n\nThey asked\n- “How many customers do you have?” We have 138.\n"));
        // A second end writes nothing, unless there is more.
        std::fs::remove_file(now.folder.join(NOTES_FILE)).unwrap();
        now.end();
        assert!(!now.folder.join(NOTES_FILE).exists());
        ask(&now, 2, "And who?");
        now.end();
        assert_eq!(past_view(&data, &now.id).unwrap()["check"].as_array().unwrap().len(), 2);
        delete(&data, &now.id);
        assert_eq!(past(&data)["calls"], json!([]));
        let _ = std::fs::remove_dir_all(data);
    }

    #[test]
    fn whatever_ended_a_call_it_can_go_on_and_keeps_its_notes() {
        let data = std::env::temp_dir().join(format!("cue-go-on-test-{}", std::process::id()));
        let offered = || last(&data).map(|c| c["id"].as_str().unwrap().to_string());
        let checks = |id: &str| past_view(&data, id).unwrap()["check"].as_array().unwrap().iter().map(|i| i["text"].as_str().unwrap().to_string()).collect::<Vec<_>>();
        let first = Now::for_test(&data, 5);
        ask(&first, 0, "And the ISO?");
        first.end();
        assert_eq!(offered().as_ref(), Some(&first.id)); // after quitting too
        // Cue is started again. Nothing of the first part is missing, so the notes don't say so.
        let second = Now::after_crash(&data, &first.id).unwrap();
        second.alive();
        assert_eq!((past(&data)["calls"].as_array().unwrap().len(), second.about.lock().unwrap().from.is_none()), (0, true));
        let mut second = second;
        second.begun = first.begun; // the folder is only a moment old
        ask(&second, 0, "And who trains us?");
        second.end();
        assert_eq!(checks(&first.id), ["And the ISO?", "And who trains us?"]);
        // Now it crashes in the middle: what was heard since then is missing.
        second.go_on();
        let third = Now::after_crash(&data, &first.id).unwrap();
        assert!(third.about.lock().unwrap().from.is_some());
        // Nobody goes on with it. Its notes stay, and it gets an end.
        let old = std::time::SystemTime::now() - Duration::from_secs(700);
        let touch = |name: &str| std::fs::File::options().write(true).open(first.folder.join(name)).unwrap().set_modified(old).unwrap();
        touch(ABOUT);
        touch(NOTES_FILE);
        assert_eq!((offered(), past(&data)["calls"].as_array().unwrap().len()), (None, 1));
        // To keep its sound is no reason to offer it again.
        keep(&data, &first.id);
        assert_eq!(offered(), None);
        delete(&data, &first.id);
        // A crash, and nobody goes on: there was nothing in it.
        let crash = Now::for_test(&data, 5);
        ask(&crash, 0, "And the ISO?");
        assert_eq!(offered().as_ref(), Some(&crash.id));
        std::fs::File::options().write(true).open(crash.folder.join(ABOUT)).unwrap().set_modified(old).unwrap();
        assert_eq!((offered(), crash.folder.exists()), (None, false));
        let _ = std::fs::remove_dir_all(data);
    }

    #[test]
    fn a_call_that_counted_as_over_goes_on_when_somebody_speaks() {
        let data = std::env::temp_dir().join(format!("cue-over-test-{}", std::process::id()));
        let now = Now::for_test(&data, 5);
        ask(&now, 0, "And the ISO?");
        assert!(now.is_over("silent") && !now.is_over("silent"));
        now.end();
        now.alive();
        assert!(!About::load(&now.folder).unwrap().open);
        ask(&now, 1, "Are you there?");
        now.alive();
        assert!(About::load(&now.folder).unwrap().open);
        now.end();
        assert_eq!(past_view(&data, &now.id).unwrap()["check"].as_array().unwrap().len(), 2);
        let _ = std::fs::remove_dir_all(data);
    }

    #[test]
    fn a_short_or_silent_call_leaves_nothing() {
        let data = std::env::temp_dir().join(format!("cue-short-test-{}", std::process::id()));
        let now = Now::begin(&data, 0, vec![]);
        now.heard(0, "Hello?");
        now.end();
        assert!(past(&data)["calls"] == json!([]) && !now.folder.exists());
        let now = Now::for_test(&data, 50);
        now.end();
        assert!(now.view()["silent"] == true && !now.folder.exists());
        let _ = std::fs::remove_dir_all(data);
    }

    #[test]
    fn only_the_name_of_a_call_is_a_folder() {
        let data = Path::new("data");
        assert!(folder(data, "2026-12-26 14-02-31").is_some());
        for id in ["", "..", "2026-12-26 14-02-3x", "../../../notes.txt..", "2026-12-26 14-02-31/.."] {
            assert_eq!(folder(data, id), None, "{id}");
        }
    }
}
