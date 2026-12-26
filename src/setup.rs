//! Before the call: the key, the files, and any facts that disagree. Ends when the person presses Start listening.

use crate::calls::{self, Now, OPEN};
use crate::likely::{self, Likely, OWN};
use crate::facts::{Fact, can_differ, numbers, read_facts, unique, written};
use crate::key;
use crate::model::{Model, lasts};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

/// An empty file next to the facts while they are not compared yet, or a conflict is open. It goes only after a round without one. So closing Cue doesn't skip the comparison.
const UNCOMPARED: &str = "uncompared";

/// Pairs of facts that looked like a conflict, but the person said that both are right. They aren't asked about again.
/// The file is there, even if it is empty, once a round has ended without a question. Before 0.1.15 a comparison could fail unnoticed,
/// so saved facts without it are compared once more.
const BOTH: &str = "both.json";
/// What is missing from the facts of a file, for the files where something is.
const MISSING: &str = "missing.json";

/// From so many questions on, each one gets a second look first. With fewer, only those without any number do: there the search takes
/// "nothing for Infor yet" and "a ready-made SAP connector" for a contradiction, and the second look lost no real one.
const MANY: usize = 4;

/// The row that says why the file picker was closed. It is never a file.
const PICKING: &str = "Choosing files";

pub enum Act {
    Key(String),
    KeyChecked { model: Arc<Model>, key: String, problem: Option<String> },
    Add(Vec<PathBuf>),
    /// The file picker was closed, because Windows didn't confirm that it is hidden from screen sharing.
    NotPicked(String),
    Remove(String),
    /// Show what Cue knows from this file, until `Back`.
    Facts(String),
    Back,
    /// With the number that `Add` gave this file, because the same name can be added again while the old one is still being read.
    Read { name: String, number: u32, facts: Result<Reading, String> },
    Compared { round: u32, conflicts: Result<Vec<Conflict>, String> },
    /// Compare the same files again, after it failed.
    Compare,
    /// The fact that is right. Empty: all of them are, so nothing is taken away.
    Pick(String),
    Start,
    /// The list of past calls.
    Past,
    /// The notes of one of them. This and the next ones come with the id of the call.
    Notes(String),
    Copy(String),
    Keep(String),
    Delete(String),
    GoOn(String),
    /// From the notes of the call that has just ended to the files.
    Done,
    /// The page with the likely questions.
    Likely,
    /// Ask for them. With who the call is with, or empty.
    Guess(String),
    Guessed(u32, Result<Vec<Likely>, String>),
    /// A sentence of the person's own for a question that got no answer: the question, a line break, the sentence.
    Fill(String),
    /// Take one of these sentences away again, by its id.
    Drop(String),
    /// Ten minutes are over since a call ended, or since Cue was started again after a crash.
    Forget,
    /// From the menu.
    Files,
    ChangeKey,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Conflict {
    pub ids: Vec<String>,
    pub about: String,
}

/// Whether the files were compared with each other. A call can start only when this is Done and no conflict is left.
#[derive(PartialEq)]
enum Check {
    Done,
    Running,
    /// What the page gets: true, or the reason if trying again can't help.
    Failed(Value),
}

/// What came out of a file.
#[derive(Default)]
pub struct Reading {
    facts: Vec<Fact>,
    /// How many facts were left out because Cue didn't find them in the file again. 0 if it is no more than usual.
    dropped: usize,
    /// The file was too long to be read to the end.
    cut: bool,
    /// How many charts weren't read, or not all of their values.
    charts: usize,
}

struct File {
    name: String,
    number: u32,
    facts: Option<Vec<Fact>>,
    dropped: usize,
    cut: bool,
    charts: usize,
    problem: Option<String>,
}

pub struct Setup<F: FnMut(Value)> {
    pub data: PathBuf,
    pub runtime: tokio::runtime::Handle,
    pub tx: mpsc::Sender<Act>,
    pub show: F,
    /// The call that has just ended.
    pub ended: Option<Arc<Now>>,
    pub copy: fn(&str) -> bool,
}

/// What a call begins with, and the call that goes on, if it isn't a new one.
pub type Begin = (Arc<Model>, Vec<Fact>, Option<Arc<Now>>);

/// What is on the panel in place of the files. What happens to the files meanwhile shows once the person goes back.
#[derive(Clone, PartialEq)]
enum Page {
    Files,
    Facts,
    Likely,
    Past,
    /// The notes of a call, and whether they were opened from the list.
    Notes(String, bool),
}

/// A call that can go on.
enum Open {
    Ended(Arc<Now>),
    /// Cue has been closed since, or crashed. With its id and what the files screen shows.
    Before(String, Value),
}

/// The likely questions, for as long as Cue is open or until the files change.
#[derive(Default)]
struct Guesses {
    who: String,
    round: u32,
    busy: bool,
    list: Option<Vec<Likely>>,
    problem: Option<String>,
    filled: Vec<String>,
}

impl Guesses {
    /// Other files give other answers. Only the line about the other side stays.
    fn clear(&mut self) {
        *self = Self { who: std::mem::take(&mut self.who), round: self.round + 1, ..Self::default() };
    }

    fn view(&self, unfit: Option<(&str, String)>) -> Value {
        let mut view = json!({ "state": "likely", "who": self.who, "busy": self.busy, "problem": self.problem, "filled": self.filled });
        if let Some(list) = &self.list {
            let (gaps, shown): (Vec<_>, Vec<_>) = list.iter().partition(|l| l.line.is_none());
            (view["gaps"], view["shown"]) = (json!(gaps), json!(shown));
        }
        if let Some((question, text)) = unfit {
            view["unfit"] = json!({ "question": question, "text": text });
        }
        view
    }
}

/// What the files screen shows besides the files.
struct Around {
    page: Page,
    open: Option<Open>,
    since: Instant,
    guesses: Guesses,
}

impl<F: FnMut(Value)> Setup<F> {
    /// None if the app is closing.
    pub fn run(mut self, rx: &mpsc::Receiver<Act>, given: Option<String>) -> Option<Begin> {
        let saved = given.or_else(|| key::load(&self.data.join("key")));
        let mut model = saved.and_then(|k| Model::new(k).ok());
        let mut files = open_saved(&self.data.join("facts.json"));
        let (mut conflicts, mut round, mut check) = (Vec::<Conflict>::new(), 0, Check::Done);
        let mut answered = 0; // questions about these files that are settled, also in an earlier round
        if self.data.join(UNCOMPARED).exists() || !files.is_empty() && !self.data.join(BOTH).exists() {
            check = self.compare(model.as_ref(), &files, &mut round); // without a key it starts once there is one
        }
        let mut around = Around { page: Page::Files, open: None, since: Instant::now(), guesses: Guesses::default() };
        match self.ended.take() {
            Some(now) => {
                now.end();
                if !now.short() {
                    around.page = Page::Notes(now.id.clone(), false);
                    around.open = Some(Open::Ended(now));
                }
            }
            None => around.open = calls::last(&self.data).map(|c| Open::Before(c["id"].as_str().unwrap_or_default().into(), c)),
        }
        if around.open.is_some() {
            let tx = self.tx.clone();
            self.runtime.spawn(async move {
                tokio::time::sleep(calls::wait(OPEN)).await;
                let _ = tx.send(Act::Forget);
            });
        }
        match &model {
            Some(_) if around.page != Page::Files => self.page(&around),
            Some(_) => self.files(&files, &conflicts, answered, &check, &around),
            None => (self.show)(json!({ "state": "key" })),
        }
        for act in rx {
            let page = around.page.clone();
            // Anything else that the person does leads away from these pages.
            if !matches!(act, Act::Facts(_) | Act::Read { .. } | Act::Compared { .. } | Act::NotPicked(_) | Act::Copy(_) | Act::Keep(_) | Act::Delete(_) | Act::GoOn(_) | Act::Forget | Act::Start | Act::Guess(_) | Act::Guessed(..) | Act::Fill(_) | Act::Drop(_)) {
                around.page = Page::Files;
            }
            match act {
                Act::Past => {
                    around.page = Page::Past;
                    self.page(&around);
                }
                Act::Notes(id) => {
                    around.page = Page::Notes(id, true);
                    self.page(&around);
                }
                Act::Copy(id) => {
                    if let Some(view) = self.notes(&around, &id) {
                        (self.copy)(&calls::plain(&view));
                    }
                }
                Act::Keep(id) => {
                    calls::keep(&self.data, &id);
                    self.page(&around);
                }
                Act::Delete(id) => {
                    if around.open.as_ref().is_some_and(|o| *o.id() == id) {
                        around.open = None; // also one from before Cue was closed
                    }
                    calls::delete(&self.data, &id);
                    if page == Page::Notes(id, false) {
                        around.page = Page::Files;
                        self.files(&files, &conflicts, answered, &check, &around);
                    } else {
                        around.page = Page::Past;
                        self.page(&around);
                    }
                }
                Act::Likely if everything(&files).is_empty() || files.iter().any(|f| f.facts.is_none()) => self.files(&files, &conflicts, answered, &check, &around),
                Act::Likely => {
                    around.page = Page::Likely;
                    (self.show)(around.guesses.view(None));
                }
                Act::Guess(who) => {
                    let Some(m) = model.clone().filter(|_| !around.guesses.busy && page == Page::Likely) else { continue };
                    around.guesses.who = who.trim().into();
                    around.guesses.clear();
                    around.guesses.busy = true;
                    let (tx, round, who, facts) = (self.tx.clone(), around.guesses.round, around.guesses.who.clone(), everything(&files));
                    self.runtime.spawn(async move {
                        let _ = tx.send(Act::Guessed(round, likely::likely(&m, &facts, &who).await));
                    });
                    (self.show)(around.guesses.view(None));
                }
                Act::Guessed(round, _) if round != around.guesses.round => {} // the files are others now
                Act::Guessed(_, result) => {
                    around.guesses.busy = false;
                    match result {
                        Ok(list) => around.guesses.list = Some(list),
                        Err(e) => around.guesses.problem = Some(e),
                    }
                    if around.page == Page::Likely {
                        (self.show)(around.guesses.view(None));
                    }
                }
                Act::Fill(value) => {
                    let Some((question, text)) = value.split_once('\n').filter(|_| page == Page::Likely && !around.guesses.busy) else { continue };
                    let unfit = match likely::own(text, &everything(&files)) {
                        Err(why) => Some((question, why)),
                        Ok(fact) => {
                            match files.iter_mut().find(|f| f.name == OWN) {
                                Some(f) => f.facts.get_or_insert_default().push(fact),
                                None => files.push(File { name: OWN.into(), number: 0, facts: Some(vec![fact]), dropped: 0, cut: false, charts: 0, problem: None }),
                            }
                            // It is compared with the files like any other fact.
                            (check, conflicts, answered) = (self.changed(&files, model.as_ref(), &mut round), vec![], 0);
                            around.guesses.filled.push(question.into());
                            None
                        }
                    };
                    (self.show)(around.guesses.view(unfit));
                }
                Act::Drop(id) => {
                    let Some(at) = files.iter().position(|f| f.name == OWN) else { continue };
                    let own = files[at].facts.get_or_insert_default();
                    own.retain(|f| f.id != id);
                    if own.is_empty() {
                        files.remove(at);
                        around.page = Page::Files;
                    } else if page == Page::Facts {
                        (self.show)(facts_view(&files[at]));
                    }
                    (check, conflicts, answered) = (self.changed(&files, model.as_ref(), &mut round), vec![], 0);
                    around.guesses.clear();
                    self.files(&files, &conflicts, answered, &check, &around);
                }
                Act::Forget => {
                    if calls::gone(around.since) + Duration::from_secs(1) >= OPEN {
                        around.open = None; // what was heard goes with it
                        if around.page == Page::Files {
                            self.files(&files, &conflicts, answered, &check, &around);
                        } else {
                            self.page(&around);
                        }
                    }
                }
                Act::Key(key) if key.trim().is_empty() => {}
                Act::Key(key) => {
                    let key = key.trim().to_string();
                    let Ok(m) = Model::new(key.clone()) else { continue };
                    let tx = self.tx.clone();
                    (self.show)(json!({ "state": "key", "problem": "Checking the key" , "busy": true }));
                    self.runtime.spawn(async move {
                        let problem = m.ask("Reply with OK.", "OK", 2).await.err();
                        let _ = tx.send(Act::KeyChecked { model: m, key, problem });
                    });
                }
                Act::KeyChecked { problem: Some(p), .. } => (self.show)(json!({ "state": "key", "problem": p })),
                Act::KeyChecked { model: m, key, .. } => {
                    if let Err(e) = key::save(&self.data.join("key"), &key) {
                        eprintln!("the key couldn't be saved: {e}"); // it still works until the app closes
                    }
                    model = Some(m);
                    if matches!(check, Check::Failed(_)) {
                        check = self.compare(model.as_ref(), &files, &mut round); // perhaps only the key was the problem
                    }
                    self.files(&files, &conflicts, answered, &check, &around);
                }
                Act::Add(paths) => {
                    let Some(m) = &model else { continue };
                    files.retain(|f| f.problem.is_none()); // a failed file makes room for the next try
                    for path in paths {
                        // A comparison that is still running, or an open question, was about the old files. All of them are compared once these are read.
                        round += 1;
                        (check, conflicts) = (Check::Done, vec![]);
                        let number = round;
                        let name = path.file_name().unwrap_or_default().to_string_lossy().to_string();
                        files.retain(|f| f.name != name); // a newer copy replaces the old one
                        files.push(File { name: name.clone(), number, facts: None, dropped: 0, cut: false, charts: 0, problem: None });
                        let (m, tx) = (m.clone(), self.tx.clone());
                        self.runtime.spawn(async move {
                            let facts = read_whole(&m, &path, &name).await;
                            let _ = tx.send(Act::Read { name, number, facts });
                        });
                    }
                    self.files(&files, &conflicts, answered, &check, &around);
                }
                Act::NotPicked(problem) => {
                    files.retain(|f| f.name != PICKING);
                    files.push(File { name: PICKING.into(), number: 0, facts: Some(vec![]), dropped: 0, cut: false, charts: 0, problem: Some(problem) }); // no facts, so it is never saved
                    self.files(&files, &conflicts, answered, &check, &around);
                }
                Act::Read { .. } | Act::Remove(_) => {
                    match act {
                        Act::Remove(name) => files.retain(|f| f.name != name),
                        Act::Read { name, number, facts } => {
                            // Removed meanwhile, or replaced by a newer copy.
                            let Some(f) = files.iter_mut().find(|f| f.name == name && f.number == number) else { continue };
                            match facts {
                                Ok(r) => (f.facts, f.dropped, f.cut, f.charts) = (Some(r.facts), r.dropped, r.cut, r.charts),
                                Err(e) => (f.facts, f.problem) = (Some(vec![]), Some(e)),
                            }
                        }
                        _ => {}
                    }
                    around.guesses.clear();
                    if files.iter().all(|f| f.facts.is_some()) {
                        (check, conflicts, answered) = (self.changed(&files, model.as_ref(), &mut round), vec![], 0);
                    }
                    self.files(&files, &conflicts, answered, &check, &around);
                }
                Act::Compared { round: r, conflicts: c } if r == round => {
                    (check, conflicts) = match c {
                        Ok(mut c) => {
                            let (all, settled) = (everything(&files), both(&self.data));
                            c.retain(|c| {
                                let pairs = pairs(&c.ids, &all);
                                pairs.is_empty() || !pairs.iter().all(|p| settled.contains(p))
                            });
                            if c.is_empty() {
                                compared(&self.data);
                            } else {
                                mark(&self.data, true);
                            }
                            (Check::Done, c)
                        }
                        Err(e) => (Check::Failed(if lasts(&e) { e.into() } else { true.into() }), vec![]),
                    };
                    self.files(&files, &conflicts, answered, &check, &around);
                }
                Act::Compared { .. } => {}
                // Files still being read are compared once they are ready.
                Act::Compare if matches!(check, Check::Failed(_)) && files.iter().all(|f| f.facts.is_some()) => {
                    check = self.compare(model.as_ref(), &files, &mut round);
                    self.files(&files, &conflicts, answered, &check, &around);
                }
                Act::Compare => {}
                Act::Pick(id) => {
                    if !conflicts.first().is_some_and(|c| id.is_empty() || c.ids.contains(&id)) {
                        continue;
                    }
                    if id.is_empty() {
                        let mut settled = both(&self.data);
                        settled.extend(pairs(&conflicts[0].ids, &everything(&files)));
                        save_both(&self.data, &settled);
                    }
                    let open = conflicts.len();
                    let wrong: Vec<String> = conflicts.remove(0).ids.into_iter().filter(|x| !id.is_empty() && *x != id).collect();
                    let all: Vec<Fact> = everything(&files).into_iter().filter(|f| !wrong.contains(&f.id)).collect();
                    for f in &mut files {
                        f.facts = Some(all.iter().filter(|x| x.file == f.name).cloned().collect());
                    }
                    conflicts.iter_mut().for_each(|c| c.ids.retain(|x| !wrong.contains(x)));
                    conflicts.retain(|c| c.ids.len() > 1);
                    answered += open - conflicts.len();
                    save(&self.data, &all);
                    if conflicts.is_empty() {
                        // A third fact can still disagree with the one that was picked. Every round removes a fact or settles a pair for good, so this ends.
                        check = self.compare(model.as_ref(), &files, &mut round);
                    }
                    self.files(&files, &conflicts, answered, &check, &around);
                }
                Act::Facts(name) => {
                    // A file that is being read, or that couldn't be, has none.
                    let Some(file) = files.iter().find(|f| f.name == name) else { continue };
                    if file.facts.as_ref().is_none_or(Vec::is_empty) {
                        continue;
                    }
                    around.page = Page::Facts;
                    (self.show)(facts_view(file));
                }
                Act::Back if matches!(page, Page::Notes(_, true)) => {
                    around.page = Page::Past;
                    self.page(&around);
                }
                Act::Back if page == Page::Files => {}
                Act::Back | Act::Done => self.files(&files, &conflicts, answered, &check, &around),
                Act::Files if model.is_some() => self.files(&files, &conflicts, answered, &check, &around),
                Act::Files | Act::ChangeKey => (self.show)(json!({ "state": "key" })),
                Act::GoOn(id) if !around.open.as_ref().is_some_and(|o| *o.id() == id) => {}
                Act::Start | Act::GoOn(_) => {
                    let all = everything(&files);
                    if let Some(m) = model.clone().filter(|_| !all.is_empty() && conflicts.is_empty() && check == Check::Done && files.iter().all(|f| f.facts.is_some())) {
                        let on = match (&act, around.open) {
                            (Act::GoOn(_), Some(Open::Ended(now))) => {
                                now.go_on();
                                Some(now)
                            }
                            (Act::GoOn(id), Some(Open::Before(..))) => Now::after_crash(&self.data, id).map(Arc::new),
                            _ => None,
                        };
                        return Some((m, all, on));
                    }
                }
            }
        }
        None
    }

    /// The facts are others now: saves them, and compares all files again.
    fn changed(&self, files: &[File], model: Option<&Arc<Model>>, round: &mut u32) -> Check {
        let all = everything(files);
        mark(&self.data, !all.is_empty());
        save(&self.data, &all);
        save_missing(&self.data, files);
        self.compare(model, files, round)
    }

    /// Starts comparing all files. An answer about an older round no longer counts.
    fn compare(&self, model: Option<&Arc<Model>>, files: &[File], round: &mut u32) -> Check {
        *round += 1;
        let all = everything(files);
        if all.is_empty() {
            return Check::Done;
        }
        let Some(m) = model.cloned() else { return Check::Failed(true.into()) };
        let (tx, round) = (self.tx.clone(), *round);
        self.runtime.spawn(async move {
            let conflicts = compare(&m, &all).await;
            let _ = tx.send(Act::Compared { round, conflicts });
        });
        Check::Running
    }

    fn notes(&self, around: &Around, id: &str) -> Option<Value> {
        around.ended(id).map(|now| now.view()).or_else(|| calls::past_view(&self.data, id))
    }

    /// Shows the page that is open in place of the files.
    fn page(&mut self, around: &Around) {
        let view = match &around.page {
            Page::Past => Some(calls::past(&self.data)),
            Page::Notes(id, past) => self.notes(around, id).map(|mut v| {
                v["past"] = (*past).into();
                v
            }),
            Page::Likely => Some(around.guesses.view(None)),
            Page::Files | Page::Facts => None,
        };
        if let Some(view) = view {
            (self.show)(view);
        }
    }

    fn files(&mut self, files: &[File], conflicts: &[Conflict], answered: usize, check: &Check, around: &Around) {
        if around.page != Page::Files {
            return;
        }
        let all = everything(files);
        let list: Vec<Value> = files.iter().map(|f| json!({ "name": f.name, "facts": f.facts.as_ref().map(Vec::len), "dropped": f.dropped, "cut": f.cut, "charts": f.charts, "problem": f.problem })).collect();
        let conflict = conflicts.first().map(|c| {
            let of: Vec<&Fact> = c.ids.iter().filter_map(|id| all.iter().find(|f| f.id == *id)).collect();
            let options: Vec<Value> = of.iter().map(|f| json!({ "id": f.id, "value": differs(f, &of), "source": f.source() })).collect();
            json!({ "question": format!("Your files disagree on {}. Which is right?", c.about), "options": options, "both": true, "at": answered + 1, "of": answered + conflicts.len() })
        });
        let failed = if let Check::Failed(why) = check { why.clone() } else { false.into() };
        (self.show)(json!({ "state": "files", "files": list, "conflict": conflict, "comparing": *check == Check::Running, "failed": failed, "open": around.open(), "likely": !everything(files).is_empty() && files.iter().all(|f| f.facts.is_some()) }));
    }
}

impl Open {
    fn id(&self) -> &String {
        match self {
            Open::Ended(now) => &now.id,
            Open::Before(id, _) => id,
        }
    }
}

impl Around {
    /// The call that has just ended, if it is this one.
    fn ended(&self, id: &str) -> Option<&Arc<Now>> {
        match &self.open {
            Some(Open::Ended(now)) if now.id == id => Some(now),
            _ => None,
        }
    }

    fn open(&self) -> Option<Value> {
        match &self.open {
            Some(Open::Ended(now)) => Some(now.open()),
            Some(Open::Before(_, view)) => Some(view.clone()),
            None => None,
        }
    }
}

/// The facts of one file. The person's own sentences can be taken away one by one.
fn facts_view(file: &File) -> Value {
    let own = file.name == OWN;
    let one = |f: &Fact| if own { json!({ "says": f.says, "place": f.place, "id": f.id }) } else { json!({ "says": f.says, "place": f.place }) };
    let list: Vec<Value> = file.facts.iter().flatten().map(one).collect();
    let mut view = json!({ "state": "facts", "file": file.name, "facts": list, "dropped": file.dropped, "cut": file.cut, "charts": file.charts });
    if own {
        view["own"] = true.into();
    }
    view
}

/// The value that sets this fact apart from the others, or the whole sentence if no single one does.
/// Best one of the same kind as in another fact: 461k against 420k, not 23% against 420k.
fn differs(fact: &Fact, others: &[&Fact]) -> String {
    let values = |f: &Fact| written(&f.says).into_iter().map(|(a, z)| f.says[a..z].to_string()).collect::<Vec<_>>();
    let kind = |v: &str| if v.len() == 4 && (v.starts_with("19") || v.starts_with("20")) { "year".to_string() } else { v.chars().filter(|c| !c.is_ascii_digit() && !matches!(c, '.' | ',')).collect() };
    let (mine, rest) = (values(fact), others.iter().filter(|o| o.id != fact.id).map(|o| values(o)).collect::<Vec<_>>());
    let new = |v: &&String| rest.iter().any(|o| !o.contains(v));
    let alike = |v: &&String| rest.iter().any(|o| !o.contains(v) && o.iter().any(|w| !mine.contains(w) && kind(w) == kind(v)));
    mine.iter().find(alike).or_else(|| mine.iter().find(new)).cloned().unwrap_or_else(|| fact.says.clone())
}

fn everything(files: &[File]) -> Vec<Fact> {
    unique(files.iter().flat_map(|f| f.facts.clone().unwrap_or_default()).collect())
}

fn open_saved(path: &Path) -> Vec<File> {
    let facts: Vec<Fact> = std::fs::read_to_string(path).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    let missing: BTreeMap<String, Missing> = std::fs::read_to_string(path.with_file_name(MISSING)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    let mut files: Vec<File> = vec![];
    for fact in facts {
        match files.iter_mut().find(|f| f.name == fact.file) {
            Some(f) => f.facts.get_or_insert_default().push(fact),
            None => {
                let (dropped, cut, charts) = match missing.get(&fact.file) {
                    Some(Missing::Now(d, c, n)) => (*d, *c, *n),
                    Some(Missing::Before(d, c)) => (*d, *c, 0),
                    None => (0, false, 0),
                };
                files.push(File { name: fact.file.clone(), number: 0, facts: Some(vec![fact]), dropped, cut, charts, problem: None });
            }
        }
    }
    files
}

pub fn save(data: &Path, facts: &[Fact]) {
    let done = std::fs::create_dir_all(data).and_then(|()| std::fs::write(data.join("facts.json"), serde_json::to_string_pretty(facts).unwrap_or_default()));
    if let Err(e) = done {
        eprintln!("the facts couldn't be saved: {e}");
    }
    // What is gone from the facts is gone here too.
    let (settled, known) = (both(data), facts.iter().map(mark_of).collect::<Vec<_>>());
    if settled.iter().any(|p| !p.iter().all(|m| known.contains(m))) {
        save_both(data, &settled.into_iter().filter(|p| p.iter().all(|m| known.contains(m))).collect::<Vec<_>>());
    }
}

/// Facts left out, not read to the end, charts not read. Up to v0.1.34 there was no number for the charts.
#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum Missing {
    Now(usize, bool, usize),
    Before(usize, bool),
}

/// The facts are only as good as the file was read, so this has to be known after a restart too.
fn save_missing(data: &Path, files: &[File]) {
    let missing: BTreeMap<&str, Missing> = files.iter().filter(|f| f.dropped > 0 || f.cut || f.charts > 0).map(|f| (f.name.as_str(), Missing::Now(f.dropped, f.cut, f.charts))).collect();
    let path = data.join(MISSING);
    let done = if !missing.is_empty() { std::fs::write(&path, serde_json::to_string(&missing).unwrap_or_default()) } else if path.exists() { std::fs::remove_file(&path) } else { Ok(()) };
    if let Err(e) = done {
        eprintln!("couldn't note what is missing from the files: {e}");
    }
}

/// What makes a fact the same one after a restart: its file, its quote and its numbers. A changed number is a new fact.
fn mark_of(f: &Fact) -> String {
    let values: Vec<&str> = numbers(&f.says).into_iter().map(|(a, z)| &f.says[a..z]).collect();
    [f.file.as_str(), &f.quote, &values.join(" ")].join("\n")
}

/// Every two of these facts, always in the same order.
fn pairs(ids: &[String], all: &[Fact]) -> Vec<[String; 2]> {
    let mut marks: Vec<String> = ids.iter().filter_map(|id| all.iter().find(|f| f.id == *id)).map(mark_of).collect();
    marks.sort();
    (0..marks.len()).flat_map(|i| (i + 1..marks.len()).map(move |k| (i, k))).map(|(i, k)| [marks[i].clone(), marks[k].clone()]).collect()
}

fn both(data: &Path) -> Vec<[String; 2]> {
    std::fs::read_to_string(data.join(BOTH)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn save_both(data: &Path, pairs: &[[String; 2]]) {
    if let Err(e) = std::fs::write(data.join(BOTH), serde_json::to_string_pretty(pairs).unwrap_or_default()) {
        eprintln!("couldn't note that both facts are right: {e}"); // the question only comes back
    }
}

/// The saved facts were compared, and no question is open. A call can start at once the next time.
pub fn compared(data: &Path) {
    if !data.join(BOTH).exists() {
        save_both(data, &[]);
    }
    mark(data, false);
}

fn mark(data: &Path, uncompared: bool) {
    let path = data.join(UNCOMPARED);
    let done = if uncompared { std::fs::create_dir_all(data).and_then(|()| std::fs::write(&path, "")) } else if path.exists() { std::fs::remove_file(&path) } else { Ok(()) };
    if let Err(e) = done {
        eprintln!("couldn't note whether the files were compared: {e}");
    }
}

pub async fn read_file(model: &Model, path: &Path, name: &str) -> Result<Vec<Fact>, String> {
    read_whole(model, path, name).await.map(|r| r.facts)
}

/// Up to so many characters a file is read with one more sentence, about its first lines. Without it, small files lost what the company does and where.
/// Measured on 25 December 2026: with the sentence, files of up to 1,100 characters came out whole each time, and two of 9,500 about as well as before.
/// But a deck of 17,400 lost three whole slides in 2 of 3 readings, so longer files are read as before.
const SHORT: usize = 4_000;

fn reading_prompt(text: &str) -> String {
    let prompt = include_str!("../prompts/facts.txt");
    if text.chars().count() > SHORT {
        return prompt.to_string();
    }
    let next = "- Copy every number";
    prompt.replacen(next, &format!("{}\n{next}", include_str!("../prompts/opening.txt").trim_end()), 1)
}

/// The facts of a file, and what the person has to know about the rest.
async fn read_whole(model: &Model, path: &Path, name: &str) -> Result<Reading, String> {
    let (parts, charts) = {
        let path = path.to_path_buf(); // a long PDF takes a while to read
        tokio::task::spawn_blocking(move || crate::document::read(&path)).await.map_err(|_| "This file is damaged or locked")??
    };
    let text = parts.iter().map(|p| p.text.as_str()).collect::<Vec<_>>().join("\n\n");
    // A reply that was cut off can end in the middle of a fact. Such a line is no JSON, so `read_facts` drops it.
    let (reply, whole) = model.ask_long(&reading_prompt(&text), &format!("Document: {name}\n\n{text}"), 8000).await?;
    let (kept, dropped) = read_facts(&reply, name, &parts);
    dropped.iter().for_each(|d| eprintln!("{name}: dropped, {}: {}", d.why, d.line));
    let lost = left_out(kept.len(), dropped.iter().filter(|d| d.lost).count());
    match kept.is_empty() {
        true if lost > 0 => Err("Couldn’t read the numbers".into()),
        true if charts > 0 => Err("Couldn’t read the charts".into()),
        true => Err("No facts found".into()),
        false => Ok(Reading { facts: kept, dropped: lost, cut: !whole, charts }),
    }
}

/// How many facts to tell the person about: only clearly more than usual, or people learn to look past it.
/// Measured on 24 December 2026: files that were read well lose 0 to 2 facts, 5% at most. PDFs whose numbers were torn apart lose 6 to 22, two thirds or more.
fn left_out(kept: usize, lost: usize) -> usize {
    if lost >= 3 && lost * 10 >= kept + lost { lost } else { 0 }
}

/// Finds facts that can't both be right. No conflicts means the model said so. If that isn't certain, it is an error.
/// It gets the whole list twice at the same time, the second time from the end, because in one order it always misses the same ones.
pub async fn compare(model: &Arc<Model>, facts: &[Fact]) -> Result<Vec<Conflict>, String> {
    // Plain sentences. With placeholders the model answers "customers customers.1", and the pair is lost.
    let lines: Vec<String> = facts.iter().map(|f| format!("[{}] {}", f.id, f.says)).collect();
    let back: Vec<String> = lines.iter().rev().cloned().collect();
    let (one, two) = tokio::join!(compare_once(model, lines, facts), compare_once(model, back, facts));
    let mut found = one?;
    found.extend(two?);
    found.retain(|c| {
        let of: Vec<&Fact> = facts.iter().filter(|f| c.ids.contains(&f.id)).collect();
        (0..of.len()).any(|i| of[i + 1..].iter().any(|b| can_differ(of[i], b)))
    });
    let found = once(found);
    let many = found.len() >= MANY;
    let mut left = vec![];
    let looks: Vec<_> = found
        .into_iter()
        .map(|c| {
            let (model, of) = (model.clone(), facts.iter().filter(|f| c.ids.contains(&f.id)).cloned().collect::<Vec<_>>());
            tokio::spawn(async move { (!((many || in_words(&of)) && fit(&model, &of).await)).then_some(c) })
        })
        .collect();
    for look in looks {
        left.extend(look.await.map_err(|_| "the comparison stopped")?);
    }
    Ok(left)
}

fn in_words(facts: &[Fact]) -> bool {
    !facts.iter().any(|f| f.says.contains(|c: char| c.is_ascii_digit()))
}

/// A second look at one question, before the person gets it: can these facts all be true? The search names too much in reports with many years and parts.
/// Only a clear yes in both orders takes the question away. If a request fails or the reply is unclear, it stays.
pub async fn fit(model: &Model, facts: &[Fact]) -> bool {
    let lines: Vec<String> = facts.iter().map(|f| format!("[{}] {}", f.source(), f.says)).collect();
    let turned: Vec<String> = lines.iter().rev().cloned().collect();
    let look = async |lines: Vec<String>| model.ask_whole(include_str!("../prompts/pair.txt"), &lines.join("\n"), 80).await.is_ok_and(|reply| clear_yes(&reply));
    let (one, two) = tokio::join!(look(lines), look(turned));
    one && two
}

/// The last line is BOTH and nothing else, and CLASH isn't there at all.
fn clear_yes(reply: &str) -> bool {
    reply.trim().lines().last().is_some_and(|l| l.trim().trim_end_matches('.') == "BOTH") && !reply.contains("CLASH")
}

/// Both orders mostly find the same, and it is asked only once.
fn once(found: Vec<Conflict>) -> Vec<Conflict> {
    let within = |a: &Conflict, b: &Conflict| a.ids.iter().all(|id| b.ids.contains(id));
    let mut all = Vec::<Conflict>::new();
    for c in found {
        if !all.iter().any(|k| within(&c, k)) {
            all.retain(|k| !within(k, &c));
            all.push(c);
        }
    }
    all
}

async fn compare_once(model: &Model, mut lines: Vec<String>, facts: &[Fact]) -> Result<Vec<Conflict>, String> {
    let mut problem = String::new();
    for wait in [0, 1, 2] {
        tokio::time::sleep(Duration::from_secs(wait)).await; // the first one goes at once
        let text = lines.join("\n");
        let third = lines.len() / 3;
        lines.rotate_left(third); // the same text mostly gets the same unusable reply again
        match read_comparison(model.ask_whole(include_str!("../prompts/conflicts.txt"), &text, 1000).await, facts) {
            Ok(conflicts) => return Ok(conflicts),
            Err(e) => problem = e,
        }
        eprintln!("the files couldn't be compared: {problem}");
        if lasts(&problem) {
            break;
        }
    }
    Err(problem)
}

/// Every line has to be NONE or a usable conflict. Only a remark that names no fact is passed over.
fn read_comparison(reply: Result<String, String>, facts: &[Fact]) -> Result<Vec<Conflict>, String> {
    let (reply, mut conflicts, mut none) = (reply?, vec![], false);
    for line in reply.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let (ids, about) = line.split_once('|').unwrap_or((line, ""));
        let mut words = ids.split(|c: char| !c.is_alphanumeric() && c != '_').filter(|w| !w.is_empty()).peekable();
        if words.peek() == Some(&"NONE") {
            none = true;
            continue;
        }
        let mut ids: Vec<String> = words.filter(|w| facts.iter().any(|f| f.id == *w)).map(str::to_string).collect();
        ids.dedup();
        if ids.len() > 1 {
            let about = about.trim().trim_end_matches('.');
            // The question is shown as it is, so it can't hold a number the model made up.
            let about = if about.is_empty() || about.contains(|c: char| c.is_ascii_digit() || c == '{') { "one thing" } else { about };
            conflicts.push(Conflict { ids, about: about.to_string() });
        } else if !ids.is_empty() || line.contains('|') {
            return Err(format!("unusable line: {line}"));
        }
    }
    if conflicts.is_empty() && !none { Err("no usable reply".into()) } else { Ok(conflicts) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fact(id: &str, says: &str) -> Fact {
        Fact { id: id.into(), says: says.into(), quote: says.into(), file: format!("{id}.md"), place: String::new(), asked: None }
    }

    #[test]
    fn only_a_short_file_is_read_with_the_sentence_about_its_first_lines() {
        let (long, opening) = (include_str!("../prompts/facts.txt"), include_str!("../prompts/opening.txt").trim_end());
        let short = reading_prompt("Varden rents pumps.");
        assert_eq!(short.replacen(&format!("{opening}\n"), "", 1), long);
        assert!(short.len() > long.len() && short.contains(&format!("is a fact too.\n{opening}\n- Copy every number")));
        assert_eq!(reading_prompt(&"é".repeat(SHORT)), short); // characters, not bytes
        assert_eq!(reading_prompt(&"e".repeat(SHORT + 1)), long);
    }

    #[test]
    fn a_comparison_counts_only_if_every_line_is_clear() {
        let f = [fact("customers", "We have 138 customers in 9 countries."), fact("customer_count", "There are 141 customers.")];
        let read = |reply: &str| read_comparison(Ok(reply.into()), &f);
        let conflict = |about: &str| vec![Conflict { ids: vec!["customers".into(), "customer_count".into()], about: about.into() }];
        assert_eq!(read("customers customer_count | how many customers there are."), Ok(conflict("how many customers there are")));
        assert_eq!(read("Here is one:\n\ncustomers customer_count | how many customers there are"), Ok(conflict("how many customers there are")));
        assert_eq!(read("customers customer_count | 138 or 141"), Ok(conflict("one thing")));
        assert_eq!(read("NONE"), Ok(vec![]));
        assert_eq!(read(" NONE.\n"), Ok(vec![]));
        // Nothing of this means that the files agree.
        assert!(read_comparison(Err("DeepInfra answered 503.".into()), &f).is_err());
        for bad in ["", " \n ", "The files look fine to me.", "customers | how many", "customers customers | how many", "customers nothing | x\nNONE", "customers customer_count | how many\ncustomers", "customers customers.1 | how many\ncustomer_count customer_count.1 | how many"] {
            assert!(read(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn only_a_clear_yes_takes_a_question_away() {
        for yes in ["BOTH", " BOTH.\n", "One is a part of the other.\nBOTH"] {
            assert!(clear_yes(yes), "{yes}");
        }
        for no in ["", "CLASH", "both", "BOTH or CLASH", "BOTH\nCLASH", "CLASH\nBOTH", "They can BOTH", "BOTH, I think", "NOT BOTH", "BOTH\nbecause one is a part."] {
            assert!(!clear_yes(no), "{no}");
        }
    }

    #[test]
    fn a_contradiction_with_a_number_is_not_only_words() {
        assert!(in_words(&[fact("a", "There is nothing for Infor yet."), fact("b", "There is a ready-made SAP connector.")]));
        assert!(!in_words(&[fact("a", "Churn was 3%."), fact("b", "Most customers left.")]));
    }

    #[test]
    fn a_question_comes_only_once() {
        let c = |ids: &[&str]| Conflict { ids: ids.iter().map(|i| i.to_string()).collect(), about: "x".into() };
        assert_eq!(once(vec![c(&["a", "b"]), c(&["b", "a"]), c(&["c", "d"]), c(&["a", "b", "e"])]), [c(&["c", "d"]), c(&["a", "b", "e"])]);
    }

    #[test]
    fn a_call_starts_only_after_the_files_were_compared() {
        let compared = |conflicts| Act::Compared { round: 0, conflicts };
        let failed = |acts| {
            let (facts, views, _) = run_setup("compared", acts);
            (facts.is_some(), views.last().unwrap()["failed"].clone())
        };
        assert_eq!(failed(vec![compared(Err("DeepInfra answered 503.".into())), Act::Start]), (false, json!(true)));
        assert_eq!(failed(vec![compared(Err("DeepInfra refused the key.".into())), Act::Start]), (false, json!("DeepInfra refused the key.")));
        // Closing the picker without a file changes nothing.
        assert_eq!(failed(vec![compared(Err("x".into())), Act::Add(vec![]), Act::Start]), (false, json!(true)));
        assert_eq!(failed(vec![compared(Err("x".into())), compared(Ok(vec![])), Act::Start]), (true, json!(false)));
    }

    #[test]
    fn a_failed_comparison_does_not_bring_back_an_old_conflict() {
        let (_, _, data) = run_setup("removed", vec![]);
        save(&data, &[fact("deck", "We have 138 customers."), fact("plan", "We have 141 customers.")]);
        let two = || Ok(vec![Conflict { ids: vec!["deck".into(), "plan".into()], about: "how many customers there are".into() }]);
        let (facts, views) = run_in(&data, vec![
            Act::Compared { round: 0, conflicts: two() },
            Act::Start,
            Act::Remove("plan.md".into()),
            Act::Compared { round: 0, conflicts: two() }, // a late answer about the old files
            Act::Start,
            Act::Compared { round: 1, conflicts: Err("DeepInfra answered 503.".into()) },
            Act::Pick("deck".into()),
            Act::Start,
        ]);
        assert!(facts.is_none());
        assert!(views[1]["conflict"].is_object());
        assert!(views[2]["comparing"] == true && views[2]["conflict"].is_null());
        let last = views.last().unwrap();
        assert!(views.len() == 4 && last["failed"] == true && last["comparing"] == false && last["conflict"].is_null());
    }

    #[test]
    fn both_can_be_right() {
        let (_, _, data) = run_setup("both", vec![]);
        save(&data, &[fact("deck", "Growth was 6%."), fact("plan", "Growth was 6.1%."), fact("notes", "Sales were $2 million.")]);
        let two = |a: &str, b: &str| Conflict { ids: vec![a.into(), b.into()], about: "x".into() };
        let compared = Act::Compared { round: 0, conflicts: Ok(vec![two("deck", "plan"), two("plan", "notes")]) };
        let (facts, views) = run_in(&data, vec![compared, Act::Pick("nothing".into()), Act::Pick(String::new()), Act::Start, Act::Pick("notes".into()), Act::Pick(String::new()), Act::Start, Act::Compared { round: 1, conflicts: Ok(vec![]) }, Act::Start]);
        assert!(views[1]["conflict"]["both"] == true && views.len() == 5, "{views:?}"); // the unknown id and the last empty one do nothing
        assert_eq!(facts.unwrap().into_iter().map(|f| f.id).collect::<Vec<_>>(), ["deck", "notes"]);
    }

    #[test]
    fn the_questions_are_counted() {
        let (_, _, data) = run_setup("counted", vec![]);
        save(&data, &["a", "b", "c", "d", "e"].map(|id| fact(id, &format!("{id} is 1."))));
        let c = |a: &str, b: &str| Conflict { ids: vec![a.into(), b.into()], about: "x".into() };
        let round = |round, conflicts| Act::Compared { round, conflicts: Ok(conflicts) };
        let pick = |id: &str| Act::Pick(id.into());
        // Taking away b settles the second question too. An unknown answer doesn't count, and the round after the last question goes on counting.
        let four = vec![c("a", "b"), c("b", "c"), c("c", "d"), c("d", "e")];
        let counted = |views: &[Value]| -> Vec<String> { views.iter().map(|v| &v["conflict"]).filter(|c| !c.is_null()).map(|c| format!("{} of {}", c["at"], c["of"])).collect() };
        let (_, views) = run_in(&data, vec![round(0, four), pick("nothing"), pick("a"), pick(""), pick("d"), round(1, vec![c("a", "c")])]);
        assert_eq!(counted(&views), ["1 of 4", "3 of 4", "4 of 4", "5 of 5"]);
        // Other files are a new count. Their values are new too, or "c" and "d" would still count as settled.
        save(&data, &["a", "b", "c", "d"].map(|id| fact(id, &format!("{id} is 2."))));
        mark(&data, false);
        let (_, views) = run_in(&data, vec![round(0, vec![c("a", "b"), c("c", "d")]), pick("a"), Act::Remove("a.md".into()), round(1, vec![c("c", "d")])]);
        assert_eq!(counted(&views), ["1 of 2", "2 of 2", "1 of 1"]);
    }

    #[test]
    fn facts_from_an_older_cue_are_compared_once() {
        let none = |round| Act::Compared { round, conflicts: Ok(vec![]) };
        let (_, _, data) = run_setup("older", vec![]);
        std::fs::remove_file(data.join(BOTH)).unwrap(); // an older Cue wrote only the facts
        let (facts, views) = run_in(&data, vec![Act::Start, Act::Compared { round: 1, conflicts: Err("DeepInfra answered 503.".into()) }, Act::Start]);
        assert!(facts.is_none() && views[0]["comparing"] == true && views[1]["failed"] == true);
        assert!(!data.join(BOTH).exists(), "a round that failed doesn't count");
        let (facts, views) = run_in(&data, vec![Act::Start, none(1), Act::Start]);
        assert!(views[0]["comparing"] == true && facts.is_some());
        let (facts, views) = run_in(&data, vec![Act::Start]);
        assert!(views[0]["comparing"] == false && facts.is_some(), "the second time it starts at once");
        // With an open question the round hasn't ended.
        save(&data, &[fact("deck", "Growth was 6%."), fact("plan", "Growth was 7%.")]);
        std::fs::remove_file(data.join(BOTH)).unwrap();
        let two = Conflict { ids: vec!["deck".into(), "plan".into()], about: "x".into() };
        run_in(&data, vec![Act::Compared { round: 1, conflicts: Ok(vec![two]) }]);
        assert!(!data.join(BOTH).exists());
        // Without facts there is nothing to compare.
        save(&data, &[]);
        mark(&data, false);
        assert!(run_in(&data, vec![]).1[0]["comparing"] == false);
    }

    #[test]
    fn a_damaged_data_folder_is_no_problem() {
        let (_, _, data) = run_setup("damaged", vec![]);
        save(&data, &[fact("deck", "Growth was 6%."), fact("plan", "Growth was 7%.")]);
        let two = || Act::Compared { round: 0, conflicts: Ok(vec![Conflict { ids: vec!["deck".into(), "plan".into()], about: "x".into() }]) };
        for damaged in [&b""[..], b"[[\"deck", b"{}", b"[[\"only one\"]]", b"\xff\xfe\x00"] {
            std::fs::write(data.join(BOTH), damaged).unwrap();
            assert!(run_in(&data, vec![Act::Start]).0.is_some_and(|f| f.len() == 2));
            // Nothing counts as settled, so the question comes, and answering it writes a good file again.
            let views = run_in(&data, vec![two(), Act::Pick(String::new())]).1;
            assert!(views[1]["conflict"].is_object() && both(&data).len() == 1);
            mark(&data, false);
        }
        // What the marker holds doesn't matter, only that it is there.
        std::fs::write(data.join(UNCOMPARED), b"\xff").unwrap();
        let (facts, views) = run_in(&data, vec![Act::Start]);
        assert!(facts.is_none() && views[0]["comparing"] == true);
    }

    #[test]
    fn what_was_called_right_is_not_asked_again() {
        let (_, _, data) = run_setup("settled", vec![]);
        let now = |plan: &str| [fact("deck", "Growth was 6%."), fact("plan", plan), fact("notes", "Growth was 9%.")];
        let ask = |round, ids: &[&str]| Act::Compared { round, conflicts: Ok(vec![Conflict { ids: ids.iter().map(|i| i.to_string()).collect(), about: "x".into() }]) };
        let asked = |views: &[Value]| views.last().unwrap()["conflict"].is_object();
        save(&data, &now("Growth was 6.1%."));
        // Nothing is taken away, so the round after the last question names the same two again. That has to be the end.
        let (facts, views) = run_in(&data, vec![ask(0, &["deck", "plan"]), Act::Pick(String::new()), Act::Start, ask(1, &["plan", "deck"]), Act::Start]);
        assert!(views[2]["comparing"] == true && !asked(&views) && facts.is_some_and(|f| f.len() == 3), "{views:?}");
        assert!(!data.join(UNCOMPARED).exists());
        // Also after a restart in the middle, and in either order.
        mark(&data, true);
        let (facts, views) = run_in(&data, vec![ask(1, &["deck", "plan"]), Act::Start]);
        assert!(!asked(&views) && facts.is_some_and(|f| f.len() == 3));
        // Only the settled question is left out, not another one from the same round.
        let round = Act::Compared { round: 0, conflicts: Ok([["deck", "plan"], ["deck", "notes"]].map(|p| Conflict { ids: p.map(String::from).to_vec(), about: "x".into() }).to_vec()) };
        assert_eq!(run_in(&data, vec![round]).1.last().unwrap()["conflict"]["options"][1]["id"], "notes");
        mark(&data, false);
        assert!(asked(&run_in(&data, vec![ask(0, &["deck", "plan", "notes"])]).1), "a third value is a new question");
        // A new number is a new question, and nothing about the old one stays behind.
        save(&data, &now("Growth was 7%."));
        mark(&data, false);
        assert!(asked(&run_in(&data, vec![ask(0, &["deck", "plan"])]).1));
        assert_eq!(both(&data), Vec::<[String; 2]>::new());
    }

    #[test]
    fn what_is_missing_from_a_file_is_still_known_after_a_restart() {
        assert_eq!([(20, 0), (20, 2), (76, 3), (31, 60), (0, 6)].map(|(kept, lost)| left_out(kept, lost)), [0, 0, 0, 60, 6]);
        let row = |v: &[Value], i: usize| { let f = &v.last().unwrap()["files"][i]; (f["dropped"].as_u64().unwrap(), f["cut"].as_bool().unwrap()) };
        let (_, _, data) = run_setup("dropped", vec![]);
        let read = |number, dropped, cut| Act::Read { name: "plan.md".into(), number, facts: Ok(Reading { facts: vec![fact("plan", "We have 141 customers.")], dropped, cut, charts: 0 }) };
        let (_, views) = run_in(&data, vec![add_plan(), read(1, 60, false)]);
        assert!(row(&views, 0) == (0, false) && row(&views, 1) == (60, false));
        assert_eq!(row(&run_in(&data, vec![Act::Files]).1, 1), (60, false));
        run_in(&data, vec![add_plan(), read(2, 0, true)]);
        assert_eq!(row(&run_in(&data, vec![Act::Files]).1, 1), (0, true));
        // A better copy of the file, or none any more: nothing is left of it.
        let (_, views) = run_in(&data, vec![add_plan(), read(2, 0, false)]);
        assert!(row(&views, 1) == (0, false) && !data.join(MISSING).exists());
        run_in(&data, vec![add_plan(), read(2, 60, true), Act::Remove("plan.md".into())]);
        assert!(!data.join(MISSING).exists());
    }

    #[test]
    fn charts_that_were_not_read_are_still_known_after_a_restart() {
        let (_, _, data) = run_setup("charts", vec![]);
        let read = Act::Read { name: "plan.md".into(), number: 1, facts: Ok(Reading { facts: vec![fact("plan", "We have 141 customers.")], charts: 2, ..Default::default() }) };
        let row = |v: &[Value]| v.last().unwrap()["files"][1].clone();
        assert_eq!(row(&run_in(&data, vec![add_plan(), read]).1)["charts"], 2);
        assert_eq!(row(&run_in(&data, vec![Act::Files]).1)["charts"], 2);
        // The note of an older Cue has only two values.
        std::fs::write(data.join(MISSING), r#"{"plan.md":[60,true]}"#).unwrap();
        let old = row(&run_in(&data, vec![Act::Files]).1);
        assert_eq!((&old["dropped"], &old["cut"], &old["charts"]), (&json!(60), &json!(true), &json!(0)));
    }

    #[test]
    fn closing_cue_does_not_skip_the_comparison() {
        let (_, _, data) = run_setup("restart", vec![]);
        let compared = |conflicts| Act::Compared { round: 1, conflicts };
        let two = Conflict { ids: vec!["deck".into(), "plan".into()], about: "x".into() };
        mark(&data, true);
        let (facts, views) = run_in(&data, vec![Act::Start]);
        assert!(facts.is_none() && views[0]["comparing"] == true);
        run_in(&data, vec![compared(Ok(vec![two]))]);
        assert!(data.join(UNCOMPARED).exists(), "a conflict is still open");
        let (facts, _) = run_in(&data, vec![compared(Ok(vec![])), Act::Start]);
        assert!(facts.is_some() && !data.join(UNCOMPARED).exists());
        // A new set of files has to be compared again.
        run_in(&data, vec![Act::Add(vec!["plan.md".into()]), Act::Read { name: "plan.md".into(), number: 1, facts: Ok(Reading { facts: vec![fact("plan", "We have 141 customers.")], ..Default::default() }) }]);
        assert!(data.join(UNCOMPARED).exists());
    }

    /// Two files that disagree, ready to be compared, and the acts for them. "plan.md" is the one that is added again.
    fn two_files(folder: &str) -> PathBuf {
        let (_, _, data) = run_setup(folder, vec![]);
        save(&data, &[fact("deck", "We have 138 customers."), fact("plan", "We have 141 customers.")]);
        data
    }

    fn found(round: u32, ids: &[&str]) -> Act {
        let two = Conflict { ids: ids.iter().map(|i| i.to_string()).collect(), about: "how many customers there are".into() };
        Act::Compared { round, conflicts: Ok(if ids.is_empty() { vec![] } else { vec![two] }) }
    }

    fn add_plan() -> Act {
        Act::Add(vec!["plan.md".into()])
    }

    fn plan_read(number: u32, says: &str) -> Act {
        Act::Read { name: "plan.md".into(), number, facts: Ok(Reading { facts: vec![fact("plan", says)], ..Default::default() }) }
    }

    const NEW: &str = "We have 138 customers in all.";

    fn is_new(facts: Option<Vec<Fact>>) -> bool {
        facts.is_some_and(|f| f.iter().map(|f| f.says.as_str()).eq(["We have 138 customers.", NEW]))
    }

    #[test]
    fn a_comparison_of_the_old_files_asks_nothing_about_the_new_ones() {
        let data = two_files("added-comparing");
        mark(&data, true); // so round 1 is running from the start
        let (facts, views) = run_in(&data, vec![add_plan(), found(1, &["deck", "plan"]), Act::Pick("deck".into()), Act::Start, plan_read(2, NEW), Act::Start, found(3, &[]), Act::Start]);
        assert!(views.iter().all(|v| v["conflict"].is_null()) && views.len() == 4, "{views:?}");
        assert!(views[1]["comparing"] == false && views[1]["files"][1]["facts"].is_null() && views[2]["comparing"] == true);
        assert!(is_new(facts));
    }

    #[test]
    fn an_open_question_goes_when_files_are_added() {
        let data = two_files("added-asking");
        let (facts, views) = run_in(&data, vec![found(0, &["deck", "plan"]), add_plan(), Act::Pick("plan".into()), Act::Start, plan_read(1, NEW), found(2, &[]), Act::Start]);
        assert!(views[1]["conflict"].is_object() && views[2..].iter().all(|v| v["conflict"].is_null()), "{views:?}");
        assert!(is_new(facts), "answering it late takes nothing away");
    }

    #[test]
    fn the_newest_copy_of_a_file_counts() {
        let data = two_files("added-twice");
        let (facts, _) = run_in(&data, vec![add_plan(), add_plan(), plan_read(2, NEW), plan_read(1, "We have 141 customers."), found(3, &[]), Act::Start]);
        assert!(is_new(facts), "the older copy was read last");
    }

    #[test]
    fn a_removed_file_that_is_read_late_changes_nothing() {
        let data = two_files("added-removed");
        let late = Act::Read { name: "notes.md".into(), number: 1, facts: Ok(Reading::default()) };
        let (_, views) = run_in(&data, vec![Act::Add(vec!["notes.md".into()]), Act::Remove("notes.md".into()), found(2, &["deck", "plan"]), late]);
        assert!(views.last().unwrap()["conflict"].is_object(), "the question about the others stays");
    }

    #[test]
    fn after_the_last_question_the_files_are_compared_again() {
        let (_, _, data) = run_setup("again", vec![]);
        save(&data, &[fact("deck", "Runway is 21 months."), fact("call", "Runway is about 18 months."), fact("plan", "Runway is 18 months.")]);
        let compared = |round, ids: &[&str]| {
            let two = Conflict { ids: ids.iter().map(|i| i.to_string()).collect(), about: "how long the runway is".into() };
            Act::Compared { round, conflicts: Ok(if ids.is_empty() { vec![] } else { vec![two] }) }
        };
        // The model named only two of the three. Picking doesn't let the third one through.
        let (facts, views) = run_in(&data, vec![compared(0, &["deck", "call"]), Act::Pick("deck".into()), Act::Start]);
        assert!(facts.is_none() && views.last().unwrap()["comparing"] == true && data.join(UNCOMPARED).exists());
        // Closing Cue now doesn't skip the second round either. The first one after a restart has number 1.
        let (facts, views) = run_in(&data, vec![Act::Start, compared(1, &["deck", "plan"]), Act::Pick("deck".into()), Act::Start, compared(1, &["deck", "plan"]), compared(2, &[]), Act::Start]);
        assert!(views[0]["comparing"] == true && views[1]["conflict"].is_object());
        assert_eq!(facts.unwrap().into_iter().map(|f| f.id).collect::<Vec<_>>(), ["deck"]);
        assert!(!data.join(UNCOMPARED).exists());
    }

    #[test]
    fn the_value_that_differs_is_the_one_shown() {
        let (a, b) = (fact("a", "In 2026 we had 138 customers."), fact("b", "In 2026 we had 141 customers."));
        assert_eq!(differs(&a, &[&a, &b]), "138");
        assert_eq!(differs(&b, &[&a, &b]), "141");
        let (a, b) = (fact("a", "Active Members grew 23% to 461k in 2026."), fact("b", "There were 420k Active Members in 2026."));
        assert_eq!([differs(&a, &[&a, &b]), differs(&b, &[&a, &b])], ["461k", "420k"]);
        let (a, b) = (fact("a", "In 2025 we had 138 customers."), fact("b", "We have 141 customers."));
        assert_eq!([differs(&a, &[&a, &b]), differs(&b, &[&a, &b])], ["138", "141"]);
    }

    /// Runs setup with one saved file, "deck.md". Gives back the facts it started with, every view it showed, and the folder.
    fn run_setup(folder: &str, acts: Vec<Act>) -> (Option<Vec<Fact>>, Vec<Value>, PathBuf) {
        let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/test-setup").join(folder);
        let _ = std::fs::remove_dir_all(&data);
        save(&data, &[fact("deck", "We have 138 customers.")]);
        save_both(&data, &[]);
        let (facts, views) = run_in(&data, acts);
        (facts, views, data)
    }

    fn run_in(data: &Path, acts: Vec<Act>) -> (Option<Vec<Fact>>, Vec<Value>) {
        run_after(None, data, acts)
    }

    fn run_after(ended: Option<Arc<Now>>, data: &Path, acts: Vec<Act>) -> (Option<Vec<Fact>>, Vec<Value>) {
        // Nothing drives this runtime, so no request is ever sent.
        let runtime = tokio::runtime::Builder::new_current_thread().build().unwrap();
        let (tx, rx) = mpsc::channel();
        acts.into_iter().for_each(|a| tx.send(a).unwrap());
        drop(tx); // setup ends when it has read them all
        let mut views = vec![];
        let setup = Setup { data: data.into(), runtime: runtime.handle().clone(), tx: mpsc::channel().0, show: |v| views.push(v), ended, copy: |_| true };
        let facts = setup.run(&rx, Some("not a key".into())).map(|(_, facts, on)| facts.into_iter().chain(on.map(|n| fact("on", &n.id))).collect());
        (facts, views)
    }

    #[test]
    fn the_facts_of_a_file_stay_until_back_and_then_the_files_are_up_to_date() {
        let read = |says: &str| Act::Read { name: "deck.md".into(), number: 0, facts: Ok(Reading { facts: vec![Fact { place: "page 4".into(), ..fact("deck", says) }, fact("deck", "It snows.")], ..Reading::default() }) };
        let (_, views, _) = run_setup("facts", vec![Act::Back, Act::Facts("other.md".into()), Act::Facts("deck.md".into()), read("We have 141 customers."), Act::Back, Act::Back, Act::Facts("deck.md".into()), Act::Files]);
        let states: Vec<_> = views.iter().map(|v| v["state"].as_str().unwrap()).collect();
        assert_eq!(states, ["files", "facts", "files", "facts", "files"]); // nothing for Back without a list, for a file that isn't there, and for what was read meanwhile
        assert_eq!(views[1], json!({ "state": "facts", "file": "deck.md", "facts": [{ "says": "We have 138 customers.", "place": "" }], "dropped": 0, "cut": false, "charts": 0 }));
        assert_eq!((&views[2]["files"][0]["facts"], &views[2]["comparing"]), (&json!(2), &json!(true)));
        assert_eq!(views[3]["facts"], json!([{ "says": "We have 141 customers.", "place": "page 4" }, { "says": "It snows.", "place": "" }]));
    }

    #[test]
    fn a_gap_is_filled_with_a_sentence_that_can_be_taken_away_again() {
        let gap = |q: &str, line: Option<&str>| Likely { question: q.into(), line: line.map(str::to_string), source: line.map(|_| "deck".into()) };
        let list = vec![gap("How long is setup?", None), gap("How many customers?", Some("We have 138."))];
        let acts = vec![Act::Likely, Act::Guess(" a bank ".into()), Act::Guessed(0, Err("old".into())), Act::Guessed(1, Ok(list)), Act::Fill("How long is setup?\ntwo weeks".into()), Act::Fill("How long is setup?\nSetup takes two weeks.".into()), Act::Facts(OWN.into()), Act::Drop("your_note_1".into())];
        let (_, views, data) = run_setup("likely", acts);
        let v: Vec<_> = views.iter().filter(|v| v["state"] == "likely").collect();
        assert_eq!((v.len(), v[0].get("gaps"), v[1]["busy"].as_bool(), v[1]["who"].as_str()), (5, None, Some(true), Some("a bank")));
        assert_eq!((v[2]["gaps"][0]["question"].as_str(), v[2]["shown"][0]["line"].as_str()), (Some("How long is setup?"), Some("We have 138.")));
        assert!(v[3]["unfit"]["question"] == "How long is setup?" && v[3]["filled"] == json!([]));
        assert!(v[4].get("unfit").is_none() && v[4]["filled"] == json!(["How long is setup?"]));
        let own = views.iter().find(|v| v["state"] == "facts").unwrap();
        assert_eq!((&own["own"], &own["facts"]), (&json!(true), &json!([{ "says": "Setup takes two weeks.", "place": "", "id": "your_note_1" }])));
        let end = views.last().unwrap();
        assert_eq!(end["likely"], true);
        assert_eq!((end["state"].as_str(), end["files"].as_array().unwrap().len()), (Some("files"), 1));
        assert!(!std::fs::read_to_string(data.join("facts.json")).unwrap().contains("two weeks"));
    }

    #[test]
    fn a_call_that_has_ended_shows_its_notes_and_can_go_on() {
        let (_, _, data) = run_setup("notes", vec![]);
        let _ = std::fs::remove_dir_all(data.join("calls"));
        let now = Arc::new(Now::for_test(&data, 40));
        now.heard(0, "How many customers do you have?");
        let id = || now.id.clone();
        let acts = vec![Act::Facts("other.md".into()), Act::Done, Act::Notes(id()), Act::Back, Act::Back, Act::GoOn("another".into())];
        let (facts, views) = run_after(Some(now.clone()), &data, acts);
        let states: Vec<_> = views.iter().map(|v| (v["state"].as_str().unwrap(), v["past"] == true)).collect();
        assert_eq!(states, [("notes", false), ("files", false), ("notes", true), ("past", false), ("files", false)]);
        assert_eq!(views[1]["open"]["id"], id());
        assert!(facts.is_none()); // another call can't go on
        let (facts, _) = run_after(Some(now.clone()), &data, vec![Act::GoOn(id())]);
        assert_eq!(facts.unwrap()[1].says, id());
        // Cue has been closed since.
        let (facts, views) = run_in(&data, vec![Act::GoOn(id())]);
        assert_eq!((&views[0]["open"]["id"], facts.unwrap()[1].says.as_str()), (&json!(id()), id().as_str()));
        // Deleting another one changes nothing. Once it is deleted itself, it isn't offered any more.
        let (_, views) = run_in(&data, vec![Act::Delete("2026-01-01 10-00-00".into()), Act::Back]);
        assert_eq!(views.last().unwrap()["open"]["id"], id());
        let (facts, views) = run_in(&data, vec![Act::Delete(id()), Act::Back, Act::GoOn(id())]);
        assert_eq!((&views[0]["open"]["id"], &views.last().unwrap()["state"], &views.last().unwrap()["open"]), (&json!(id()), &json!("files"), &Value::Null));
        assert!(facts.is_none());
        // A few seconds are no call.
        let (_, views) = run_after(Some(Arc::new(Now::for_test(&data, 0))), &data, vec![]);
        assert_eq!(views[0]["state"], "files");
    }

    #[test]
    fn a_picker_that_was_closed_shows_why_once_and_start_still_works() {
        let (facts, views, _) = run_setup("start", vec![Act::NotPicked("first".into()), Act::NotPicked("second".into()), Act::Start]);
        let rows = json!([{ "name": "deck.md", "facts": 1, "dropped": 0, "cut": false, "charts": 0, "problem": null }, { "name": PICKING, "facts": 0, "dropped": 0, "cut": false, "charts": 0, "problem": "second" }]);
        assert_eq!(views.last().unwrap()["files"], rows);
        assert_eq!(facts.unwrap().iter().map(|f| f.file.as_str()).collect::<Vec<_>>(), ["deck.md"]);
    }

    #[test]
    fn a_picker_that_was_closed_is_never_saved_and_is_not_enough_to_start() {
        // Removing the only file saves what is left.
        let (facts, views, data) = run_setup("saved", vec![Act::NotPicked("why".into()), Act::Remove("deck.md".into()), Act::Start]);
        assert_eq!(views.last().unwrap()["files"], json!([{ "name": PICKING, "facts": 0, "dropped": 0, "cut": false, "charts": 0, "problem": "why" }]));
        assert!(facts.is_none());
        assert_eq!(std::fs::read_to_string(data.join("facts.json")).unwrap(), "[]");
    }
}
