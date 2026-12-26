// Run by desks.sh. Made-up screens, all off every monitor by CUE_ASIDE.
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
const LAPTOP: Fake = { id: "laptop", laptop: true, main: true, at: [0, 0, 2560, 1440], dpi: 96 };
let screens: Fake[] = [LAPTOP], front: string | null = null;
const desk = () => tell("test-screens:" + JSON.stringify({ screens, front }));
let looks = 0, open = 0, first = 0; const num = new Uint32Array(1), rect = new Int32Array(4), name = new Uint16Array(64);
type At = { on: string; x: number; y: number; w: number; h: number } | null;
/** Cue's panel: which screen its middle is on, and its place on that screen. */
function where(): At {
  let at: At = null;
  const each = new JSCallback((h: any) => {
    u.GetWindowThreadProcessId(h, ptr(num)); if (num[0] !== pid || !u.IsWindowVisible(h)) return true;
    if (String.fromCharCode(...name.slice(0, u.GetClassNameW(h, ptr(name), 64))) !== "Tauri Window") return true;
    num[0] = 0; const got = u.GetWindowDisplayAffinity(h, ptr(num)); looks++; if ((!got || num[0] !== 17) && u.IsWindowVisible(h)) open++;
    if (h === u.GetForegroundWindow()) first++;
    u.GetWindowRect(h, ptr(rect)); const x = rect[0]! - ASIDE, y = rect[1]!, w = rect[2]! - rect[0]!, hh = rect[3]! - rect[1]!;
    const s = screens.find((s) => x + w / 2 >= s.at[0] && x + w / 2 < s.at[0] + s.at[2] && y >= s.at[1] - 1 && y < s.at[1] + s.at[3]);
    at = s ? { on: s.id, x: x - s.at[0], y: y - s.at[1], w, h: hh } : { on: "nowhere", x, y, w, h: hh }; return true;
  }, { args: ["u64", "i64"], returns: "bool" });
  u.EnumWindows(each.ptr, 0); each.close(); return at;
}
const on = () => where()?.on ?? "";
async function watch(ms: number) { const seen: string[] = [], end = Date.now() + ms; while (Date.now() < end) { const n = on(); if (n !== seen.at(-1)) seen.push(n); await Bun.sleep(10); } return seen; }
const is = async (what: string, want: string, ms = 2600) => { const seen = await watch(ms); check(what, seen.at(-1) === want, seen.map((x) => x || "hidden").join(" > ")); return seen; };
const state = () => panel(`document.getElementById("panel").dataset.state`);
const pick = async (id: string) => { await act("screen", id); await Bun.sleep(900); };
for (let i = 0; !/ready/.test(readFileSync(log!, "utf8")); i++) { if (i > 600) { say("FAIL the speech model was not loaded in 60 s"); process.exit(1); } await Bun.sleep(100); }

// Two questions at a hundredth of their volume, for a player that Cue listens to.
const root = import.meta.dir + "/..", quiet = ["03-runway", "01-arr"].map((x) => { const b = Buffer.from(readFileSync(`${root}/checks/clips/${x}.wav`)), at = b.indexOf("data") + 8; for (let i = at; i + 1 < b.length; i += 2) b.writeInt16LE(Math.round(b.readInt16LE(i) / 100), i); const f = `${root}/target/follow-${x}.wav`; writeFileSync(f, b); return f; });
const none = Buffer.from(readFileSync(quiet[0]!)); none.fill(0, none.indexOf("data") + 8); writeFileSync(`${root}/target/desks-silence.wav`, none);
const player = Bun.spawn([`${root}/target/ask/cue-question.exe`, `${root}/checks/ask.ts`, `${root}/target/desks-silence.wav`, ...quiet], { stdin: "pipe", stdout: "ignore" }); process.on("exit", () => player.kill());
say("-- scaled screens");
const SCALED: Fake[] = [{ id: "s120", at: [2560, 0, 1920, 1080], dpi: 120 }, { id: "s144", at: [-2560, 0, 2560, 1600], dpi: 144 }, { id: "s192", at: [0, -2160, 3840, 2160], dpi: 192 }];
screens = [LAPTOP, ...SCALED]; await desk(); await Bun.sleep(1500); await tell("hide"); await Bun.sleep(900);
/** Only "back to rest" closes a list: it goes by itself after a while, and during a call nothing on the menu takes it away. */
const rest = async () => { for (let i = 0; i < 700; i++) { if ((await state()) === "rest") return true; await Bun.sleep(100); } return false; };
async function views(id: string, dpi: number, size: string, base: Map<string, At>) {
  for (const view of ["sample", "keys"]) {
    const k = `${size} ${view}`;
    if (!(await rest())) { check(`${id} ${k}: the panel comes to rest`, false, await state()); continue; }
    await tell(view === "sample" ? `size:${size}` : "keys"); await Bun.sleep(900);
    const up = await state(), a = where(), s = screens.find((s) => s.id === id)!;
    if (up !== view) { check(`${id} ${k}: the right view is up`, false, "the wrong view is up: " + up); continue; }
    if (!a) { check(`${id} ${k}: the panel is up`, false, up); continue; }
    const fits = a.on === id && a.x >= 0 && a.x + a.w <= s.at[2] && a.y >= 0 && a.y + a.h <= s.at[3];
    const middle = Math.abs(a.x + a.w / 2 - s.at[2] / 2) <= 2 && a.y === 0;
    const b = base.get(k), want = b ? [Math.min(b!.w * dpi / 96, s.at[2]), Math.min(b!.h * dpi / 96, s.at[3])] : null;
    const scaled = !want || (Math.abs(a.w - want[0]!) <= 3 && Math.abs(a.h - want[1]!) <= 3);
    if (dpi === 96) base.set(k, a);
    check(`${id} (${dpi} dpi) ${k}: inside, centred at the top, scaled`, fits && middle && scaled, `${a.on} at ${a.x},${a.y} ${a.w}x${a.h}${b ? `, at 96 dpi ${b!.w}x${b!.h}` : ""}`);
  }
}
const base = new Map<string, At>();
for (const s of [LAPTOP, ...SCALED]) { await pick(s.id); for (const size of ["small", "large"]) await views(s.id, s.dpi, size, base); }

say("-- a narrow portrait screen");
for (const dpi of [144, 168]) {
  screens = [LAPTOP, { id: `tall${dpi}`, at: [2560, 0, 1080, 1920], dpi }]; await desk(); await Bun.sleep(1200); await tell("hide"); await Bun.sleep(900);
  await pick(`tall${dpi}`); await views(`tall${dpi}`, dpi, "large", base);
}

if (process.env.DESKS === "sizes") { check("always hidden from capture", open === 0 && looks >= 20, `${looks} looks, ${open} not hidden`); check("never in front of other apps", first === 0); say(bad ? `${bad} FAILED` : "PASS"); process.exit(bad ? 1 : 0); }
say("-- a projector");
const MONITOR: Fake = { id: "monitor", at: [2560, 0, 2560, 1440], dpi: 96 }, BEAMER: Fake = { id: "beamer", at: [-1920, 0, 1920, 1080], dpi: 96 };
screens = [LAPTOP]; await desk(); await Bun.sleep(1200); await tell("hide"); await Bun.sleep(900); await pick("laptop");
await pick("follow"); screens = [LAPTOP, BEAMER]; front = "beamer"; await desk(); let seen = await watch(3000);
check("Follow me asked for with one screen: a projector added later is not followed", !seen.includes("beamer"), seen.map((x) => x || "hidden").join(" > "));
screens = [LAPTOP, MONITOR]; front = "laptop"; await desk(); await Bun.sleep(1200); await tell("hide"); await Bun.sleep(900); await pick("follow"); await Bun.sleep(1200);
for (const round of [1, 2]) {
  screens = [LAPTOP, MONITOR, BEAMER]; front = "beamer"; await desk(); seen = await watch(3000); check(`plugged in (${round}): never on it`, !seen.includes("beamer"), seen.map((x) => x || "hidden").join(" > "));
  screens = [LAPTOP, MONITOR]; front = "monitor"; await desk(); await Bun.sleep(1500);
}
screens = [{ ...LAPTOP, main: false }, MONITOR, { ...BEAMER, main: true }]; front = "beamer"; await desk(); seen = await watch(3500);
check("Windows makes the projector the main screen: never on it", !seen.includes("beamer"), seen.map((x) => x || "hidden").join(" > "));
await tell("hide"); seen = await watch(2500); check("brought back with the projector as main: not on the projector", !seen.includes("beamer"), seen.map((x) => x || "hidden").join(" > "));
screens = [{ ...BEAMER, main: true }]; front = "beamer"; await desk(); seen = await watch(3500);
check("only the projector is left: the panel doesn't go there by itself", !seen.includes("beamer"), seen.map((x) => x || "hidden").join(" > "));

say("-- the picked screen leaves and comes back");
screens = [LAPTOP, MONITOR]; front = "laptop"; await desk(); await Bun.sleep(1200); await tell("hide"); await Bun.sleep(900); await pick("monitor"); await is("on the picked one", "monitor");
screens = [LAPTOP]; await desk(); await is("gone: hidden", "", 3000);
screens = [LAPTOP, BEAMER]; await desk(); seen = await watch(3000); check("a projector in its place: still hidden", seen.every((x) => x === ""), seen.map((x) => x || "hidden").join(" > "));
screens = [LAPTOP, MONITOR]; await desk(); seen = await watch(3000); say("note: the picked one is back:", seen.map((x) => x || "hidden").join(" > "));
await tell("hide"); await is("after bringing it back it is on the picked one", "monitor");
check("always hidden from capture", open === 0 && looks > 100, `${looks} looks, ${open} not hidden`); check("never in front of other apps", first === 0); say(bad ? `${bad} FAILED` : "PASS"); process.exit(bad ? 1 : 0);
