// Run by desk.sh. This PC's own screens, for real: where the panel is and how big, at all three sizes, and going from one to the other and back. Only the window in front is made up.
// Stops at once if anybody touches the PC. Never takes the keyboard, takes no picture of a screen, only of Cue's own page.
import { dlopen, JSCallback, ptr } from "bun:ffi";
import { readFileSync, writeFileSync } from "fs";
const u = dlopen("user32.dll", { SetProcessDpiAwarenessContext: { args: ["i64"], returns: "i32" }, GetLastInputInfo: { args: ["ptr"], returns: "i32" }, EnumDisplayMonitors: { args: ["u64", "ptr", "ptr", "i64"], returns: "i32" }, GetMonitorInfoW: { args: ["u64", "ptr"], returns: "i32" }, EnumWindows: { args: ["ptr", "i64"], returns: "bool" }, GetWindowThreadProcessId: { args: ["u64", "ptr"], returns: "u32" }, IsWindowVisible: { args: ["u64"], returns: "i32" }, GetWindowRect: { args: ["u64", "ptr"], returns: "i32" }, GetWindowDisplayAffinity: { args: ["u64", "ptr"], returns: "i32" }, GetForegroundWindow: { args: [], returns: "u64" }, GetClassNameW: { args: ["u64", "ptr", "i32"], returns: "i32" }, GetDpiForWindow: { args: ["u64"], returns: "u32" } }).symbols;
u.SetProcessDpiAwarenessContext(-4);
const [, , log, pidFile] = process.argv, ASIDE = Number(process.env.CUE_ASIDE), root = import.meta.dir + "/..", t0 = Date.now(); let bad = 0;
const say = (...a: any[]) => console.log(((Date.now() - t0) / 1000).toFixed(1).padStart(5), ...a), check = (what: string, ok: boolean, more: any = "") => { bad += ok ? 0 : 1; say(ok ? "ok  " : "FAIL", what, more); };
const input = new Uint32Array([8, 0]), touched = () => { u.GetLastInputInfo(ptr(input)); return input[1]!; }, before = touched();
async function connect(page: string) {
  let t: any; for (let i = 0; i < 300 && !t; i++) { try { t = (await (await fetch("http://127.0.0.1:9377/json")).json()).find((x: any) => x.url.includes(page)); } catch {} await Bun.sleep(100); }
  const ws = new WebSocket(t.webSocketDebuggerUrl); await new Promise((r) => (ws.onopen = r)); let id = 0; const open = new Map<number, any>(); ws.onmessage = (m) => { const o = JSON.parse(m.data as string); open.get(o.id)?.(o.result); open.delete(o.id); };
  const send = (method: string, params: any) => new Promise<any>((r) => { open.set(++id, r); ws.send(JSON.stringify({ id, method, params })); });
  return { run: async (expression: string) => (await send("Runtime.evaluate", { expression, returnByValue: true, awaitPromise: true }))?.result?.value, shot: async (name: string) => { const p = await Promise.race([send("Page.captureScreenshot", { format: "png" }), Bun.sleep(3000)]) as any; if (p?.data) writeFileSync(`${root}/target/desk-${name}.png`, Buffer.from(p.data, "base64")); } };
}
const menu = await connect("menu.html"), panel = await connect("panel.html"), pid = Number(readFileSync(pidFile!, "utf8"));
const tell = (what: string) => menu.run(`void __TAURI__.core.invoke("menu", { what: ${JSON.stringify(what)} })`), act = (name: string, value = "") => panel.run(`void __TAURI__.core.invoke("act", { name: ${JSON.stringify(name)}, value: ${JSON.stringify(value)} })`);
const end = async (code: number) => { await Promise.race([tell("quit"), Bun.sleep(500)]); process.exit(code); };
if (ASIDE === 0) setInterval(() => { if (touched() !== before) { say("STOPPED: somebody is at the PC"); void end(3); } }, 50);

const screens: number[][] = [], info = new Int32Array(10);
const add = new JSCallback((m: any) => { info[0] = 40; u.GetMonitorInfoW(m, ptr(info)); screens.push([...info.slice(1, 5), info[9]!]); return 1; }, { args: ["u64", "u64", "ptr", "i64"], returns: "i32" }); u.EnumDisplayMonitors(0, null, add.ptr, 0); add.close();
const main = screens.findIndex((s) => s[4]! & 1), other = screens.findIndex((_, i) => i !== main), named = (i: number) => (i === main ? "main" : i === other ? "other" : "nowhere");
let looks = 0, open = 0, first = 0; const num = new Uint32Array(1), rect = new Int32Array(4), name = new Uint16Array(64);
type At = { on: number; left: number; top: number; w: number; h: number; dpi: number; off: number } | null;
function where(): At {
  let at: At = null;
  const each = new JSCallback((h: any) => {
    u.GetWindowThreadProcessId(h, ptr(num)); if (num[0] !== pid || !u.IsWindowVisible(h)) return true;
    if (String.fromCharCode(...name.slice(0, u.GetClassNameW(h, ptr(name), 64))) !== "Tauri Window") return true;
    num[0] = 0; const got = u.GetWindowDisplayAffinity(h, ptr(num)); looks++; if ((!got || num[0] !== 17) && u.IsWindowVisible(h)) open++; if (h === u.GetForegroundWindow()) first++;
    u.GetWindowRect(h, ptr(rect)); const [l, t, r, b] = [rect[0]! - ASIDE, rect[1]!, rect[2]! - ASIDE, rect[3]!], on = screens.findIndex((s) => l >= s[0]! && r <= s[2]! && t >= s[1]! && b <= s[3]!), s = screens[on];
    at = { on, left: l, top: s ? t - s[1]! : t, w: r - l, h: b - t, dpi: u.GetDpiForWindow(h), off: s ? (l + r) / 2 - (s[0]! + s[2]!) / 2 : NaN }; return true;
  }, { args: ["u64", "i64"], returns: "bool" });
  u.EnumWindows(each.ptr, 0); each.close(); return at;
}
const watch = async (ms: number) => { const seen: string[] = []; for (const stop = Date.now() + ms; Date.now() < stop; await Bun.sleep(8)) { const a = where(), n = a ? named(a.on) : "hidden"; if (n !== seen.at(-1)) seen.push(n); } return seen; };
const state = () => panel.run(`document.getElementById("panel").dataset.state`), words = () => panel.run(`document.querySelector("#panel .layer:not(.old)")?.innerText.replace(/\\s+/g, " ") ?? ""`);
const until = async (want: string, not = "") => { for (let i = 0; i < 240; i++) { if ((await state()) === want && (want !== "answer" || (await words()) !== not)) return true; await Bun.sleep(50); } return false; };
const placed = async (what: string, on: number) => { await Bun.sleep(700); const a = where(); check(`${what}: whole on the ${named(on)} screen, in the middle of its top edge`, !!a && a.on === on && a.top === 0 && Math.abs(a.off) <= 1, a ? `${a.w}x${a.h} at ${a.left},${a.top}, ${a.off} off the middle, ${a.dpi} dpi` : "hidden"); return a; };
const quiet = ["03-runway", "01-arr"].map((x) => { const b = Buffer.from(readFileSync(`${root}/checks/clips/${x}.wav`)), at = b.indexOf("data") + 8; for (let i = at; i + 1 < b.length; i += 2) b.writeInt16LE(Math.round(b.readInt16LE(i) / 100), i); const f = `${root}/target/desk-${x}.wav`; writeFileSync(f, b); return f; });
const none = Buffer.from(readFileSync(quiet[0]!)); none.fill(0, none.indexOf("data") + 8); writeFileSync(`${root}/target/desk-silence.wav`, none);
const player = Bun.spawn([`${root}/target/ask/cue-question.exe`, `${root}/checks/ask.ts`, `${root}/target/desk-silence.wav`, ...quiet], { stdin: "pipe", stdout: "ignore" }); process.on("exit", () => player.kill());
const ask = (n: number) => { player.stdin.write(`${n}\n`); player.stdin.flush(); };

for (let i = 0; !/ready/.test(readFileSync(log!, "utf8")); i++) { if (i > 600) { say("FAIL the speech model was not loaded in 60 s"); await end(1); } await Bun.sleep(100); }
say("screens:", screens.map((s, i) => `${named(i)} ${s[2]! - s[0]!}x${s[3]! - s[1]!} at ${s[0]},${s[1]}`).join(", ")); if (other < 0) { say("NOT RUN: only one screen"); await end(2); }
await tell("screens"); await until("screens"); await Bun.sleep(400);
const ids = JSON.parse(await panel.run(`JSON.stringify([...document.querySelectorAll("#panel .layer:not(.old) [data-act=screen]")].map((b) => [b.dataset.value, b.innerText]))`)) as string[][], rows = ids.filter((r) => r[0] !== "follow"); check("the list has Follow me and every screen", ids.length === screens.length + 1 && rows.length === screens.length, `${rows.length} screens`);
const id = { main: rows.find((r) => /Main screen,/.test(r[1]!))![0]!, other: rows.find((r) => !/Main screen,/.test(r[1]!))![0]! }, front = (which: "main" | "other") => tell("test-screens:" + JSON.stringify({ front: id[which] }));
await placed("the list", main); await front("main"); await act("screen", "follow"); await Bun.sleep(1500);
async function sizes(on: number) { const w: number[] = []; for (const s of ["small", "medium", "large"]) { await until("rest"); await tell(`size:${s}`); check(`${s}: the line is up`, await until("sample")); const a = await placed(s, on); if (a) w.push(a.h); await panel.shot(`${named(on)}-${s}`); } check("each size is higher than the one before", w.length === 3 && w[0]! < w[1]! && w[1]! < w[2]!, w.join(" < ")); await tell("size:medium"); await until("rest"); }
await sizes(main); ask(1); check("an answer comes", await until("answer"), await words()); const one = await words(); await placed("the answer", main); await panel.shot("main-answer");
await front("other"); let seen = await watch(1800); check("it is read where it came", seen.join() === "main", seen.join(" > "));
ask(2); const path = watch(9000); check("the next answer comes", await until("answer", one), await words()); await placed("it", other); await panel.shot("other-answer"); seen = await path; check("it goes over once", seen.filter((x) => x !== "hidden").join() === "main,other", seen.join(" > "));
for (let i = 0; i < 400 && (await state()) !== "rest"; i++) await Bun.sleep(100); await sizes(other); await front("main"); seen = await watch(2500); check("at rest it goes back", seen.at(-1) === "main", seen.join(" > "));
check("always hidden from capture", open === 0 && looks > 100, `${looks} looks, ${open} not hidden`); check("never in front of other apps", first === 0); say(bad ? `${bad} FAILED` : "PASS"); await end(bad ? 1 : 0);
