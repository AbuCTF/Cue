// The menu of the icon next to the clock. It is told what to show each time it opens:
// { mode: "setup" | "listening" | "paused", minutes, files, off, hidden, moved, taken, screens }
// off: hidden and not listening at once. The mode is "paused" then
// moved: Cue hid the panel itself, because the screen changed
// taken: shortcuts that another app has, such as ["Ctrl Alt Enter"]. They aren't shown

const $ = (id) => document.getElementById(id);
const count = (n, word) => `${n} ${word}${n === 1 ? "" : "s"}`;

export function open(s) {
  $("mode").textContent = s.off ? "Off" : { setup: "Not listening yet", listening: "Listening", paused: "Paused" }[s.mode];
  $("detail").textContent = s.off ? "Not listening" : s.mode === "setup" ? "Add files, then press Start" : `${s.minutes ? count(s.minutes, "minute") : "Just started"}, ${count(s.files, "file")}`;
  $("moved").hidden = !s.moved;
  $("pause").textContent = s.mode === "paused" ? "Listen again" : "Pause";
  for (const id of ["more", "back", "calls", "pause", "off", "keys"]) $(id).hidden = s.mode === "setup";
  $("off").firstChild.data = s.off ? "Turn Cue on" : "Turn Cue off";
  $("hide").firstChild.data = s.hidden ? "Show the panel" : "Hide the panel";
  for (const key of document.querySelectorAll("kbd")) key.hidden = !!s.taken?.includes(key.textContent);
  $("screen").hidden = s.screens < 2;
  document.activeElement?.blur();
  return document.querySelector("main").offsetHeight;
}
window.menu = { open };

const app = window.__TAURI__;
const pick = (what) => app?.core.invoke("menu", { what });
document.addEventListener("click", (e) => { const b = e.target.closest("button"); if (b) pick(b.dataset.do); });
document.addEventListener("keydown", (e) => {
  const all = [...document.querySelectorAll("button:not([hidden])")], at = all.indexOf(document.activeElement);
  if (e.key === "Escape") pick("close");
  if (e.key === "ArrowDown") all[(at + 1) % all.length].focus();
  if (e.key === "ArrowUp") all[(Math.max(at, 0) + all.length - 1) % all.length].focus();
});
await Promise.all([400, 500].map((w) => document.fonts.load(`${w} 15px "Hanken Grotesk"`)));
await app?.event.listen("open", (e) => app.core.invoke("menu_ready", { h: open(e.payload) }));
