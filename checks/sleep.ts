// Run by sleep.sh.
import { dlopen, JSCallback, ptr } from "bun:ffi";
import { readFileSync, writeFileSync } from "fs";
const root = import.meta.dir + "/..", t0 = Date.now(), say = (...a: any[]) => console.log(((Date.now() - t0) / 1000).toFixed(1).padStart(5), ...a); let bad = 0;
const check = (what: string, ok: boolean, more: any = "") => { bad += ok ? 0 : 1; say(ok ? "ok  " : "FAIL", what, more); };
const log = () => readFileSync(root + "/target/sleep.log", "utf8"), stop = (why: string) => { say("NOT RUN:", why); process.exit(1); };
let pages: any; for (let i = 0; i < 300 && !pages; i++) { try { const j = await (await fetch("http://127.0.0.1:9377/json")).json() as any[]; pages = ["panel.html", "menu.html"].every((n) => j.some((x) => x.url.includes(n))) ? j : null; } catch {} await Bun.sleep(100); }
if (!pages) stop("Cue didn't open");
const connect = async (name: string) => { const ws = new WebSocket(pages.find((x: any) => x.url.includes(name)).webSocketDebuggerUrl); await new Promise((r) => (ws.onopen = r)); let id = 0; const open = new Map<number, any>(); ws.onmessage = (m) => { const o = JSON.parse(m.data as string); open.get(o.id)?.(o.result); open.delete(o.id); };
  return async (expression: string) => (await new Promise<any>((r) => { open.set(++id, r); ws.send(JSON.stringify({ id, method: "Runtime.evaluate", params: { expression, returnByValue: true, awaitPromise: true } })); }))?.result?.value; };
const panel = await connect("panel.html"), menu = await connect("menu.html"), act = (what: string) => menu(`__TAURI__.core.invoke("menu", { what: "${what}" })`);
const state = () => panel(`document.getElementById("panel").dataset.state`), until = async (want: string, most = 10000) => { const from = Date.now(); while ((await state()) !== want) { if (Date.now() - from > most) return -1; await Bun.sleep(10); } return Date.now() - from; };

const u = dlopen("user32.dll", { EnumWindows: { args: ["ptr", "i64"], returns: "bool" }, IsWindowVisible: { args: ["u64"], returns: "i32" }, GetWindowRect: { args: ["u64", "ptr"], returns: "i32" }, GetWindowTextW: { args: ["u64", "ptr", "i32"], returns: "i32" }, GetWindowDisplayAffinity: { args: ["u64", "ptr"], returns: "i32" },
  GetWindowRgnBox: { args: ["u64", "ptr"], returns: "i32" }, WindowFromPoint: { args: ["i64"], returns: "u64" }, GetAncestor: { args: ["u64", "u32"], returns: "u64" }, GetWindowLongPtrW: { args: ["u64", "i32"], returns: "i64" }, GetForegroundWindow: { args: [], returns: "u64" } }).symbols;
/** The panel, if it is there: shown, wide, and a "Cue" window. */
function find() {
  const rect = new Int32Array(4), name = new Uint16Array(16), aff = new Uint32Array(1); let found: any = null;
  const each = new JSCallback((h: any) => { if (u.IsWindowVisible(h) && String.fromCharCode(...name.slice(0, u.GetWindowTextW(h, ptr(name), 16))) === "Cue" && u.GetWindowRect(h, ptr(rect)) && rect[0]! < -5000) { u.GetWindowDisplayAffinity(h, ptr(aff)); found = { hidden: aff[0] === 17 }; return false; } return true; }, { args: ["u64", "i64"], returns: "bool" });
  u.EnumWindows(each.ptr, 0); each.close(); return found;
}
const last = (from: number) => [...log().slice(from).matchAll(/"state":"([a-z]+)"/g)].map((m) => m[1]).join(" ");
if ((await until("rest", 20000)) < 0) stop("the call never began");
for (let i = 0; !/^ *[0-9.]+ +ready/m.test(log()); i++) { if (i > 600) stop("the speech model was never loaded"); await Bun.sleep(50); }
await Bun.sleep(2500);
let from = log().length; await act("test-woke"); let took = await until("on", 3000); check("woken: it says that it listens", took >= 0, `after ${took} ms`); await Bun.sleep(300);
check("the sound was opened anew", log().slice(from).includes("sound: listening")); check("the panel is there and hidden from capture", find()?.hidden === true); await until("rest", 6000);
await act("pause"); await until("paused"); await Bun.sleep(21000); from = log().length; await act("test-woke"); await Bun.sleep(1500); check("woken while paused: still paused", last(from) === "paused" && !log().slice(from).includes("sound: listening"), last(from)); await act("pause"); await until("on"); await until("rest", 6000);

// All of Cue stands still, as in sleep. Only this one process, by its number, and it goes on in any case.
const pid = Number(new TextDecoder().decode(Bun.spawnSync(["powershell.exe", "-NoProfile", "-Command", "(Get-NetTCPConnection -LocalPort 9377 -State Listen).OwningProcess | % { (Get-CimInstance Win32_Process -Filter \"ProcessId=$_\").ParentProcessId }"]).stdout).trim());
const k = dlopen("kernel32.dll", { OpenProcess: { args: ["u32", "i32", "u32"], returns: "u64" }, CloseHandle: { args: ["u64"], returns: "i32" }, QueryFullProcessImageNameW: { args: ["u64", "u32", "ptr", "ptr"], returns: "i32" } }).symbols, n = dlopen("ntdll.dll", { NtSuspendProcess: { args: ["u64"], returns: "i32" }, NtResumeProcess: { args: ["u64"], returns: "i32" } }).symbols;
const h = k.OpenProcess(0x0800 | 0x1000, 0, pid), path = new Uint16Array(300), len = new Uint32Array([300]); k.QueryFullProcessImageNameW(h, 0, ptr(path), ptr(len)); const program = String.fromCharCode(...path.slice(0, len[0]));
if (!/\\Cue\\target\\.*cue\.exe$/i.test(program)) stop(`process ${pid} isn't the Cue under test`);
await Bun.sleep(19000); // so the message from before is long over
from = log().length; n.NtSuspendProcess(h); try { await Bun.sleep(12000); } finally { n.NtResumeProcess(h); k.CloseHandle(h); }
took = await until("on", 3000); check("after 12 seconds asleep, without any message: it says that it listens", took >= 0 && log().slice(from).includes("the PC was asleep"), `after ${took} ms`); await Bun.sleep(1000);
check("the sound was opened anew, and nothing is wrong", log().slice(from).includes("sound: listening") && !last(from).includes("nosound"), last(from));
// The main monitor is another one for a moment.
await act("test-moved"); await Bun.sleep(2500); check("another monitor right after waking: nothing is shown", !find()); await act("test-moved"); await Bun.sleep(2500); check("the old one is back: so is the panel, by itself", find()?.hidden === true);
writeFileSync(root + "/target/go", ""); took = await until("answer", 25000); check("and it answers", took >= 0, `${took} ms after the recording was started`);
await Promise.race([act("quit").catch(() => {}), Bun.sleep(500)]); say(bad ? `${bad} FAILED` : "PASS"); process.exit(bad ? 1 : 0);
