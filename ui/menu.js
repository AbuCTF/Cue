// The menu of the icon next to the clock. It is told what to show each time it opens:
// { mode: "setup" | "listening" | "paused", minutes, files, off, copy, deaf, hidden, moved, taken, app, screens, solid }
// copy: there is an answer to copy
// solid: 0 to 1, how much the menu hides of what is behind it, as on the panel. It also comes as an event
// app: the only one Cue listens to. null: everything. Left out: this Windows has no choice
// deaf: null, or { app } while Cue can’t hear the call. app: the chosen app, if it has closed
// off: hidden and not listening at once. The mode is "paused" then
// moved: Cue hid the panel itself, because the screen changed
// taken: shortcuts that another app has, such as ["Ctrl Alt Enter"]. They aren't shown

// New fields, some for later versions: { of, recording, screen, size, past }
// of: the planned minutes, 0 for no end. "24 of 30 minutes", later "38 minutes, 8 over"
// recording: true while it records. screen: a name, or "Follow me". Left out: there is only one. It replaces "screens"
// size: "small", "medium" or "large". past: how many past calls there are
// New lines: "end" (End the call), "past" (Past calls), "unrecord" (Stop recording), "screens" (Show on), "size:small", "size:medium", "size:large". The menu stays open after a size.
// Before a call it has: files, past, size, model, quit. In a call: more, back, copy, pause, off, hide, listen, screens, unrecord, size, keys, end, quit.
// "Files for this meeting" isn't there in a call, because it ends it. "End the call" says so.

const $ = (id) => document.getElementById(id);
const count = (n, word) => `${n} ${word}${n === 1 ? "" : "s"}`;

const solid = (to) => document.documentElement.style.setProperty("--solid", to);

export function open(s) {
  if (s.solid != null) solid(s.solid);
  const deaf = s.mode === "listening" && s.deaf;
  $("mode").textContent = s.off ? "Off" : deaf ? "Can’t hear the call" : { setup: "Not listening yet", listening: s.recording ? "Recording" : "Listening", paused: "Paused" }[s.mode];
  $("detail").textContent = s.off ? "Not listening" : deaf?.app ? `${deaf.app} isn’t open` : s.mode === "setup" ? `${s.files ? count(s.files, "file") : "Add files"}, then press Start` : `${!s.minutes ? "Just started" : s.of && s.minutes <= s.of ? `${s.minutes} of ${s.of} minutes` : count(s.minutes, "minute")}, ${s.of && s.minutes > s.of ? `${s.minutes - s.of} over` : count(s.files, "file")}`;
  $("moved").hidden = !s.moved;
  $("pause").textContent = s.mode === "paused" ? "Listen again" : "Pause listening";
  for (const id of ["more", "back", "calls", "pause", "off", "keys"]) $(id).hidden = s.mode === "setup";
  const ends = s.of !== undefined; // without it the app can't end a call, and "Files for this meeting" is still the way
  $("end").hidden = s.mode === "setup" || !ends;
  for (const id of ["files", "model"]) $(id).hidden = s.mode !== "setup" && ends;
  $("past").hidden = s.mode !== "setup" || !s.past;
  $("unrecord").hidden = !s.recording;
  $("off").firstChild.data = s.off ? "Turn Cue on" : "Turn Cue off";
  $("copy").hidden = !s.copy;
  $("app").textContent = s.app ?? "Everything";
  $("listen").hidden = s.app === undefined || s.mode === "setup"; // then it is on the page "This call"
  $("hide").firstChild.data = s.hidden ? "Show the panel" : s.mode === "listening" && !s.off ? "Hide, but keep listening" : "Hide the panel";
  for (const key of document.querySelectorAll("kbd")) key.hidden = !!s.taken?.includes(key.textContent);
  $("screen").textContent = s.screen ?? "";
  $("screens").hidden = !s.screen || s.mode === "setup";
  if (s.size) scale(s.size);
  document.activeElement?.blur();
  return size();
}
const size = () => { const main = document.querySelector("main"); return { w: main.offsetWidth, h: main.offsetHeight }; };
/** How big everything is. The menu stays open after a choice and changes with it. */
function scale(to) {
  document.documentElement.dataset.size = to;
  for (const b of document.querySelectorAll("#size button")) b.ariaChecked = String(b.dataset.do === `size:${to}`);
}
window.menu = { open, scale };

const app = window.__TAURI__;
app?.event.listen("solid", (e) => solid(e.payload));
app?.event.listen("scale", (e) => { scale(e.payload); app.core.invoke("menu_ready", size()); });
const pick = (what) => app?.core.invoke("menu", { what });
document.addEventListener("click", (e) => { const b = e.target.closest("button"); if (b) pick(b.dataset.do); });
document.addEventListener("keydown", (e) => {
  const all = [...document.querySelectorAll("button:not([hidden])")], at = all.indexOf(document.activeElement);
  if (e.key === "Escape") pick("close");
  if (e.key === "ArrowDown") all[(at + 1) % all.length].focus();
  if (e.key === "ArrowUp") all[(Math.max(at, 0) + all.length - 1) % all.length].focus();
});
await Promise.all([400, 500].map((w) => document.fonts.load(`${w} 15px "Source Serif 4"`)));
await app?.event.listen("open", (e) => app.core.invoke("menu_ready", open(e.payload)));
