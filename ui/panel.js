// Puts one view on the panel. How it looks is up to the look: a class on #panel, one CSS file and one
// JS file in looks/. To change the look, change those three names here and in panel.html.
//
// { state: "rest" }
// { state: "ask",     question }                          heard, answer on its way
// { state: "answer",  line, detail, source, also, said }  said: how many words were already spoken
//                                                         also: { line, source }, the second answer if two things were asked
// { state: "more",    points: [{ text, source }], at }    the longer answer
// { state: "figure",  figure, line, source }
// { state: "unknown", line }                              not in the files
// { state: "offline" }                                    the answer could not be fetched
// { state: "problem", line }                              the key was refused, no credit
// { state: "nosound", app }                               app: the chosen app, if it has closed
// { state: "lost",    line, next, also }                  where you were
// { state: "paused" }
// { state: "open" }                                       Cue was started a second time
// { state: "on" }                                         Cue is back and listens
// { state: "copied",  line }                              "Copied", or why not
// { state: "key",     problem, busy }                     asks for the DeepInfra key
// { state: "files",   files: [{ name, facts, dropped, cut, charts, problem }], comparing, failed, taken, app, conflict: { question, options: [{ id, value, source }], both, at, of } }
//                                                         failed: true if comparing them failed, or a text that says why.
//                                                         dropped: how many facts were left out because Cue didn't find them in the file again. Only if clearly more than usual
//                                                         cut: true if the file was too long to be read to its end
//                                                         charts: how many charts in it weren't read, or only partly
//                                                         both: true if they may all be right. That button sends "pick" without an id
//                                                         at, of: which question this is, from 1, and how many there are
//                                                         taken: shortcuts that another app has, such as ["Ctrl Alt Enter"]
//                                                         app: the only one Cue listens to. null: everything. Left out: this Windows has no choice
// { state: "facts",   file, facts: [{ says, place }], dropped, cut, charts }    what Cue knows from one file, in the file's order. place: "page 4", or empty
// { state: "listen",  apps: [{ id, name, state }], chosen }  the list to choose from. state: "playing", "quiet" or "closed".
//                                                         chosen: an id, or null for everything
// { state: "keys",    keys: [{ does, keys, taken }] }     shortcuts. taken: true if another app has it
//
// New, some of it for later versions. A field that is left out leaves its row out, so each version can bring its own part.
// files, new:  call: { app, screen, minutes, record }     how this call is set, one line with "Change". It replaces "app", with the same meaning.
//                                                         screen: a name, or "Follow me". Left out: there is only one screen
//                                                         minutes: 0 for no end, 30, 45 or 60. record: true or false
//              open: { id, begun }                        a call that Cue can go on with: after a restart, and for 10 minutes after End the call
// { state: "call",    app, screen, minutes, record, trouble }  the page "This call", the same four fields.
//                                                         trouble: null, "nomic" (there is none), "blocked" (Windows doesn't allow it) "disk" (under 2 GB free) or "nomp3" (a Windows without the encoder). With the last two record is false
// { state: "screens", screens: [{ id, name, main, size, gone }], chosen }  from left to right. name: different for each one, the app numbers equal ones.
//                                                         size: "1920 × 1080". gone: it was chosen and isn't connected. Before any choice the main screen is the chosen one. chosen: an id, or "follow". The page adds Follow me if there are two or more
// { state: "time",    left, of }                          left: 5, or 0 for "30 minutes are over". of: the planned minutes
//                                                         stopped: in sound, if the recording ended before the call: "disk" (nearly full) or "lost" (couldn't be written). bytes: 0 if nothing was saved
// { state: "record",  what }                              one line: "on", "alone" (on, without the microphone), "off", "disk" (stopped, the disk is nearly full) or "lost" (stopped, it couldn't be written)
// { state: "sample" }                                     "This is the size", for 3 seconds after a choice in the menu, only if nothing is on the panel
// { state: "notes",   id, begun, minutes, from, silent, asked, check, sound, past }
//                                                         begun: local time as "2026-12-26 14:02", everywhere. The page writes "Today, 14:02"
//                                                         from: "14:31" if Cue was restarted after a crash, the notes begin there. silent: true if nothing was heard
//                                                         asked, check: [{ at, text, quote, shown, source }]. at: "14:05". quote: all that was heard. shown: what the panel said
//                                                         sound: null, or { bytes, days, keep }, days: until it is deleted. past: true if it was opened from Past calls
// { state: "likely",  who, busy, problem, gaps, shown, filled, unfit }  questions they could ask, before a call. gaps: [{ question }], shown: [{ question, line, source }], both missing before the first press
//                                                         filled: questions that have the person's own sentence now. unfit: { question, text, problem } a sentence that can't be used
//                                                         "files" with likely: true has the way in. "facts" with own: true is the file with these sentences: each fact has an id and can be removed
// { state: "past",    calls: [{ id, begun, minutes, size, recorded, keep, notes }] }  the newest first. size: in bytes, all of it. notes: false if there are none
//
// Buttons, new: "call" (open This call), "screens" (open that list), "screen" (an id, or "follow"), "length" ("0", "30", "45", "60"), "record" ("on", "off"),
// "goon" (with the id), "past" (open Past calls), "notes" (an id, open its notes), "copy", "play", "keep", "delete" (each with an id), "done" (from the notes to the files).
// "likely" (open it), "guess" (with who it is with, or empty), "fill" (the question, a line break, the sentence), "drop" (the id of a sentence of one's own).
// "delete" comes after the second press only, the page asks for that itself. "back" goes to where the list or page was opened from.
// Any view can have moved, if the panel comes from another screen with it: a number that counts up. Then it is there at once, and nothing of the old one is left.
// "size" brings the number of the last move that is drawn, so the app knows when the old text is gone.
// The event "scale" brings "small", "medium" or "large". What is being read keeps its size, the page takes the new one with the next view.
//
// The event "solid" brings a number from 0 to 1: how much the panel hides of what is behind it.
// The event "place" brings { side, room }: "middle", "left" or "right" of another app's sharing bar, or "below" it. room is the free
// width there, or null. Beside a bar the edge next to it never moves, and a long line wraps. Setup and shortcuts can be drawn there too.
// "size" goes back with the side that it was drawn for.
// Any of them can add one: true, which is the single line used in full screen.
//
// Words from the call and from files are only ever set as text, never as HTML.

import { draw, update, box, keep, spoken } from "./looks/light.js";

const SETTLE = 480; // ms until a change of size has finished
const panel = document.getElementById("panel");
const inside = panel.appendChild(document.createElement("div")); // cuts the text off at the panel's edge while it grows
inside.className = "in";
let seen = 0; // the last move that is drawn
let shown = "", layer = null, tell = () => {}, line = "", also = "", last = null, open = [0, 0], timer = 0; // open: the size the window has now

/** Set up before or after a call. They change in place, and a new size counts at once. */
const CALM = ["files", "key", "facts", "call", "listen", "screens", "notes", "past", "likely"];
let size = "small"; // for the next view. What is being read keeps its own

export function show(view) {
  last = view;
  const { at = 0, said = 0, moved = 0, ...same } = view, second = view.also?.line ?? "";
  const key = JSON.stringify(same);
  let old = null;
  // The setup screens, and an answer that only gets a note, change in place. What is being read doesn't fade.
  const still = panel.dataset.state === view.state && (CALM.includes(view.state) || (view.state === "answer" && view.line === line && second === also));
  if (key !== shown) {
    old = layer;
    layer = draw(view);
    layer.dataset.size = still && !CALM.includes(view.state) ? old.dataset.size : size;
    layer.classList.add("layer");
    if (!still) layer.classList.add("new");
    inside.append(layer);
    if (old && !still) {
      old.classList.add("old");
      setTimeout(() => old.remove(), 160);
    }
    shown = key;
    line = view.line;
    also = second;
  }
  panel.dataset.state = view.state;
  panel.dataset.one = layer.classList.contains("one") ? "yes" : "no"; // shortcuts keep their list, even over full screen
  update(layer, { ...view, at, said });
  if (moved) { seen = moved; inside.querySelectorAll(".old").forEach((x) => x.remove()); old?.remove(); old = null; layer.classList.remove("new"); panel.style.transition = "none"; open = [0, 0]; }
  const text = spoken(layer, view), out = document.getElementById("said");
  if (out.textContent !== text) out.textContent = text;
  const next = box(panel, layer, view);
  if (old) keep(old, layer);
  if (still) old?.remove();
  else if (old) {
    old.querySelector(":focus")?.blur(); // no outline on what is going
    old.inert = true; // while it fades out, it takes no clicks or keys
  }
  layer.offsetWidth; // settle the start of the fade before it begins
  layer.classList.remove("new");

  // The window is as big as the panel and never bigger, so it covers nothing else.
  // It grows before the panel does and shrinks after.
  if (moved) { panel.offsetWidth; panel.style.transition = ""; }
  clearTimeout(timer);
  open = [Math.max(open[0], next[0]), Math.max(open[1], next[1])];
  send();
  timer = setTimeout(() => { open = next; send(); }, SETTLE);
}

const send = () => tell(...open, panel.dataset.side, seen);
export const onSize = (to) => { tell = to; };

/** Another place on the screen. What is up is drawn again for it at once, at its final size: the window moves when it hears of the new side. */
export function place({ side, room }) {
  panel.dataset.side = side;
  if (room == null) panel.style.removeProperty("--room");
  else panel.style.setProperty("--room", `${room}px`);
  again();
}
/** How big everything is, from the next view on. */
export function scale(to) {
  size = to;
  if (!last || ![...CALM, "rest", "sample"].includes(last.state)) return;
  layer.dataset.size = to;
  again();
}
function again() {
  if (!last) return;
  open = [0, 0];
  panel.style.transition = "none";
  show(last);
  panel.offsetWidth;
  panel.style.transition = "";
}
let wide = innerWidth;
addEventListener("resize", () => { if (last && wide !== (wide = innerWidth)) show(last); }); // its edges sit on whole pixels again

window.cue = { show, onSize, place, scale };

// In the app, views arrive as events. In a plain browser the page can be tried with cue.show({ ... }).
const app = window.__TAURI__;
if (app) {
  onSize((w, h, side, moved) => app.core.invoke("size", { w, h, side, moved }));
  await app.event.listen("view", (e) => show(e.payload));
  await app.event.listen("place", (e) => place(e.payload));
  await app.event.listen("scale", (e) => scale(e.payload));
  await app.event.listen("solid", (e) => panel.style.setProperty("--solid", e.payload));
}

// Buttons: "key" (with the key), "add", "remove" (with a file name), "pick" (with a fact id), "compare" (try again), "start",
// "facts" (with a file name, opens its facts), "listen" (open the list of apps), "app" (with its id, or empty for everything), "screens" (open the list of monitors),
// "screen" (with its id), "back" (from any list).
panel.addEventListener("click", (e) => {
  if (e.target.closest("[aria-expanded]")) return again(); // a line opened or closed itself, so the panel is higher or lower now
  const b = e.target.closest("[data-act]");
  if (!b || b.disabled || e.detail > 1) return; // a double click counts once, or it would also press what comes next
  const input = b.parentElement.querySelector("input");
  if (b.dataset.act === "delete" && !b.dataset.sure) { // the first press only asks
    b.dataset.sure = "yes";
    b.textContent = "Press again to delete";
    const no = () => { delete b.dataset.sure; b.textContent = "Delete"; };
    b.addEventListener("blur", no, { once: true });
    b.parentElement.addEventListener("mouseleave", no, { once: true });
    return;
  }
  if (b.dataset.act === "copy") { b.textContent = "Copied"; setTimeout(() => (b.textContent = "Copy"), 2000); }
  if (b.dataset.about && !input.value.trim()) return input.focus();
  app?.core.invoke("act", { name: b.dataset.act, value: b.dataset.value ?? (b.dataset.about ? `${b.dataset.about}\n` : "") + (input?.value ?? "") });
  if (input && b.dataset.act === "key") input.value = ""; // it is kept nowhere
});
panel.addEventListener("keydown", (e) => {
  if (e.key === "Enter" && e.repeat) return e.preventDefault(); // a key held down presses once
  if (e.key === "Enter" && e.target.matches("input")) e.target.parentElement.querySelector("button")?.click();
  if (e.key === "Escape" && !e.target.value) panel.querySelector(".layer:not(.old):not(.files) [data-act=back]")?.click(); // with a word in the box, Escape clears that first
});

// The window is sized from the text, so the text must already be in its own font.
await Promise.all([400, 500, 600].map((w) => document.fonts.load(`${w} 20px "Source Serif 4"`)));
show({ state: "rest" });
app?.core.invoke("ready");
