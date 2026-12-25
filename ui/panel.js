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
let shown = "", layer = null, tell = () => {}, line = "", also = "", last = null, open = [0, 0], timer = 0; // open: the size the window has now

export function show(view) {
  last = view;
  const { at = 0, said = 0, ...same } = view, second = view.also?.line ?? "";
  const key = JSON.stringify(same);
  let old = null;
  // The setup screens, and an answer that only gets a note, change in place. What is being read doesn't fade.
  const still = panel.dataset.state === view.state && (["files", "key", "facts", "listen"].includes(view.state) || (view.state === "answer" && view.line === line && second === also));
  if (key !== shown) {
    old = layer;
    layer = draw(view);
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
  clearTimeout(timer);
  open = [Math.max(open[0], next[0]), Math.max(open[1], next[1])];
  send();
  timer = setTimeout(() => { open = next; send(); }, SETTLE);
}

const send = () => tell(...open, panel.dataset.side);
export const onSize = (to) => { tell = to; };

/** Another place on the screen. What is up is drawn again for it at once, at its final size: the window moves when it hears of the new side. */
export function place({ side, room }) {
  panel.dataset.side = side;
  if (room == null) panel.style.removeProperty("--room");
  else panel.style.setProperty("--room", `${room}px`);
  if (!last) return;
  open = [0, 0];
  panel.style.transition = "none";
  show(last);
  panel.offsetWidth;
  panel.style.transition = "";
}
let wide = innerWidth;
addEventListener("resize", () => { if (last && wide !== (wide = innerWidth)) show(last); }); // its edges sit on whole pixels again

window.cue = { show, onSize, place };

// In the app, views arrive as events. In a plain browser the page can be tried with cue.show({ ... }).
const app = window.__TAURI__;
if (app) {
  onSize((w, h, side) => app.core.invoke("size", { w, h, side }));
  await app.event.listen("view", (e) => show(e.payload));
  await app.event.listen("place", (e) => place(e.payload));
  await app.event.listen("solid", (e) => panel.style.setProperty("--solid", e.payload));
}

// Buttons: "key" (with the key), "add", "remove" (with a file name), "pick" (with a fact id), "compare" (try again), "start",
// "facts" (with a file name, opens its facts), "listen" (open the list of apps), "app" (with its id, or empty for everything), "back" (from either).
panel.addEventListener("click", (e) => {
  const b = e.target.closest("[data-act]");
  if (!b || b.disabled || e.detail > 1) return; // a double click counts once, or it would also press what comes next
  const input = b.parentElement.querySelector("input");
  app?.core.invoke("act", { name: b.dataset.act, value: b.dataset.value ?? input?.value ?? "" });
  if (input) input.value = "";
});
panel.addEventListener("keydown", (e) => {
  if (e.key === "Enter" && e.repeat) return e.preventDefault(); // a key held down presses once
  if (e.key === "Enter" && e.target.matches("input")) e.target.parentElement.querySelector("button")?.click();
  if (e.key === "Escape" && !e.target.value) panel.querySelector(".facts:not(.old) [data-act=back]")?.click(); // with a word in the box, Escape clears that first
});

// The window is sized from the text, so the text must already be in its own font.
await Promise.all([400, 500, 600].map((w) => document.fonts.load(`${w} 20px "Source Serif 4"`)));
show({ state: "rest" });
app?.core.invoke("ready");
