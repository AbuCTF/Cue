// The display rules in the real app, off every monitor. Windows' displays stay as they are: Cue only acts as if they had changed
// ("test-copied" and "test-moved" in main.rs). What is visible is asked from Windows. Never takes the keyboard or the mouse.
import { dlopen, JSCallback, ptr } from "bun:ffi";
import { readFileSync } from "fs";
const u = dlopen("user32.dll", {
  EnumWindows: { args: ["ptr", "i64"], returns: "bool" }, GetWindowThreadProcessId: { args: ["u64", "ptr"], returns: "u32" }, IsWindowVisible: { args: ["u64"], returns: "i32" },
  GetWindowRect: { args: ["u64", "ptr"], returns: "i32" }, GetWindowDisplayAffinity: { args: ["u64", "ptr"], returns: "i32" }, GetForegroundWindow: { args: [], returns: "u64" },
  IsWindow: { args: ["u64"], returns: "i32" }, GetWindowTextW: { args: ["u64", "ptr", "i32"], returns: "i32" },
}).symbols;
const PORT = 9377, log = process.argv[2]!;
const t0 = Date.now(), say = (...a: any[]) => console.log(((Date.now() - t0) / 1000).toFixed(1).padStart(5), ...a);
async function connect(page: string) {
  let target: any;
  for (let i = 0; i < 300 && !target; i++) { try { target = (await (await fetch(`http://127.0.0.1:${PORT}/json`)).json()).find((x: any) => x.url.includes(page)); } catch {} await Bun.sleep(100); }
  const ws = new WebSocket(target.webSocketDebuggerUrl); await new Promise((r) => (ws.onopen = r));
  let id = 0; const open = new Map<number, (v: any) => void>();
  ws.onmessage = (m) => { const o = JSON.parse(m.data as string); open.get(o.id)?.(o.result); open.delete(o.id); };
  return async (expression: string) => (await new Promise<any>((r) => { open.set(++id, r); ws.send(JSON.stringify({ id, method: "Runtime.evaluate", params: { expression, returnByValue: true, awaitPromise: true } })); }))?.result?.value;
}
const menu = await connect("menu.html"), panel = await connect("panel.html");
const pid = Number(readFileSync(process.argv[3]!, "utf8"));
// Cue's own two windows that are visible now. The menu is the one that is 218, 235 or 268 wide, by its size and before scaling.
let front = 0, exposedLooks = 0;
function look() {
  const seen = { panel: false, menu: false };
  const num = new Uint32Array(1), rect = new Int32Array(4), name = new Uint16Array(16);
  const each = new JSCallback((h: bigint) => {
    u.GetWindowThreadProcessId(h, ptr(num));
    if (num[0] !== pid || !u.IsWindowVisible(h)) return true;
    const n = u.GetWindowTextW(h, ptr(name), 16);
    if (String.fromCharCode(...name.slice(0, n)) !== "Cue") return true;
    num[0] = 0; const got = u.GetWindowDisplayAffinity(h, ptr(num)), there = u.IsWindowVisible(h); // Windows drops the setting once a window is hidden, and it may have closed since the question above
    if (got !== 1 || num[0] !== 17) { u.GetWindowRect(h, ptr(rect)); say(`-- a look without "hidden": answer ${got ? num[0] : "none"}, ${there ? "still visible" : "just hidden"}, ${rect[2]! - rect[0]!}x${rect[3]! - rect[1]!}`); if (there) exposedLooks++; }
    if (h === u.GetForegroundWindow()) front++;
    u.GetWindowRect(h, ptr(rect));
    const [w, high] = [rect[2]! - rect[0]!, rect[3]! - rect[1]!];
    if (w >= 218 && w <= 672 && high > 300) seen.menu = true; else seen.panel = true;
    return true;
  }, { args: ["u64", "i64"], returns: "bool" });
  u.EnumWindows(each.ptr, 0); each.close();
  return seen;
}
let bad = 0;
const check = (what: string, ok: boolean, more = "") => { bad += ok ? 0 : 1; say(ok ? "ok  " : "FAIL", what, more); };
/** Looks for `ms` and says whether it was always (or never) so. */
async function during(ms: number, what: "panel" | "menu") { let yes = 0, no = 0; const end = Date.now() + ms; while (Date.now() < end) { look()[what] ? yes++ : no++; await Bun.sleep(20); } return { yes, no }; }
async function until(what: "panel" | "menu", want: boolean, ms: number) { const from = Date.now(); while (Date.now() - from < ms) { if (look()[what] === want) return Date.now() - from; await Bun.sleep(20); } return -1; }
const say2cue = (what: string) => menu(`void __TAURI__.core.invoke("menu", { what: ${JSON.stringify(what)} })`);
const openMenu = async () => { await say2cue("test-open"); await Bun.sleep(700); return String(await menu(`document.querySelector("main").innerText.replace(/\\n+/g, " / ")`)); };
const pick = (label: string) => menu(`[...document.querySelectorAll("button:not([hidden])")].find((b) => b.innerText.startsWith(${JSON.stringify(label)})).click()`);
const LINE = "Hidden: the screen changed";

for (let i = 0; !/ready/.test(readFileSync(log, "utf8")); i++) { if (i > 600) { say("FAIL the speech model was not loaded in 60 s"); process.exit(1); } await Bun.sleep(100); }
await Bun.sleep(1500);
check("in a call the panel is shown", (await until("panel", true, 3000)) >= 0);
let text = await openMenu(); check("the menu opens", look().menu); check("without the line", !text.includes(LINE), text);

say("-- as if a display were duplicated");
await say2cue("test-copied"); let ms = await until("panel", false, 2000); check("the panel goes", ms >= 0, `after ${ms} ms`);
await openMenu(); check("the menu doesn't open", !look().menu);
await say2cue("pause"); let d = await during(2500, "panel"); check("something new on the panel doesn't show it", d.yes === 0, `${d.no} looks`);
await say2cue("pause");
await say2cue("test-copied"); ms = await until("panel", true, 4000); check("it comes back by itself, 1 s after the end", ms >= 750 && ms < 2000, `after ${ms} ms`); // Cue looks every 200 ms, and the second counts from its last look
text = await openMenu(); check("still without the line", look().menu && !text.includes(LINE));

say("-- as if the main monitor were another one, during a call");
await say2cue("test-moved"); ms = await until("panel", false, 2000); check("the panel goes", ms >= 0, `after ${ms} ms`);
await say2cue("pause"); d = await during(4000, "panel"); check("it stays away, also with something new on it", d.yes === 0, `${d.no} looks`);
text = await openMenu(); check("the menu opens and says why", look().menu && text.includes(LINE), text);
await pick("Show the panel"); ms = await until("panel", true, 2000); check("Show the panel brings it back", ms >= 0, `after ${ms} ms`);
d = await during(3000, "panel"); check("and it stays", d.no === 0, `${d.yes} looks`);
text = await openMenu(); check("the line is gone", look().menu && !text.includes(LINE) && text.includes("Hide the panel"), text); await say2cue("pause"); // it goes on

say("-- back to the first monitor counts as another change");
await say2cue("test-moved"); d = (await Bun.sleep(400), await during(2500, "panel")); check("the panel stays away again", d.yes === 0, `${d.no} looks`);
await openMenu(); await pick("Show the panel"); check("and comes back", (await until("panel", true, 2000)) >= 0);
await say2cue("test-moved"); await Bun.sleep(400); await say2cue("pause"); d = await during(2000, "panel"); check("Pause doesn't bring it back", d.yes === 0, `${d.no} looks`);
await say2cue("pause"); ms = await until("panel", true, 2000); check("going on does, because Cue never listens unseen", ms >= 0, `after ${ms} ms`);
await say2cue("test-moved"); await Bun.sleep(1500); await openMenu(); await pick("Show the panel"); await until("panel", true, 2000);

say("-- the same without a call");
await say2cue("files"); await Bun.sleep(1000);
await say2cue("test-moved"); ms = await until("panel", false, 1000); check("the files screen goes for a moment", ms >= 0, `after ${ms} ms`);
ms = await until("panel", true, 4000); check("and comes back by itself", ms >= 0, `after ${ms} ms`);
text = await openMenu(); check("without the line", !text.includes(LINE), text);
check("the files screen is still there", String(await panel(`document.querySelector("#panel .layer:not(.old)")?.innerText`)).includes("Files for this meeting"));
check("never in front of other apps", front === 0, `${front} looks`); check("always hidden from capture", exposedLooks === 0, `${exposedLooks} looks`);
say(bad ? `${bad} FAILED` : "PASS"); await openMenu(); await pick("Quit"); process.exit(bad ? 1 : 0);
