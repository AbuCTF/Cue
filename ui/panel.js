// Puts one view on the panel. How it looks is up to the look: a class on #panel, one CSS file and one
// JS file in looks/. To change the look, change those three names here and in panel.html.
//
// { state: "rest" }
// { state: "ask",     question }                          heard, answer on its way
// { state: "answer",  line, detail, source, said }        said: how many words were already spoken
// { state: "more",    points: [{ text, source }], at }    the longer answer
// { state: "figure",  figure, line, source }
// { state: "unknown", line }                              not in the files
// { state: "offline" }                                    the answer could not be fetched
// { state: "problem", line }                              the key was refused, no credit
// { state: "nosound" }
// { state: "lost",    line, next }                        where you were
// { state: "paused" }
// { state: "open" }                                       Cue was started a second time
// { state: "on" }                                         Cue is back and listens
// { state: "key",     problem, busy }                     asks for the DeepInfra key
// { state: "files",   files: [{ name, facts, problem }], comparing, failed, taken, conflict: { question, options: [{ id, value, source }], both, at, of } }
//                                                         failed: true if comparing them failed, or a text that says why.
//                                                         both: true if they may all be right. That button sends "pick" without an id
//                                                         at, of: which question this is, from 1, and how many there are
//                                                         taken: shortcuts that another app has, such as ["Ctrl Alt Enter"]
// { state: "keys",    keys: [{ does, keys, taken }] }     shortcuts. taken: true if another app has it
// Any of them can add one: true, which is the single line used in full screen.
//
// Words from the call and from files are only ever set as text, never as HTML.

import { draw, update, box, keep, spoken } from "./looks/edge.js";

const SETTLE = 480; // ms until a change of size has finished
const panel = document.getElementById("panel");
const inside = panel.appendChild(document.createElement("div")); // cuts the text off at the panel's edge while it grows
inside.className = "in";
let shown = "", layer = null, tell = () => {}, line = "", open = [0, 0], timer = 0; // open: the size the window has now

export function show(view) {
  const { at = 0, said = 0, ...same } = view;
  const key = JSON.stringify(same);
  let old = null;
  // The setup screens, and an answer that only gets a note, change in place. What is being read doesn't fade.
  const still = panel.dataset.state === view.state && (["files", "key"].includes(view.state) || (view.state === "answer" && view.line === line));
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
  tell(...open);
  timer = setTimeout(() => tell(...(open = next)), SETTLE);
}

export const onSize = (to) => { tell = to; };

window.cue = { show, onSize };

// In the app, views arrive as events. In a plain browser the page can be tried with cue.show({ ... }).
const app = window.__TAURI__;
if (app) {
  onSize((w, h) => app.core.invoke("size", { w, h }));
  await app.event.listen("view", (e) => show(e.payload));
}

// Buttons: "key" (with the key), "add", "remove" (with a file name), "pick" (with a fact id), "compare" (try again), "start".
panel.addEventListener("click", (e) => {
  const b = e.target.closest("[data-act]");
  if (!b || b.disabled || (["pick", "start"].includes(b.dataset.act) && e.detail > 1)) return; // a double click counts once, or it would answer the next question too
  const input = b.parentElement.querySelector("input");
  app?.core.invoke("act", { name: b.dataset.act, value: b.dataset.value ?? input?.value ?? "" });
  if (input) input.value = "";
});
panel.addEventListener("keydown", (e) => {
  if (e.key === "Enter" && e.repeat) return e.preventDefault(); // a key held down presses once
  if (e.key === "Enter" && e.target.matches("input")) e.target.parentElement.querySelector("button").click();
});

// The window is sized from the text, so the text must already be in its own font.
await Promise.all([400, 500].map((w) => document.fonts.load(`${w} 20px "Hanken Grotesk"`)));
show({ state: "rest" });
app?.core.invoke("ready");
