// second.ts <process to listen to>   Run by second.sh. Never takes the keyboard or the mouse. What is visible is asked from Windows.
import { dlopen, JSCallback, ptr } from "bun:ffi";
import { readFileSync, writeFileSync } from "fs";
const u = dlopen("user32.dll", {
  EnumWindows: { args: ["ptr", "i64"], returns: "bool" }, GetWindowThreadProcessId: { args: ["u64", "ptr"], returns: "u32" }, IsWindowVisible: { args: ["u64"], returns: "i32" },
  GetWindowRect: { args: ["u64", "ptr"], returns: "i32" }, GetWindowDisplayAffinity: { args: ["u64", "ptr"], returns: "i32" }, GetForegroundWindow: { args: [], returns: "u64" }, GetWindowTextW: { args: ["u64", "ptr", "i32"], returns: "i32" },
}).symbols;
const root = import.meta.dir + "/..", exe = root + "/" + (process.env.CUE_EXE ?? "target/debug/cue.exe"), listen = process.argv[2]!;
const t0 = Date.now(), say = (...a: any[]) => console.log(((Date.now() - t0) / 1000).toFixed(1).padStart(5), ...a);
let bad = 0, exposed = 0, front = 0; const check = (what: string, ok: boolean, more: any = "") => { bad += ok ? 0 : 1; say(ok ? "ok  " : "FAIL", what, more); };
/** Processes that show a window called Cue, far to the side where only tests are. */
function showing() {
  const pids = new Set<number>(), num = new Uint32Array(1), rect = new Int32Array(4), name = new Uint16Array(16);
  const each = new JSCallback((h: bigint) => {
    if (!u.IsWindowVisible(h) || String.fromCharCode(...name.slice(0, u.GetWindowTextW(h, ptr(name), 16))) !== "Cue") return true;
    u.GetWindowRect(h, ptr(rect)); if (rect[0]! > -5000) return true;
    // Read again: a window that is being hidden just now is neither.
    u.GetWindowDisplayAffinity(h, ptr(num)); if (num[0] !== 17 && u.IsWindowVisible(h)) exposed++;
    if (h === u.GetForegroundWindow()) front++;
    u.GetWindowThreadProcessId(h, ptr(num)); pids.add(num[0]!); return true;
  }, { args: ["u64", "i64"], returns: "bool" });
  u.EnumWindows(each.ptr, 0); each.close(); return pids;
}
async function connect(page: string) {
  let target: any;
  for (let i = 0; i < 400 && !target; i++) { try { target = (await (await fetch("http://127.0.0.1:9377/json")).json()).find((x: any) => x.url.includes(page)); } catch {} await Bun.sleep(100); }
  if (!target) { say("NOT RUN: Cue didn't open"); process.exit(1); }
  const ws = new WebSocket(target.webSocketDebuggerUrl); await new Promise((r) => (ws.onopen = r));
  let id = 0; const open = new Map<number, (v: any) => void>();
  ws.onmessage = (m) => { const o = JSON.parse(m.data as string); open.get(o.id)?.(o.result); open.delete(o.id); };
  return async (expression: string) => (await new Promise<any>((r) => { open.set(++id, r); ws.send(JSON.stringify({ id, method: "Runtime.evaluate", params: { expression, returnByValue: true, awaitPromise: true } })); }))?.result?.value;
}
const panel = await connect("panel.html"), menu = await connect("menu.html");
const cue = (what: string) => menu(`void __TAURI__.core.invoke("menu", { what: ${JSON.stringify(what)} })`);
const state = () => panel(`document.getElementById("panel").dataset.state`), words = () => panel(`document.querySelector("#panel .layer:not(.old)")?.innerText`);
const log = () => readFileSync(root + "/target/second.log", "utf8");
const until = async (want: string, ms: number) => { const from = Date.now(); while (Date.now() - from < ms) { if ((await state()) === want) return true; await Bun.sleep(30); } return false; };
const start = (quit: number) => { const env: any = { ...process.env, CUE_QUIT: String(quit) }; delete env.DEEPINFRA_API_KEY; return Bun.spawn([exe, "--app", listen], { env, cwd: root, stdout: "ignore", stderr: "pipe" }); };
/** A second start. What the panel showed until the second Cue had ended, and whether it was visible at the end. */
async function again() {
  const from = Date.now(), p = start(20), seen: string[] = []; let own = false, ended = -1, first = -1, visible = false;
  p.exited.then(() => (ended = Date.now() - from));
  while (Date.now() - from < 9000 && (ended < 0 || Date.now() - from < 4500)) {
    const s = await state(), w = showing(); own ||= w.has(p.pid); visible = [...w].some((x) => x !== p.pid);
    if (s !== seen.at(-1)) seen.push(s); if (s === "open" && first < 0) { first = Date.now() - from; say("     it says:", await words()); }
    await Bun.sleep(25);
  }
  if (ended < 0) p.kill();
  const text = await new Response(p.stderr).text();
  check("the second one ends by itself, without a window", ended >= 0 && p.exitCode === 0 && !own && text.includes("already open"), `after ${ended} ms, code ${p.exitCode}`);
  return { seen, first, visible };
}
const ready = () => /^ *[0-9.]+ +ready/m.test(log());
let r: Awaited<ReturnType<typeof again>>;
for (let i = 0; i < 100 && !log().includes("sound: listening"); i++) await Bun.sleep(50);
if (!process.env.SKIP_LOADING) {
  say("-- in a call, while the speech model is still loading");
  if (ready()) check("it was still loading", false, "so this wasn't tried");
  else { r = await again(); check("the line comes and goes again", r.seen.join() === "rest,open,rest" && r.visible, `${r.seen.join(" > ")}, after ${r.first} ms`); }
}
for (let i = 0; !(log().includes("sound: listening") && ready()); i++) { if (i > 600) { say("NOT RUN: Cue never got to listening"); process.exit(1); } await Bun.sleep(100); }
await Bun.sleep(1500);

say("-- at rest during a call"); r = await again();
check("the line comes and goes again", r.seen.join() === "rest,open,rest" && r.visible, `${r.seen.join(" > ")}, after ${r.first} ms`);

if (process.env.ONLY_START) { await cue("quit"); say(bad ? `${bad} FAILED` : "PASS"); process.exit(bad ? 1 : 0); }

say("-- while an answer is showing"); writeFileSync(root + "/target/go", "");
if (await until("answer", 40000)) { const before = await words(); r = await again(); check("the answer stays", r.seen.join() === "answer" && (await words()) === before && r.visible, r.seen.join(" > ")); }
else check("there was an answer", false, "so this wasn't tried. Look at the connection first");
await until("rest", 40000);

say("-- hidden by the person"); await cue("hide"); await Bun.sleep(400); check("it is hidden", showing().size === 0); r = await again();
check("it is back, with the line", r.visible && r.seen.includes("open"), r.seen.join(" > "));

say("-- while paused"); await cue("pause"); await until("paused", 2000); check("the pause line goes away by itself", await until("rest", 9000)); r = await again();
check("it says Paused, never the new line", r.seen.includes("paused") && !r.seen.includes("open"), r.seen.join(" > "));
await cue("pause"); await until("rest", 9000);

say("-- hidden because the screen changed"); await cue("test-moved"); await Bun.sleep(1800); check("it is hidden", showing().size === 0); r = await again();
check("it stays hidden, and there is no line", !r.visible && !r.seen.includes("open"), r.seen.join(" > "));
await cue("hide"); await Bun.sleep(500); check("bringing it back on purpose works", showing().size === 1);

say("-- on the files screen, hidden"); await cue("files"); await until("files", 5000); await cue("hide"); await Bun.sleep(400); check("it is hidden", showing().size === 0); r = await again();
check("the files screen is back, unchanged", r.visible && r.seen.join() === "files", r.seen.join(" > "));

say("-- the first one is just closing"); await cue("quit"); const from = Date.now(), p = start(12); let up = -1, over = false; p.exited.then(() => (over = true));
while (Date.now() - from < 40000 && up < 0 && !over) { if (showing().has(p.pid)) up = Date.now() - from; await Bun.sleep(25); }
check("the new one opens", up >= 0, `after ${up} ms`); while (!over && Date.now() - from < 60000) await Bun.sleep(100); if (!over) p.kill();
check("and closes", over && p.exitCode === 0, `code ${p.exitCode}`);
check("never in front of other apps", front === 0, `${front} looks`); check("always hidden from capture", exposed === 0, `${exposed} looks`);
say(bad ? `${bad} FAILED` : "PASS"); process.exit(bad ? 1 : 0);
