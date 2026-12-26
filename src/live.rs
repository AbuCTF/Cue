//! The call itself: sound in, views out. Knows nothing about windows, keys on the keyboard or how it looks.

use crate::calls;
use crate::facts::{Also, Point, Reply, Sheet};
use crate::model::{Model, NO_CONNECTION};
use crate::sound::{Gate, Hearing, Now};
use crate::speech::{RATE, Speech};
use serde_json::{Value, json};
use std::sync::atomic::Ordering::Relaxed;
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

const ANSWER: &str = include_str!("../prompts/answer.txt");
const LONGER: &str = include_str!("../prompts/longer.txt");

const PAUSE: f32 = 0.24; // seconds of quiet before a draft is asked for
const HOLD: f32 = 0.6; // quiet before an answer may appear, so a short pause doesn't trigger it
const OVER: f32 = 1.2; // quiet that ends what they were saying. Without a question mark an answer waits for it too, because people pause about a second between two sentences
const STILL: f32 = 0.9; // no new words for this long counts as a pause too, for calls with noise or music
const FAINT: f32 = 0.006; // loudness below this is quiet
const STAY: Duration = Duration::from_secs(25);
const GLANCE: Duration = Duration::from_secs(6); // for notes such as Paused
const SOON: u64 = 5 * 60; // so many seconds before the planned end comes the first note about the time
const LATE: u64 = 60; // a note about the time that couldn't be shown for so long isn't shown any more
const CLOSED: Duration = Duration::from_secs(3 * 60); // the call's app has been closed for so long: the call counts as over
const SILENT: Duration = Duration::from_secs(30 * 60); // the same if nobody has spoken for so long and the planned time is over
const NO_END: Duration = Duration::from_secs(60 * 60); // or for so long, if the call has no planned end
const ALIVE: Duration = Duration::from_secs(30); // how often call.json says that the call is still going on
const COPIED: Duration = Duration::from_millis(1500);
pub const BRIEF: Duration = Duration::from_secs(3); // for "Listening" and the line after a second start
const TRIES: u32 = 8;

/// What they do, and how they are called. Only keys that a small keyboard without F keys, Home and End has too.
pub const KEYS: [(&str, &str); 8] = [
    ("Turn Cue off or on", "Ctrl Alt Esc"),
    ("Answer, or more", "Ctrl Alt Enter"),
    ("Where was I", "Ctrl Alt Backspace"),
    ("Copy the answer", "Ctrl Alt G"),
    ("Fainter", "Ctrl Alt Down"),
    ("Stronger", "Ctrl Alt Up"),
    ("Move the panel left", "Ctrl Alt Left"),
    ("Move the panel right", "Ctrl Alt Right"),
];

/// What doesn't wait behind the sound that has piled up, so it has a channel of its own. With the moment it was asked for.
pub enum Soon {
    /// The panel came back, and says why: "open" after a second start, "paused" or "on".
    Say(Instant, &'static str),
    /// Copy what is up, or the last answer, with this function.
    Copy(Instant, fn(&str) -> bool),
}

/// Turns sound into words.
pub trait Ears {
    fn hear(&mut self, sound: &[f32]) -> String;
    fn reset(&mut self);
}

impl Ears for Speech {
    fn hear(&mut self, sound: &[f32]) -> String {
        Speech::hear(self, sound)
    }

    fn reset(&mut self) {
        Speech::reset(self);
    }
}

pub enum Event {
    /// With the stretch it was recorded in.
    Sound(u32, Vec<f32>),
    Drafted { id: u64, reply: Result<String, String> },
    Longer { id: u64, reply: Result<String, String> },
    /// Answer, and again for more.
    More,
    /// Where was I.
    Back,
    /// The gate has changed: paused, listening again, or back to the setup screens. Only wakes the loop, which looks at the gate itself.
    Turned,
    Keys,
}

struct Draft {
    id: u64,
    turn: u32,
    said: String,
    reply: Option<Result<String, String>>,
    shown: bool,
    forced: bool,
}

/// Stands for the fact when there was none.
const UNKNOWN: &str = "not in the facts";

/// A question that got a reply, with the ids of its facts, so "And the year before?" still makes sense after a remark.
struct Asked {
    turn: u32,
    said: String,
    facts: String,
}

struct Answer {
    id: u64,
    line: String,
    source: String,
    also: Option<Also>,
    points: Vec<Point>,
    at: usize,
    turn: u32,
    seen: Vec<String>, // the facts shown so far, if the same question came again
}

#[derive(PartialEq, Clone, Copy, Debug)]
enum Screen {
    Rest,
    Ask,
    Answer,
    More,
    Note,
    Brief,
    Deaf,
    Other,
}

pub struct Live<F: FnMut(Value), E: Ears = Speech> {
    sheet: Sheet,
    answer_prompt: Arc<str>,
    longer_prompt: Arc<str>,
    model: Arc<Model>,
    runtime: tokio::runtime::Handle,
    tx: mpsc::Sender<Event>,
    show: F,
    gate: Arc<Gate>,
    stretch: u32, // the one that everything here belongs to
    hearing: Arc<Hearing>,
    deaf: Option<Option<String>>, // what `hearing` said last. Always nothing while paused
    speech: E,
    text: String,
    before: String,
    asked: Vec<Asked>, // the last few questions that got a reply on the panel. Only here, and gone with `forget`
    later: String,      // what they said after the last of them, such as "Right, okay."
    turn: u32, // counts what they said, one up after each end
    quiet: f32,
    still: f32,
    next_id: u64,
    tries: u32,
    draft: Option<Draft>,
    waiting: Option<Draft>, // they finished, but the answer is still on its way
    answer: Option<Answer>,
    wants_more: bool,
    screen: Screen,
    since: Instant,
    view: Value, // the one that belongs to `screen`
    copied: Option<Instant>, // since when a note about copying covers it
    now: Arc<calls::Now>,
    timed: (u32, u64), // the planned minutes, and up to which second the notes about the time are done
    spoke: Instant,
    alive: Instant,
    closed: Option<Instant>, // since when the call's app is closed
}

impl<F: FnMut(Value), E: Ears> Live<F, E> {
    #[allow(clippy::too_many_arguments)]
    pub fn new(sheet: Sheet, model: Arc<Model>, speech: E, gate: (Arc<Gate>, u32), hearing: Arc<Hearing>, now: Arc<calls::Now>, runtime: tokio::runtime::Handle, tx: mpsc::Sender<Event>, show: F) -> Self {
        Self {
            answer_prompt: format!("{ANSWER}{}", sheet.text).into(),
            longer_prompt: format!("{LONGER}{}", sheet.text).into(),
            sheet, model, runtime, tx, show, speech, gate: gate.0, stretch: gate.1, hearing, deaf: None,
            text: String::new(), before: String::new(), asked: vec![], later: String::new(), turn: now.next_turn(), quiet: 0.0, still: 0.0, tries: 0,
            next_id: u64::from(gate.1) << 32, // a late reply from an earlier call never fits a question of this one
            draft: None, waiting: None, answer: None, wants_more: false,
            screen: Screen::Rest, since: Instant::now(), view: json!({ "state": "rest" }), copied: None,
            timed: (0, 0), spoke: Instant::now(), alive: Instant::now(), closed: None, now,
        }
    }

    /// Runs until the person goes back to setup, and hands back the listener for the next time.
    pub fn run(mut self, rx: &mpsc::Receiver<Event>, soon: &mpsc::Receiver<Soon>) -> Option<E> {
        loop {
            let event = rx.recv_timeout(Duration::from_millis(200));
            // Before every single event, so a pause never waits behind sound that has piled up.
            let now = self.gate.stretch();
            if now != self.stretch {
                self.stretch = now;
                self.forget();
                self.deaf = self.deaf_now();
                match Gate::during(now) {
                    Now::Off => return Some(self.speech),
                    Now::On if self.deaf.is_some() => self.settle(),
                    Now::On => self.put(Screen::Brief, json!({ "state": "on" })), // only after a pause: a call begins with the gate already on
                    Now::Paused => self.put(Screen::Note, json!({ "state": "paused" })),
                }
            }
            // Shown when it changes, not again and again. An answer keeps its time, and `rest` comes to it afterwards.
            let deaf = self.deaf_now();
            if deaf != self.deaf {
                self.deaf = deaf;
                if [Screen::Rest, Screen::Ask, Screen::Brief, Screen::Deaf].contains(&self.screen) {
                    self.settle();
                }
            }
            match event {
                Ok(event) => self.take(event),
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => return None,
            }
            while let Ok(soon) = soon.try_recv() {
                match soon {
                    Soon::Say(at, say) => {
                        if let Some(screen) = says(self.screen, at.elapsed(), say) {
                            self.put(screen, json!({ "state": say }));
                        }
                    }
                    // If that was long ago, the person may have copied something else since.
                    Soon::Copy(at, write) if at.elapsed() < BRIEF => self.copy(write),
                    Soon::Copy(..) => {}
                }
            }
            if self.copied.take_if(|t| t.elapsed() > COPIED).is_some() {
                let mut view = self.view.clone();
                view["again"] = true.into(); // so it isn't raised a second time
                (self.show)(view);
            }
            self.over();
            self.time();
            let stay = match self.screen {
                Screen::Rest | Screen::Deaf => continue,
                Screen::Note => GLANCE,
                Screen::Brief => BRIEF,
                Screen::More => STAY * 3,
                _ => STAY,
            };
            if self.since.elapsed() > stay {
                self.rest();
            }
        }
    }

    /// The note about the time, only while nothing else is on the panel.
    fn time(&mut self) {
        if calls::gone(self.alive) > ALIVE {
            self.alive = Instant::now();
            let now = self.now.clone();
            self.runtime.spawn_blocking(move || now.alive()); // the disk may take its time
        }
        let planned = self.now.planned.load(Relaxed);
        if planned != self.timed.0 {
            self.timed = (planned, 0); // changed during the call, so it counts anew
        }
        if self.screen != Screen::Rest || Gate::during(self.stretch) != Now::On {
            return;
        }
        if let Some((left, done)) = time_note(calls::gone(self.now.begun).as_secs(), planned, self.timed.1) {
            self.timed.1 = done;
            self.put(Screen::Note, json!({ "state": "time", "left": left, "of": planned }));
        }
    }

    /// Whether the call counts as over. Cue goes on listening, and when somebody speaks it is the same call again.
    fn over(&mut self) {
        let closed = matches!(self.deaf, Some(Some(_)));
        self.closed = if closed { self.closed.or_else(|| Some(Instant::now())) } else { None };
        let planned = u64::from(self.now.planned.load(Relaxed)) * 60;
        let silent = calls::gone(self.spoke) >= if planned == 0 { NO_END } else { SILENT } && calls::gone(self.now.begun).as_secs() >= planned;
        let why = if self.closed.is_some_and(|t| calls::gone(t) >= CLOSED) { "app closed" } else { "silent" };
        if Gate::during(self.stretch) == Now::On && (why == "app closed" || silent) && self.now.is_over(why) {
            let now = self.now.clone();
            self.runtime.spawn_blocking(move || now.end());
        }
    }

    /// Nothing that was heard so far goes on into the next stretch, not even as what was said before.
    fn forget(&mut self) {
        // A question whose answer never came is still something to check.
        for d in [&self.draft, &self.waiting].into_iter().flatten().filter(|d| !d.shown && d.said.contains('?')) {
            self.now.unanswered(d.turn, &d.said);
        }
        self.turn += 1; // what is said next is a line of its own
        self.text.clear();
        self.before.clear();
        self.asked.clear();
        self.later.clear();
        (self.quiet, self.still) = (0.0, 0.0);
        (self.draft, self.waiting) = (None, None);
        self.speech.reset();
    }

    fn put(&mut self, screen: Screen, view: Value) {
        (self.screen, self.since, self.copied) = (screen, Instant::now(), None);
        self.view = view.clone();
        (self.show)(view);
    }

    fn deaf_now(&self) -> Option<Option<String>> {
        (Gate::during(self.stretch) == Now::On).then(|| self.hearing.deaf()).flatten()
    }

    /// Nothing to show, unless Cue can't hear the call. Then that stays up for as long as it lasts.
    fn rest(&mut self) {
        if self.screen != if self.deaf.is_some() { Screen::Deaf } else { Screen::Rest } {
            self.settle();
        }
    }

    fn settle(&mut self) {
        match &self.deaf {
            Some(Some(app)) => self.put(Screen::Deaf, json!({ "state": "nosound", "app": app })),
            Some(None) => self.put(Screen::Deaf, json!({ "state": "nosound" })),
            None => self.put(Screen::Rest, json!({ "state": "rest" })),
        }
    }

    pub fn take(&mut self, event: Event) {
        match event {
            Event::Sound(stretch, sound) if stretch == self.stretch => self.sound(&sound),
            Event::Sound(..) | Event::Turned => {}
            Event::Drafted { id, reply } => {
                if let Some(d) = self.draft.as_mut().filter(|d| d.id == id) {
                    d.reply = Some(reply);
                    self.present();
                } else if let Some(d) = self.waiting.take_if(|d| d.id == id) {
                    self.show_reply(id, d.turn, &d.said, reply);
                }
            }
            Event::Longer { id, reply } => {
                let points = reply.map(|r| self.sheet.read_points(&r)).unwrap_or_default();
                if let Some(a) = self.answer.as_mut().filter(|a| a.id == id) {
                    a.points = points;
                    if std::mem::take(&mut self.wants_more) && self.screen == Screen::Answer {
                        self.show_points();
                    }
                }
            }
            Event::More => self.more(),
            Event::Back => self.back(),
            Event::Keys => {
                let keys: Vec<Value> = KEYS.iter().map(|(does, keys)| json!({ "does": does, "keys": keys })).collect();
                self.put(Screen::Other, json!({ "state": "keys", "keys": keys }));
            }
        }
    }

    fn sound(&mut self, sound: &[f32]) {
        let seconds = sound.len() as f32 / RATE as f32;
        let loud = (sound.iter().map(|x| x * x).sum::<f32>() / sound.len().max(1) as f32).sqrt();
        self.quiet = if loud < FAINT { self.quiet + seconds } else { 0.0 };
        let text = self.speech.hear(sound);
        if self.gate.stretch() != self.stretch {
            return; // paused while this was worked through
        }
        self.still = if text == self.text { self.still + seconds } else { 0.0 };
        if text != self.text && !text.is_empty() {
            self.now.heard(self.turn, &text);
            self.spoke = Instant::now();
        }
        self.text = text;

        if !self.text.is_empty() {
            if (self.quiet >= PAUSE || self.still >= STILL) && self.draft.as_ref().is_none_or(|d| d.said != self.text) {
                self.ask(self.text.clone(), false);
                if self.text.ends_with('?') && self.screen != Screen::More {
                    self.put(Screen::Ask, json!({ "state": "ask", "question": last_question(&self.text) }));
                }
            }
            self.present();
            let done = self.draft.as_ref().is_some_and(|d| d.shown);
            let long = self.text.split_whitespace().count() > 80 && self.still >= PAUSE;
            let over = self.quiet >= OVER || self.still >= OVER + STILL;
            let asked = self.draft.as_ref().is_some_and(|d| d.said == self.text);
            if over && asked || self.quiet >= 8.0 || long && done {
                self.waiting = self.draft.take().filter(|d| !d.shown).or(self.waiting.take());
                self.end();
            }
        }
    }

    /// They have finished. What got no reply, at least not yet, stays as a remark.
    fn end(&mut self) {
        self.before = tail(&self.text, 300);
        if self.asked.last().is_none_or(|a| a.turn != self.turn) {
            self.later = tail(format!("{} {}", self.later, self.text).trim(), 300);
        }
        self.turn += 1;
        self.text.clear();
        self.speech.reset();
    }

    fn ask(&mut self, said: String, forced: bool) {
        self.tries = 0;
        self.ask_in(Duration::ZERO, said, forced);
    }

    fn ask_in(&mut self, delay: Duration, said: String, forced: bool) {
        self.next_id += 1;
        let id = self.next_id;
        if crate::test_switch("CUE_HEARD").is_some() {
            eprintln!("         heard: {said} (before: {})", self.before);
        }
        let mut user = question(&earlier(&self.asked, if self.later.ends_with(&said) { "" } else { &self.later }), &said);
        if forced {
            user += "\n(The person you help asked for an answer to this, so don't reply with SKIP.)";
        }
        self.draft = Some(Draft { id, turn: self.turn, said, reply: None, shown: false, forced });
        let (model, tx, system, gate, stretch) = (self.model.clone(), self.tx.clone(), self.answer_prompt.clone(), self.gate.clone(), self.stretch);
        self.runtime.spawn(async move {
            tokio::time::sleep(delay).await;
            if gate.stretch() != stretch {
                return; // paused meanwhile, so it isn't sent any more
            }
            let reply = model.ask_fast(system, user, 120).await;
            let _ = tx.send(Event::Drafted { id, reply });
        });
    }

    /// Shows the draft once it is ready and they have really stopped talking.
    fn present(&mut self) {
        let (quiet, still) = waits(&self.text);
        let paused = self.quiet >= quiet || self.still >= still;
        let Some(d) = self.draft.as_mut().filter(|d| !d.shown && d.reply.is_some() && (d.forced || paused && d.said == self.text)) else { return };
        d.shown = true;
        let (id, turn, said, reply) = (d.id, d.turn, d.said.clone(), d.reply.clone().unwrap());
        self.waiting = None; // this one is newer
        self.show_reply(id, turn, &said, reply);
    }

    fn show_reply(&mut self, id: u64, turn: u32, said: &str, reply: Result<String, String>) {
        let reply = match reply {
            Ok(r) => self.sheet.read_for(said, self.asked.iter().rev().find(|a| a.turn != turn).map_or("", |a| &a.said), &r),
            Err(e) if e == NO_CONNECTION => {
                if said.contains('?') {
                    self.now.unanswered(turn, said);
                }
                self.put(Screen::Other, json!({ "state": "offline" }));
                return self.again(said);
            }
            Err(e) => return self.put(Screen::Other, json!({ "state": "problem", "line": e })),
        };
        match reply {
            Reply::Skip => {
                self.now.nothing(turn, said);
                if self.screen == Screen::Ask {
                    self.rest();
                }
            }
            Reply::None { line } => {
                self.now.shown(turn, said, vec![calls::Shown { line: line.clone(), source: None }]);
                self.remember(turn, said, UNKNOWN);
                self.put(Screen::Other, json!({ "state": "unknown", "line": line }));
            }
            Reply::Answer { id: fact, line, source, mut also, .. } => {
                self.wants_more = false;
                self.remember(turn, said, &format!("{fact}{}", also.as_ref().map_or(String::new(), |a| format!(", {}", a.id))));
                let mut seen: Vec<String> = fact.split('&').map(str::to_string).chain(also.iter().map(|a| a.id.clone())).collect();
                // The same line for a new question: the next fact on the subject comes with it.
                if let Some(a) = self.answer.as_ref().filter(|a| a.line == line && a.turn != turn) {
                    seen.extend(a.seen.iter().cloned());
                    also = also.or_else(|| next(&a.points, &seen));
                    seen.extend(also.iter().map(|a| a.id.clone()));
                }
                let shown = |line: &str, source: &str| calls::Shown { line: line.into(), source: Some(source.to_string()).filter(|s| !s.is_empty()) };
                self.now.shown(turn, said, std::iter::once(shown(&line, &source)).chain(also.iter().map(|a| shown(&a.line, &a.source))).collect());
                let answer = Answer { id, line, source, also, points: vec![], at: 0, turn, seen };
                self.put(Screen::Answer, with_also(json!({ "state": "answer", "line": answer.line, "source": answer.source }), &answer.also));
                self.answer = Some(answer);
                let (model, tx, system, gate, stretch) = (self.model.clone(), self.tx.clone(), self.longer_prompt.clone(), self.gate.clone(), self.stretch);
                let user = match self.asked.iter().rev().find(|a| a.turn != turn && a.said != said) {
                    Some(a) => format!("Asked before: {}\nThey asked: {said}", a.said),
                    None => format!("They asked: {said}"),
                };
                self.runtime.spawn(async move {
                    if gate.stretch() != stretch {
                        return;
                    }
                    let reply = model.ask(&system, &user, 300).await;
                    let _ = tx.send(Event::Longer { id, reply });
                });
            }
        }
    }

    /// A question that goes on ("... and how long does it last?") takes the place of its first half.
    fn remember(&mut self, turn: u32, said: &str, facts: &str) {
        const MOST: usize = 3;
        self.later = self.later.rsplit_once(said).map(|(_, after)| after.trim().to_string()).unwrap_or_default(); // a late reply: something may have been said meanwhile
        self.asked.retain(|a| a.turn != turn);
        self.asked.push(Asked { turn, said: tail(said, 160), facts: facts.into() });
        if self.asked.len() > MOST {
            self.asked.remove(0);
        }
    }

    /// Asks the same question again in a moment, unless a newer one comes first.
    fn again(&mut self, said: &str) {
        self.tries += 1;
        if self.tries > TRIES {
            return;
        }
        let newer = self.draft.take();
        self.ask_in(Duration::from_secs(2), said.to_string(), false);
        self.waiting = std::mem::replace(&mut self.draft, newer);
    }

    fn show_points(&mut self) {
        let Some(a) = &self.answer else { return };
        let points: Vec<Value> = a.points.iter().map(|p| json!({ "text": p.text, "source": p.source })).collect();
        let at = a.at;
        self.put(Screen::More, json!({ "state": "more", "points": points, "at": at }));
    }

    fn more(&mut self) {
        match self.screen {
            Screen::More => {
                if let Some(a) = &mut self.answer {
                    a.at = (a.at + 1).min(a.points.len().saturating_sub(1));
                }
                self.show_points();
            }
            Screen::Answer if self.answer.as_ref().is_some_and(|a| !a.points.is_empty()) => self.show_points(),
            Screen::Answer => self.wants_more = true,
            _ => {
                let said = if self.text.is_empty() { self.before.clone() } else { self.text.clone() };
                if !said.is_empty() {
                    self.put(Screen::Ask, json!({ "state": "ask", "question": last_question(&said) }));
                    self.ask(said, true);
                }
            }
        }
    }

    /// The note covers what is up only for a moment, and nothing else changes: the view keeps its time, and a newer one takes over at once.
    fn copy(&mut self, write: fn(&str) -> bool) {
        let text = plain(&self.view).or_else(|| self.answer.as_ref().map(|a| with_source(&a.line, &a.source)));
        let line = text.map_or("Nothing to copy yet", |text| if write(&text) { "Copied" } else { "Couldn’t copy" });
        self.copied = Some(Instant::now());
        (self.show)(json!({ "state": "copied", "line": line }));
    }

    fn back(&mut self) {
        let Some(a) = &self.answer else { return };
        let (line, next) = match a.points.get(a.at) {
            Some(p) if a.at > 0 => (p.text.clone(), a.points.get(a.at + 1)),
            _ if a.also.is_some() => {
                // Two lines are enough to find the way back.
                let view = with_also(json!({ "state": "lost", "line": a.line, "next": null, "source": a.source }), &a.also);
                return self.put(Screen::Other, view);
            }
            // Not a figure that the line already has, as after "from $2.6 million to $4.2 million".
            _ => (a.line.clone(), a.points.iter().skip(1).find(|p| !a.seen.contains(&p.id))),
        };
        let view = json!({ "state": "lost", "line": line, "next": next.map(|p| &p.text), "source": a.source });
        self.put(Screen::Other, view);
    }
}

/// The sentence and where it is from, in one line, so it can be pasted anywhere. None for a view that holds no answer.
fn plain(view: &Value) -> Option<String> {
    let of = match view["state"].as_str()? {
        "answer" | "unknown" | "lost" => view,
        "more" => &view["points"][view["at"].as_u64()? as usize],
        _ => return None,
    };
    let say = |v: &Value| Some(with_source(v["line"].as_str().or(v["text"].as_str())?, v["source"].as_str().unwrap_or_default()));
    let first = say(of)?;
    Some(say(&of["also"]).map_or(first.clone(), |second| format!("{first} {second}"))) // two questions in one have two answers
}

fn with_source(line: &str, source: &str) -> String {
    if source.is_empty() { line.into() } else { format!("{line} ({source})") }
}

/// Which note about the time is due after so many seconds, and up to where they are done then. Each comes once, and not long after its moment.
fn time_note(gone: u64, planned: u32, done: u64) -> Option<(u32, u64)> {
    let end = u64::from(planned) * 60;
    let at = [(end.saturating_sub(SOON), 5), (end, 0)];
    at.into_iter().filter(|_| end > SOON).find(|(at, _)| gone >= *at && gone < at + LATE && done < *at).map(|(at, left)| (left, at))
}

/// How a panel that came back says why. Never over something that is showing, and not late.
fn says(screen: Screen, ago: Duration, say: &str) -> Option<Screen> {
    (screen == Screen::Rest && ago < BRIEF).then_some(if say == "paused" { Screen::Note } else { Screen::Brief })
}

/// Standards with their number in words, as the speech model writes them. "The twenty seven thousand and one" is 27001, and the model doesn't see that without "ISO".
fn standards(said: &str) -> String {
    const NAMES: [(&str, &[&str]); 3] = [
        ("27001", &["twenty seven thousand and one", "twenty seven thousand one", "twenty seven double oh one", "twenty seven oh oh one", "two seven zero zero one", "two seven oh oh one"]),
        ("14001", &["fourteen thousand and one", "fourteen thousand one", "fourteen double oh one", "fourteen oh oh one"]),
        ("9001", &["nine thousand and one", "nine thousand one"]),
    ];
    let mut said = said.to_string();
    for (name, spoken) in NAMES {
        for s in spoken {
            // Only ASCII letters change, so the places stay the same.
            let low = said.to_ascii_lowercase().replace('-', " ");
            let whole = |from: usize| {
                let (front, behind) = (&low[..from], low[from + s.len()..].trim_start());
                !front.ends_with(char::is_alphanumeric) && !low[from + s.len()..].starts_with(char::is_alphanumeric) && !["ty ", "hundred ", "hundred and "].iter().any(|w| front.ends_with(w)) && !["hundred", "thousand", "point"].iter().any(|w| behind.starts_with(w))
            };
            if let Some(from) = low.find(s).filter(|f| whole(*f)) {
                said.replace_range(from..from + s.len(), name);
            }
        }
    }
    said
}

/// What the model is told.
pub fn question(before: &str, said: &str) -> String {
    let said = standards(said);
    if before.is_empty() { format!("They said: {said}") } else { format!("Already answered: {before}\nThey said: {said}") }
}

/// The last questions with their facts, and what they have said since. Empty at the start of a call.
fn earlier(asked: &[Asked], since: &str) -> String {
    let list: Vec<String> = asked.iter().map(|a| format!("\"{}\" ({})", a.said, a.facts)).collect();
    match (list.is_empty(), since.is_empty()) {
        (true, true) => String::new(),
        (true, false) => format!("nothing yet. Before this they only said: {since}"),
        (false, _) => {
            let since = if since.is_empty() { String::new() } else { format!(" Since then they only said: {since}") };
            format!("{}.{since} (Only to work out what they mean by words such as \"it\" or \"the year before\". A question about one of these answers is a question too: NONE if its fact doesn't say.)", list.join(" "))
        }
    }
}

/// The message for a line of a question set: "[arr] What's your revenue? >> Okay. >> And the year before?" is a question that got an answer
/// from this fact, a remark, and what they say now. "[-]" had no answer in the files.
pub fn read_asked(sheet: &Sheet, line: &str, reply: &str) -> Reply {
    let (before, said) = line.rsplit_once(" >> ").unwrap_or(("", line));
    let last = before.split(" >> ").flat_map(|p| p.split('[')).filter_map(|p| p.split_once(']')).last().map_or("", |(_, q)| q.trim());
    sheet.read_for(said, last, reply)
}

pub fn as_asked(line: &str) -> String {
    let (before, said) = line.rsplit_once(" >> ").unwrap_or(("", line));
    let (mut asked, mut later): (Vec<Asked>, Vec<&str>) = (vec![], vec![]);
    for part in before.split(" >> ").filter(|p| !p.is_empty()) {
        if !part.starts_with('[') {
            later.push(part);
        }
        for (ids, q) in part.split('[').filter_map(|p| p.split_once(']')) {
            asked.push(Asked { turn: 0, said: q.trim().into(), facts: if ids == "-" { UNKNOWN } else { ids }.into() });
            later.clear();
        }
    }
    question(&earlier(&asked, &later.join(" ")), said)
}

/// Whether a reply is the one that a question set wants. "cash/burn" is one of two facts, "=461k" has to be in the sentence,
/// and what stands behind " !" may not be: "nrr !118% more" is the right fact, but the sentence would be false.
pub fn as_wanted(want: &str, got: &str, line: &str, fact: &str) -> bool {
    let mut parts = want.split(" !");
    let wanted = parts.next().unwrap_or("").split('/').map(str::trim).any(|x| x == got || fact.contains(x) || x.strip_prefix('=').is_some_and(|x| line.contains(x)));
    wanted && parts.all(|x| !line.contains(x.trim()))
}

/// How long it has to be quiet, or without a new word, before an answer may appear. After a question mark they have asked.
/// Anything else can be what comes before the question: "We run forty sites." Half a sentence has no mark at all.
fn waits(text: &str) -> (f32, f32) {
    if text.ends_with('?') { (HOLD, STILL) } else { (OVER, STILL + OVER - HOLD) }
}

fn with_also(mut view: Value, also: &Option<Also>) -> Value {
    if let Some(a) = also {
        view["also"] = json!({ "line": a.line, "source": a.source });
    }
    view
}

/// The first point about a fact that wasn't shown yet.
fn next(points: &[Point], seen: &[String]) -> Option<Also> {
    points.iter().find(|p| !seen.contains(&p.id)).map(|p| Also { id: p.id.clone(), line: p.text.clone(), source: p.source.clone() })
}

/// The last sentence, which is the question when several were said in a row.
fn last_question(text: &str) -> &str {
    let body = text.trim_end_matches(['?', '.', '!', ' ']);
    let from = body.rfind(['?', '.', '!']).filter(|&i| body[i + 1..].starts_with(' ')).map_or(0, |i| i + 1);
    text[from..].trim()
}

fn tail(text: &str, most: usize) -> String {
    let skip = text.chars().count().saturating_sub(most);
    let cut: String = text.chars().skip(skip).collect();
    if skip == 0 { cut } else { cut.split_once(' ').map_or(cut.clone(), |(_, rest)| rest.to_string()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Hears the same question in everything, and can press Pause itself while it listens.
    struct Fake {
        heard: Arc<std::sync::atomic::AtomicUsize>,
        pause_at: usize,
        gate: Arc<Gate>,
        views: Arc<std::sync::Mutex<Vec<String>>>,
    }

    impl Ears for Fake {
        fn hear(&mut self, _: &[f32]) -> String {
            if self.heard.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1 == self.pause_at {
                self.gate.set(Now::Paused);
                self.views.lock().unwrap().push("click".into());
            }
            "How long is your runway?".into()
        }

        fn reset(&mut self) {}
    }

    #[test]
    fn a_standard_said_in_words_gets_its_number() {
        for (said, want) in [
            ("and the twenty seven thousand and one, do you have that one yet", "and the 27001, do you have that one yet"),
            ("Are you ISO twenty-seven thousand and one certified?", "Are you ISO 27001 certified?"),
            ("Nine thousand and one?", "9001?"),
            ("We’d want fourteen thousand and one.", "We’d want 14001."),
            // Amounts stay as they are.
            ("twenty seven thousand one hundred boxes", "twenty seven thousand one hundred boxes"),
            ("one hundred and nine thousand and one", "one hundred and nine thousand and one"),
            ("twenty nine thousand and one", "twenty nine thousand and one"),
            ("nine thousand and ones", "nine thousand and ones"),
            ("What do twenty seven thousand cost?", "What do twenty seven thousand cost?"),
        ] {
            assert_eq!(standards(said), want);
        }
    }

    #[test]
    fn the_notes_about_the_time_come_once_and_not_late() {
        assert_eq!(time_note(24 * 60 + 59, 30, 0), None);
        assert_eq!(time_note(25 * 60, 30, 0), Some((5, 25 * 60)));
        assert_eq!(time_note(25 * 60 + 5, 30, 25 * 60), None); // it was there
        assert_eq!(time_note(26 * 60, 30, 0), None); // the panel wasn't free for a minute
        assert_eq!(time_note(30 * 60 + 40, 30, 25 * 60), Some((0, 30 * 60)));
        assert_eq!(time_note(30 * 60 + 41, 30, 30 * 60), None);
        assert_eq!([0, 300, 3600].map(|t| time_note(t, 0, 0)), [None; 3]); // no end
    }

    #[test]
    fn an_answer_waits_longer_when_nothing_was_asked_yet() {
        assert_eq!(waits("How long is your runway?"), (HOLD, STILL));
        for text in ["We run forty sites.", "Before we sign,", "How long is your", "Great!"] {
            assert!(waits(text).0 >= OVER && waits(text).1 > STILL + 0.5, "{text}");
        }
    }

    /// Answers two questions as if the model had replied, and hands back the views.
    #[test]
    fn the_same_question_again_brings_the_next_fact() {
        let runtime = tokio::runtime::Builder::new_current_thread().build().unwrap();
        let gate = Arc::new(Gate::new());
        let begun = gate.set(Now::On);
        let fact = |id: &str, says: &str| crate::facts::Fact { id: id.into(), says: says.into(), quote: says.into(), file: "deck.md".into(), place: String::new(), asked: None };
        let sheet = Sheet::new(vec![fact("burn", "Burn is $185,000 a month."), fact("runway", "Runway is 21 months."), fact("cash", "Cash is $3.9 million.")]);
        let views = std::cell::RefCell::new(vec![]);
        let ears = Fake { heard: Arc::default(), pause_at: 0, gate: gate.clone(), views: Arc::default() };
        let mut live = Live::new(sheet, Model::new("made-up".into()).unwrap(), ears, (gate.clone(), begun), Arc::default(), Arc::default(), runtime.handle().clone(), mpsc::channel().0, |v| views.borrow_mut().push(v));
        let burn = || Ok("burn\nWe burn {burn.1} a month.".to_string());
        let points = || Ok("burn | {burn.1} a month\nrunway | {runway.1} months left\ncash | {cash.1} in cash".to_string());
        live.show_reply(1, 0, "What do you burn?", burn());
        live.take(Event::Longer { id: 1, reply: points() });
        live.show_reply(2, 0, "What do you burn? Roughly?", burn()); // they only went on talking
        live.take(Event::Longer { id: 2, reply: points() });
        for id in 3..6 {
            live.turn += 1;
            live.show_reply(id, live.turn, "What do you burn?", burn());
            live.take(Event::Longer { id, reply: points() });
        }
        live.back();
        drop(live);
        let also: Vec<_> = views.borrow().iter().map(|v| v["also"]["line"].as_str().unwrap_or("").to_string()).collect();
        assert_eq!(also, ["", "", "21 months left", "$3.9 million in cash", "", ""]);
        assert!(views.borrow().iter().all(|v| v["line"] == "We burn $185,000 a month."));
        // Copying takes both lines, each with its source.
        assert_eq!(plain(&views.borrow()[2]).unwrap(), "We burn $185,000 a month. (deck) 21 months left (deck)");
    }

    #[test]
    fn a_question_set_can_forbid_a_sentence() {
        let nrr = "Net revenue retention is 118%.";
        // Without " !" a line is marked as it always was.
        let before = |want: &str, got: &str, line: &str, fact: &str| want.split('/').any(|x| x == got || fact.contains(x) || x.strip_prefix('=').is_some_and(|x| line.contains(x)));
        for want in ["nrr", "arr", "arr/nrr", "118%", "arr/118%", "=118%", "=3.9", "arr/=118%", "NONE", "SKIP", "arr+nrr", "arr&nrr/nrr", "30 minutes"] {
            for (got, line, fact) in [("nrr", nrr, nrr), ("nrr", "It is 118%!", nrr), ("arr", "It's $3.9 million.", "Cash is $3.9 million."), ("NONE", "I'll check that.", ""), ("SKIP", "", ""), ("arr+nrr", "A. + B.", "A"), ("arr&nrr", "From 1 to 2.", "A B")] {
                assert_eq!(as_wanted(want, got, line, fact), before(want, got, line, fact), "{want} {got}");
            }
        }
        assert!(as_wanted("nrr", "nrr", "Existing customers spend 118% more.", nrr) && as_wanted("arr/118%", "nrr", nrr, nrr) && as_wanted("=118%", "x", nrr, ""));
        assert!(!as_wanted("nrr !118% more !by 118%", "nrr", "Existing customers spend 118% more.", nrr) && as_wanted("nrr !118% more !by 118%", "nrr", nrr, nrr));
        assert!(!as_wanted("arr !118% more", "nrr", "It is 118%.", ""));
    }

    #[test]
    fn a_question_set_can_hold_a_conversation() {
        assert_eq!(as_asked("What's your revenue?"), question("", "What's your revenue?"));
        assert_eq!(as_asked("We run forty sites. >> What's your revenue?"), question(&earlier(&[], "We run forty sites."), "What's your revenue?"));
        let asked = [("arr", "What's your revenue?"), (UNKNOWN, "Who sits on your board?")].map(|(facts, said)| Asked { turn: 0, said: said.into(), facts: facts.into() });
        assert_eq!(as_asked("[arr] What's your revenue? [-] Who sits on your board? >> Right. >> Okay. >> And the year before?"), question(&earlier(&asked, "Right. Okay."), "And the year before?"));
    }

    #[test]
    fn where_was_i_offers_nothing_that_is_in_the_line() {
        let runtime = tokio::runtime::Builder::new_current_thread().build().unwrap();
        let gate = Arc::new(Gate::new());
        let begun = gate.set(Now::On);
        let fact = |id: &str, says: &str| crate::facts::Fact { id: id.into(), says: says.into(), quote: says.into(), file: "deck.md".into(), place: String::new(), asked: None };
        let sheet = Sheet::new(vec![fact("arr_2025", "Recurring revenue was $2.6 million in 2025."), fact("arr_2026", "Recurring revenue was $4.2 million in 2026."), fact("nrr", "Retention is 118%.")]);
        let views = std::cell::RefCell::new(vec![]);
        let ears = Fake { heard: Arc::default(), pause_at: 0, gate: gate.clone(), views: Arc::default() };
        let mut live = Live::new(sheet, Model::new("made-up".into()).unwrap(), ears, (gate.clone(), begun), Arc::default(), Arc::default(), runtime.handle().clone(), mpsc::channel().0, |v| views.borrow_mut().push(v));
        live.show_reply(1, 0, "How has revenue grown?", Ok("arr_2025&arr_2026\nRevenue went from {arr_2025.1} to {arr_2026.1}.".into()));
        live.take(Event::Longer { id: 1, reply: Ok("arr_2025 | {arr_2025.1} in 2025\narr_2026 | {arr_2026.1} in 2026\nnrr | Retention is {nrr.1}".into()) });
        live.back();
        drop(live);
        let last = views.borrow().last().unwrap().clone();
        assert_eq!((last["state"].as_str().unwrap(), last["next"].as_str().unwrap()), ("lost", "Retention is 118%"), "{last}");
    }

    #[test]
    fn a_remark_doesnt_wipe_what_they_asked() {
        let runtime = tokio::runtime::Builder::new_current_thread().build().unwrap();
        let gate = Arc::new(Gate::new());
        let begun = gate.set(Now::On);
        let fact = |id: &str, says: &str| crate::facts::Fact { id: id.into(), says: says.into(), quote: says.into(), file: "deck.md".into(), place: String::new(), asked: None };
        let ears = Fake { heard: Arc::default(), pause_at: 0, gate: gate.clone(), views: Arc::default() };
        let mut live = Live::new(Sheet::new(vec![fact("arr", "Revenue is $4.2 million."), fact("burn", "Burn is $185,000.")]), Model::new("made-up".into()).unwrap(), ears, (gate.clone(), begun), Arc::default(), Arc::default(), runtime.handle().clone(), mpsc::channel().0, |_| {});
        let told = |l: &Live<_, Fake>| earlier(&l.asked, &l.later).split(" (Only").next().unwrap().to_string();
        assert_eq!(told(&live), "");
        live.text = "We run forty sites.".into();
        live.end();
        assert_eq!(told(&live), "nothing yet. Before this they only said: We run forty sites.");
        live.text = "What's your revenue?".into();
        live.show_reply(1, live.turn, "What's your revenue?", Ok("arr\nIt's {arr.1}.".into()));
        live.end();
        assert_eq!(told(&live), "\"What's your revenue?\" (arr).");
        live.text = "Right, okay.".into();
        live.end();
        assert_eq!(told(&live), "\"What's your revenue?\" (arr). Since then they only said: Right, okay.");
        // The reply comes when they are already saying something else.
        live.text = "And what do you burn?".into();
        live.end();
        live.text = "Hm.".into();
        live.end();
        live.show_reply(2, live.turn - 2, "And what do you burn?", Ok("burn\nIt's {burn.1}.".into()));
        assert_eq!(told(&live), "\"What's your revenue?\" (arr) \"And what do you burn?\" (burn). Since then they only said: Hm.");
        live.show_reply(3, 7, "Who sits on your board?", Ok("NONE\nI'll check that.".into()));
        live.show_reply(4, 8, "How long does it last?", Ok("arr\nIt's {arr.1}.".into()));
        live.show_reply(5, 8, "How long does it last, and what do you burn?", Ok("burn\nIt's {burn.1}.".into())); // they went on
        assert_eq!(told(&live), "\"And what do you burn?\" (burn) \"Who sits on your board?\" (not in the facts) \"How long does it last, and what do you burn?\" (burn).");
        live.forget();
        assert_eq!(told(&live), "");
    }

    /// Runs a call on what is in the queue, then leaves it. Returns how often something was heard, the views, and how many questions were made.
    /// The runtime runs only after a pause, for the moment that a question needs to notice it. So nothing is really sent.
    fn call(gate: &Arc<Gate>, begun: u32, pause_at: usize, queue: Vec<Event>) -> (usize, Vec<String>, usize) {
        call_with(gate, begun, pause_at, queue, vec![], Arc::default(), || std::thread::sleep(Duration::from_millis(500)))
    }

    /// The same, and does something else meanwhile. It is over when that is.
    fn call_with(gate: &Arc<Gate>, begun: u32, pause_at: usize, queue: Vec<Event>, soon: Vec<Soon>, hearing: Arc<Hearing>, meanwhile: impl FnOnce() + Send + 'static) -> (usize, Vec<String>, usize) {
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let (heard, views) = (Arc::default(), Arc::<std::sync::Mutex<Vec<String>>>::default());
        let (tx, rx) = mpsc::channel();
        queue.into_iter().for_each(|e| tx.send(e).unwrap());
        let (end, wake) = (gate.clone(), tx.clone());
        let leave = std::thread::spawn(move || {
            meanwhile();
            end.set(Now::Off);
            let _ = wake.send(Event::Turned);
        });
        let ears = Fake { heard: Arc::clone(&heard), pause_at, gate: gate.clone(), views: views.clone() };
        let live = Live::new(Sheet::new(vec![]), Model::new("made-up".into()).unwrap(), ears, (gate.clone(), begun), hearing, Arc::default(), runtime.handle().clone(), tx, |v| views.lock().unwrap().push(format!("{} {}", v["state"].as_str().unwrap(), v["app"].as_str().unwrap_or_default()).trim().to_string()));
        let (ask, asked) = mpsc::channel();
        soon.into_iter().for_each(|s| ask.send(s).unwrap());
        assert!(live.run(&rx, &asked).is_some());
        leave.join().unwrap();
        if pause_at > 0 {
            runtime.block_on(async { tokio::time::sleep(Duration::from_millis(30)).await });
        }
        (heard.load(std::sync::atomic::Ordering::Relaxed), views.lock().unwrap().clone(), runtime.metrics().num_alive_tasks())
    }

    fn pile(stretch: u32) -> Vec<Event> {
        (0..200).map(|_| Event::Sound(stretch, vec![0.0; 1280])).collect()
    }

    #[test]
    fn a_call_that_cannot_be_heard_is_said_once_and_until_it_is_over() {
        let wait = || std::thread::sleep(Duration::from_millis(500)); // the loop looks every 200 ms
        let (gate, hearing) = (Arc::new(Gate::new()), Arc::new(Hearing::default()));
        let seen = |queue: Vec<Event>, meanwhile: Box<dyn FnOnce() + Send>| call_with(&gate, gate.set(Now::On), 0, queue, vec![], hearing.clone(), meanwhile).1;

        // At rest: at once, only once however often it is reported, and gone as soon as the app is back.
        let h = hearing.clone();
        assert_eq!(seen(vec![], Box::new(move || { (0..5).for_each(|_| { h.lost(Some("Zoom".into())); wait() }); h.found(); wait() })), ["nosound Zoom", "rest"]);
        // Something else is showing: it stays, also when the app comes back.
        let h = hearing.clone();
        assert_eq!(seen(vec![Event::Keys], Box::new(move || { wait(); h.lost(Some("Zoom".into())); wait(); h.found(); wait() })), ["keys"]);
        // Paused wins, and afterwards it is still true.
        let (h, g) = (hearing.clone(), gate.clone());
        assert_eq!(seen(vec![], Box::new(move || { g.set(Now::Paused); wait(); h.lost(Some("Zoom".into())); wait(); g.set(Now::On); wait() })), ["paused", "nosound Zoom"]);
    }

    #[test]
    fn a_pause_throws_away_the_sound_that_has_piled_up() {
        let gate = Arc::new(Gate::new());
        let begun = gate.set(Now::On);
        let (heard, views, asked) = call(&gate, begun, 0, pile(begun));
        assert!(heard == 200 && asked > 0 && views[0] == "ask", "{heard} {asked} {views:?}"); // without a pause all of it counts

        // Paused before any of it was worked through. The answer shortcut finds nothing to ask either.
        let begun = gate.set(Now::On);
        gate.set(Now::Paused);
        let mut queue = pile(begun);
        queue.extend([Event::Turned, Event::More]);
        assert_eq!(call(&gate, begun, 0, queue), (0, vec!["paused".to_string()], 0));

        // Paused while a piece of it is being worked through, also the one that completes a question. At 100 whole questions are over.
        // Then the answer shortcut, which must not ask one of them again.
        for at in [1, 2, 3, 4, 5, 6, 100] {
            let begun = gate.set(Now::On);
            let mut queue = pile(begun);
            queue.push(Event::More);
            let (heard, views, asked) = call(&gate, begun, at, queue);
            let after: Vec<_> = views.iter().skip_while(|v| *v != "click").skip(1).collect();
            assert!(heard == at && after == ["paused"] && asked == 0, "at {at}: {heard} {views:?} {asked}");
        }
    }

    #[test]
    fn after_a_pause_only_new_sound_is_heard() {
        let gate = Arc::new(Gate::new());
        let begun = gate.set(Now::On);
        let mut queue = pile(begun);
        gate.set(Now::Paused);
        let again = gate.set(Now::On);
        queue.extend([Event::Turned, Event::Turned]);
        queue.extend((0..5).map(|_| Event::Sound(again, vec![0.0; 1280])));
        let (heard, views, _) = call(&gate, begun, 0, queue);
        assert_eq!((heard, views[0].as_str()), (5, "on")); // and it says that it listens again
    }

    #[test]
    fn what_is_up_is_copied_with_its_source() {
        let text = |view| plain(&view);
        assert_eq!(text(json!({ "state": "answer", "line": "Runway is 21 months.", "source": "deck" })).unwrap(), "Runway is 21 months. (deck)");
        assert_eq!(text(json!({ "state": "unknown", "line": "I'll check that." })).unwrap(), "I'll check that.");
        assert_eq!(text(json!({ "state": "lost", "line": "Burn is flat.", "next": "Later.", "source": "deck" })).unwrap(), "Burn is flat. (deck)");
        let points = json!([{ "text": "One.", "source": "deck" }, { "text": "Two.", "source": "plan" }]);
        assert_eq!(text(json!({ "state": "more", "points": points, "at": 1 })).unwrap(), "Two. (plan)");
        assert_eq!(text(json!({ "state": "more", "points": [], "at": 0 })), None);
        let two = json!({ "state": "answer", "line": "One.", "source": "deck", "also": { "line": "Two.", "source": "plan" } });
        assert_eq!(text(two).unwrap(), "One. (deck) Two. (plan)");
        // Never what the other side said, and no notes of Cue's own.
        for view in [json!({ "state": "ask", "question": "How long?" }), json!({ "state": "rest" }), json!({ "state": "problem", "line": "No credit left" })] {
            assert_eq!(text(view), None);
        }
    }

    #[test]
    fn a_note_about_copying_changes_nothing_else() {
        let gate = Arc::new(Gate::new());
        let begun = gate.set(Now::On);
        let old = Instant::now().checked_sub(BRIEF).unwrap();
        let nothing = || vec![Soon::Copy(Instant::now(), |_| panic!("there is nothing yet")), Soon::Copy(old, |_| panic!("too late"))];
        let wait = || std::thread::sleep(Duration::from_millis(500));
        assert_eq!(call_with(&gate, begun, 0, vec![], nothing(), Arc::default(), wait).1, ["copied"]);
        // It doesn't wait behind sound that has piled up, and a newer view takes over at once.
        let begun = gate.set(Now::On);
        let views = call_with(&gate, begun, 0, pile(begun), nothing(), Arc::default(), wait).1;
        assert_eq!(views[..2], ["copied", "ask"], "{views:?}");
    }

    #[test]
    fn a_panel_that_comes_back_covers_nothing() {
        let now = Duration::ZERO;
        assert_eq!((says(Screen::Rest, now, "open"), says(Screen::Rest, now, "on")), (Some(Screen::Brief), Some(Screen::Brief)));
        assert_eq!(says(Screen::Rest, now, "paused"), Some(Screen::Note));
        for showing in [Screen::Ask, Screen::Answer, Screen::More, Screen::Note, Screen::Brief, Screen::Other] {
            assert_eq!((says(showing, now, "open"), says(showing, now, "paused")), (None, None));
        }
        assert_eq!(says(Screen::Rest, BRIEF, "open"), None);
    }

    #[test]
    fn the_last_question_is_picked_out() {
        assert_eq!(last_question("We like it. How long is your runway?"), "How long is your runway?");
        assert_eq!(last_question("Is it 99.9% or less?"), "Is it 99.9% or less?");
        assert_eq!(last_question("no marks at all"), "no marks at all");
    }

    #[test]
    fn the_tail_starts_at_a_word() {
        assert_eq!(tail("one two three", 7), "three");
        assert_eq!(tail("short", 300), "short");
    }
}
