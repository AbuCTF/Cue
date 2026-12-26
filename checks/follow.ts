// Run by follow.sh. The desk is made up: other screens than this PC has, all moved off every monitor by CUE_ASIDE. Says where the panel is after each step.
import { dlopen, JSCallback, ptr } from "bun:ffi";
import { readFileSync, writeFileSync } from "fs";
const u = dlopen("user32.dll", { EnumWindows: { args: ["ptr", "i64"], returns: "bool" }, GetWindowThreadProcessId: { args: ["u64", "ptr"], returns: "u32" }, IsWindowVisible: { args: ["u64"], returns: "i32" }, GetWindowRect: { args: ["u64", "ptr"], returns: "i32" }, GetWindowDisplayAffinity: { args: ["u64", "ptr"], returns: "i32" }, GetForegroundWindow: { args: [], returns: "u64" }, GetClassNameW: { args: ["u64", "ptr", "i32"], returns: "i32" } }).symbols;
const [, , log, pidFile] = process.argv, ASIDE = Number(process.env.CUE_ASIDE), t0 = Date.now(); let bad = 0;
const say = (...a: any[]) => console.log(((Date.now() - t0) / 1000).toFixed(1).padStart(5), ...a), check = (what: string, ok: boolean, more: any = "") => { bad += ok ? 0 : 1; say(ok ? "ok  " : "FAIL", what, more); };
async function connect(page: string) {
  let t: any; for (let i = 0; i < 300 && !t; i++) { try { t = (await (await fetch("http://127.0.0.1:9377/json")).json()).find((x: any) => x.url.includes(page)); } catch {} await Bun.sleep(100); }
  const ws = new WebSocket(t.webSocketDebuggerUrl); await new Promise((r) => (ws.onopen = r)); let id = 0; const open = new Map<number, any>(); ws.onmessage = (m) => { const o = JSON.parse(m.data as string); open.get(o.id)?.(o.result); open.delete(o.id); };
  return async (expression: string) => (await new Promise<any>((r) => { open.set(++id, r); ws.send(JSON.stringify({ id, method: "Runtime.evaluate", params: { expression, returnByValue: true, awaitPromise: true } })); }))?.result?.value;
}
const menu = await connect("menu.html"), panel = await connect("panel.html"), pid = Number(readFileSync(pidFile!, "utf8"));
const tell = (what: string) => menu(`void __TAURI__.core.invoke("menu", { what: ${JSON.stringify(what)} })`), act = (name: string, value = "") => panel(`void __TAURI__.core.invoke("act", { name: ${JSON.stringify(name)}, value: ${JSON.stringify(value)} })`);
type Fake = { id: string; name?: string; laptop?: boolean; main?: boolean; at: [number, number, number, number]; dpi: number };
const DESK: Fake[] = [{ id: "left", name: "Upright", at: [-1440, -400, 1440, 2560], dpi: 96 }, { id: "laptop", laptop: true, main: true, at: [0, 0, 2880, 1800], dpi: 96 }, { id: "above", name: "Upstairs", at: [100, -1440, 2560, 1440], dpi: 96 }], PROJECTOR: Fake = { id: "projector", name: "Projector", at: [2880, 0, 1920, 1080], dpi: 96 };
let screens = DESK, front: string | null = "laptop"; const desk = () => tell("test-screens:" + JSON.stringify({ screens, front }));
let looks = 0, open = 0, first = 0; const num = new Uint32Array(1), rect = new Int32Array(4), name = new Uint16Array(64);
/** On which of the screens Cue's panel is, or "" if it isn't there. */
function where() {
  let on = "";
  const each = new JSCallback((h: any) => {
    u.GetWindowThreadProcessId(h, ptr(num)); if (num[0] !== pid || !u.IsWindowVisible(h)) return true;
    const kind = String.fromCharCode(...name.slice(0, u.GetClassNameW(h, ptr(name), 64))); if (kind !== "Tauri Window") return true;
    num[0] = 0; const got = u.GetWindowDisplayAffinity(h, ptr(num)); looks++; if ((!got || num[0] !== 17) && u.IsWindowVisible(h)) open++; // Windows drops the setting once a window is hidden
    if (h === u.GetForegroundWindow()) first++;
    u.GetWindowRect(h, ptr(rect)); const x = (rect[0]! + rect[2]!) / 2 - ASIDE, y = rect[1]!; on = screens.concat(PROJECTOR).find((s) => x >= s.at[0] && x < s.at[0] + s.at[2] && y >= s.at[1] && y < s.at[1] + s.at[3])?.id ?? `nowhere ${x},${y}`; return true;
  }, { args: ["u64", "i64"], returns: "bool" });
  u.EnumWindows(each.ptr, 0); each.close(); return on;
}
/** Every place it was seen at within this time, and the last one. */
async function watch(ms: number) { const seen: string[] = [], end = Date.now() + ms; while (Date.now() < end) { const at = where(); if (at !== seen.at(-1)) seen.push(at); await Bun.sleep(10); } return seen; }
const state = () => panel(`document.getElementById("panel").dataset.state`), is = async (what: string, want: string, ms = 2600) => { const seen = await watch(ms); check(what, seen.at(-1) === want, seen.map((x) => x || "hidden").join(" > ")); return seen; };

// Two questions at a hundredth of their volume, for a player that Cue listens to.
const root = import.meta.dir + "/..", quiet = ["03-runway", "01-arr"].map((x) => { const b = Buffer.from(readFileSync(`${root}/checks/clips/${x}.wav`)), at = b.indexOf("data") + 8; for (let i = at; i + 1 < b.length; i += 2) b.writeInt16LE(Math.round(b.readInt16LE(i) / 100), i); const f = `${root}/target/follow-${x}.wav`; writeFileSync(f, b); return f; });
const none = Buffer.from(readFileSync(quiet[0]!)); none.fill(0, none.indexOf("data") + 8); writeFileSync(`${root}/target/follow-silence.wav`, none);
const player = Bun.spawn([`${root}/target/ask/cue-question.exe`, `${root}/checks/ask.ts`, `${root}/target/follow-silence.wav`, ...quiet], { stdin: "pipe", stdout: "ignore" }); process.on("exit", () => player.kill());
const ask = (n: number) => { player.stdin.write(`${n}\n`); player.stdin.flush(); }, words = () => panel(`document.querySelector("#panel .layer:not(.old)")?.innerText.replace(/\\s+/g, " ") ?? ""`), answered = async (not: string) => { for (let i = 0; i < 200; i++) { const t = await words(); if ((await state()) === "answer" && t !== not) return t; await Bun.sleep(50); } return ""; };

for (let i = 0; !/ready/.test(readFileSync(log!, "utf8")); i++) { if (i > 600) { say("FAIL the speech model was not loaded in 60 s"); process.exit(1); } await Bun.sleep(100); }
await desk(); await is("another desk in the middle of a call hides it", ""); await tell("hide"); await is("brought back, on the main one before any choice", "laptop");
front = "above"; await desk(); await is("it doesn't follow before that is chosen", "laptop");
say("-- Follow me"); await tell("screens"); await Bun.sleep(600); check("the list is up", (await state()) === "screens", await panel(`document.querySelector("#panel .layer:not(.old)")?.innerText.replace(/\\s+/g, " ")`));
await act("screen", "follow"); await is("it goes to the one above, where the person works", "above");
front = "left"; await desk(); await Bun.sleep(400); check("not before a second", where() === "above"); await is("then to the upright one on the left, with negative coordinates", "left");
front = null; await desk(); await is("the desktop in front changes nothing", "left", 1800);
say("-- while something is read"); await tell("keys"); for (let i = 0; i < 100 && (await state()) !== "keys"; i++) await Bun.sleep(100); await Bun.sleep(300); const read = await state(); check("the shortcuts are up", read === "keys"); front = "laptop"; await desk(); const seen1 = await watch(3000); let seen = seen1; check("what is being read stays where it is", seen.join() === "left" && (await state()) === read, `${read}: ${seen.join(" > ")}`);
say("-- answers"); await tell("back"); for (let i = 0; i < 300 && (await state()) !== "rest"; i++) await Bun.sleep(100); await is("at rest it goes over", "laptop");
ask(1); const one = await answered(""); check("an answer comes", !!one, one); front = "above"; await desk(); await is("it is read where it came", "laptop", 2000);
// As if the page had sent its size for the old text a moment too late, again and again: that must not show the panel over there.
await panel(`void (window.late = setInterval(() => __TAURI__.core.invoke("size", { w: 222, h: 33, side: "middle", moved: 0 }), 3))`);
ask(2); const path: string[] = [], old: string[] = []; let two = ""; for (const end = Date.now() + 14000; Date.now() < end && !two; ) { const at = where(); if (at !== path.at(-1)) path.push(at); if (at === "above") { const t = await words(); if (t === one || (await panel(`!!document.querySelector("#panel .layer.old")`))) old.push(t); if ((await state()) === "answer" && t !== one) two = t; } await Bun.sleep(4); }
await panel("clearInterval(window.late)"); check("the next answer goes along to where the person works", !!two && where() === "above" && !path.includes("left"), path.map((x) => x || "hidden").join(" > ") + ": " + two); check("the old one is never seen there", old.length === 0, `${old.length} looks`);
front = "left"; await desk(); for (let i = 0; i < 400 && (await state()) !== "rest"; i++) await Bun.sleep(100); await is("and at rest it follows again", "left");
say("-- a projector is plugged in"); await tell("test-copied"); await Bun.sleep(300); await tell("test-copied"); screens = [...DESK, PROJECTOR]; front = "projector"; await desk(); seen = await watch(6000); check("it is never used by itself", !seen.includes("projector"), seen.map((x) => x || "hidden").join(" > "));
await tell("screens"); await Bun.sleep(600); await act("screen", "follow"); await is("only once Follow me is chosen again", "projector");
say("-- the projector is gone"); screens = DESK; front = "laptop"; await desk(); await is("the panel hides and waits", "", 3500); await tell("hide"); await is("brought back, it is where the person works", "laptop");
say("-- one screen chosen"); await tell("screens"); await Bun.sleep(600); await act("screen", "above"); front = "left"; await desk(); await is("it stays on it", "above", 3000);
say("-- sizes"); await tell("size:large"); await Bun.sleep(700); check("a line shows the new size", (await state()) === "sample"); await Bun.sleep(3300); check("and goes again", (await state()) === "rest");
check("always hidden from capture", open === 0 && looks > 100, `${looks} looks, ${open} not hidden`); check("never in front of other apps", first === 0); say(bad ? `${bad} FAILED` : "PASS"); process.exit(bad ? 1 : 0);
