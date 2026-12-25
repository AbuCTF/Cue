// Run by picker.sh, on the desktop that apart.py makes. No names of files or folders are read.
import { dlopen, JSCallback, ptr } from "bun:ffi";
const u = dlopen("user32.dll", { EnumWindows: { args: ["ptr", "i64"], returns: "bool" }, GetWindowThreadProcessId: { args: ["u64", "ptr"], returns: "u32" }, IsWindow: { args: ["u64"], returns: "i32" }, IsWindowVisible: { args: ["u64"], returns: "i32" }, GetWindowRect: { args: ["u64", "ptr"], returns: "i32" }, GetWindowDisplayAffinity: { args: ["u64", "ptr"], returns: "i32" }, GetClassNameW: { args: ["u64", "ptr", "i32"], returns: "i32" }, PostMessageW: { args: ["u64", "u32", "u64", "i64"], returns: "i32" }, GetThreadDesktop: { args: ["u32"], returns: "u64" }, GetUserObjectInformationW: { args: ["u64", "i32", "ptr", "u32", "ptr"], returns: "i32" } }).symbols;
const k = dlopen("kernel32.dll", { GetCurrentThreadId: { args: [], returns: "u32" } }).symbols;
const text = new Uint16Array(128), num = new Uint32Array(1), rect = new Int32Array(4), read = (n: number) => String.fromCharCode(...text.slice(0, n));
u.GetUserObjectInformationW(u.GetThreadDesktop(k.GetCurrentThreadId()), 2, ptr(text), 256, ptr(num)); if (!read(num[0]! / 2 - 1).startsWith("cue-check-")) { console.log("NOT RUN: this isn't the desktop of its own. Use checks/picker.sh"); process.exit(1); }
const real = process.argv[2] === "real", root = import.meta.dir + "/..", exe = root + "/target/picker/cue.exe", t0 = Date.now(); let bad = 0;
const say = (...a: any[]) => console.log(((Date.now() - t0) / 1000).toFixed(1).padStart(5), ...a), check = (what: string, ok: boolean, more: any = "") => { bad += ok ? 0 : 1; say(ok ? "ok  " : "FAIL", what, more); };
let app: any, looks = 0, open = 0; const seen = new Set<string>(), bare = new Set<string>();
/** Cue's visible windows: the panel's visible or not, and the picker. Each is asked whether it is hidden from capture. */
function look() { const now = { panel: false, picker: 0n };
  const each = new JSCallback((h: any) => { u.GetWindowThreadProcessId(h, ptr(num)); if (num[0] !== app.pid || !u.IsWindowVisible(h)) return true; const kind = read(u.GetClassNameW(h, ptr(text), 64)); u.GetWindowRect(h, ptr(rect)); num[0] = 0;
    const got = u.GetWindowDisplayAffinity(h, ptr(num)), helper = kind === "Tao Thread Event Target"; if (!got && !u.IsWindow(h)) return true; looks++; const what = `${kind} ${rect[2]! - rect[0]!}x${rect[3]! - rect[1]!}`; seen.add(what);
    if (num[0] !== 17 && !helper) { open++; bare.add(what); } if (kind === "#32770") now.picker = BigInt(h); else if (!helper) now.panel = true; return true; }, { args: ["u64", "i64"], returns: "bool" });
  u.EnumWindows(each.ptr, 0); each.close(); return now; }
const rest = async (ms: number) => { const end = Date.now() + ms; let picker = 0, panel = 0; while (Date.now() < end) { const x = look(); picker += x.picker ? 1 : 0; panel += x.panel ? 1 : 0; await Bun.sleep(15); } return { picker, panel }; };
const until = async (what: (x: ReturnType<typeof look>) => boolean, ms: number) => { const from = performance.now(); while (performance.now() - from < ms) { if (what(look())) return performance.now() - from; await Bun.sleep(5); } return -1; };
async function connect(page: string) { let t: any; for (let i = 0; i < 300 && !t; i++) { try { t = (await (await fetch("http://127.0.0.1:9377/json")).json()).find((x: any) => x.url.includes(page)); } catch {} await rest(50); } if (!t) throw new Error("Cue didn't open");
  const ws = new WebSocket(t.webSocketDebuggerUrl); await new Promise((r) => (ws.onopen = r)); let id = 0; const open = new Map<number, any>(); ws.onmessage = (m) => { const o = JSON.parse(m.data as string); open.get(o.id)?.(o.result); open.delete(o.id); };
  return async (expression: string) => (await new Promise<any>((r) => { open.set(++id, r); ws.send(JSON.stringify({ id, method: "Runtime.evaluate", params: { expression, returnByValue: true, awaitPromise: true } })); }))?.result?.value; }
async function start(key: string | undefined) { const env: any = { ...process.env, DEEPINFRA_API_KEY: key, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: "--remote-debugging-port=9377 --remote-debugging-address=127.0.0.1" }; for (const x of Object.keys(env)) if (x.startsWith("CUE_") || env[x] === undefined) delete env[x];
  if (!real) env.CUE_QUIT = "90"; app = Bun.spawn([exe], { env, cwd: root + "/target/picker", stdout: "ignore", stderr: "ignore" }); return [await connect("panel.html"), await connect("menu.html")] as const; }
const state = (panel: any) => panel(`document.getElementById("panel").dataset.state`), wait = async (panel: any, want: string) => { for (let i = 0; i < 100; i++) { if ((await state(panel)) === want) return true; await rest(50); } return false; };
const add = (panel: any) => panel(`document.querySelector("#panel .layer:not(.old) [data-act=add]").click()`), row = (panel: any) => panel(`document.querySelector("#panel .layer:not(.old)").innerText.includes("Choosing files")`);
const tell = (menu: any, what: string) => menu(`void __TAURI__.core.invoke("menu", { what: ${JSON.stringify(what)} })`);
const end = async (menu: any) => { const from = Date.now(); await tell(menu, "quit"); while (app.exitCode === null && Date.now() - from < 8000) await rest(50); check("Cue ends", app.exitCode === 0, `code ${app.exitCode} after ${Date.now() - from} ms`); };

if (real) { const [panel, menu] = await start(undefined); check("without a key it asks for one", await wait(panel, "key")); await rest(2000); await end(menu); await Bun.sleep(1500); }
const [panel, menu] = await start("made-up"); if (!(await wait(panel, "files"))) { say("NOT RUN: the files didn't come"); app.kill(); process.exit(1); } await rest(1500);
await add(panel); let ms = await until((x) => !!x.picker, 8000); check("the picker opens", ms >= 0, `${ms.toFixed(0)} ms after the click`); let d = await rest(3000); check("and stays", d.picker > 100, `${d.picker} looks`);
if (real) { u.PostMessageW(look().picker as any, 0x10, 0 as any, 0 as any); ms = await until((x) => !x.picker, 3000); check("it closes", ms >= 0); check("the files are still there", (await rest(500)).panel > 0 && (await state(panel)) === "files" && !(await row(panel))); }
else {
  say("-- as if a display were duplicated while it is open");
  await tell(menu, "test-copied"); ms = await until((x) => !x.picker && !x.panel, 3000); check("picker and panel go at once", ms >= 0 && ms < 600, `after ${ms.toFixed(0)} ms`); d = await rest(1500); check("and stay away", d.picker + d.panel === 0, `${d.picker} and ${d.panel} looks`);
  await add(panel); d = await rest(1500); check("no picker opens meanwhile", d.picker === 0, `${d.picker} looks`);
  await tell(menu, "test-copied"); ms = await until((x) => x.panel, 4000); check("the files come back after it", ms >= 0 && !(await row(panel)), `after ${ms.toFixed(0)} ms`); d = await rest(1000); check("the picker doesn't come back by itself", d.picker === 0);
  await add(panel); check("it can be opened again", (await until((x) => !!x.picker, 8000)) >= 0); await rest(800);
  say("-- as if the displays had changed while it is open");
  await tell(menu, "test-moved"); ms = await until((x) => !x.picker, 3000); check("the picker goes at once", ms >= 0 && ms < 600, `after ${ms.toFixed(0)} ms`); await tell(menu, "test-moved"); await rest(2500);
  await add(panel); check("it opens once more", (await until((x) => !!x.picker, 8000)) >= 0); await rest(500);
}
await end(menu); check("every window hidden from capture, always", open === 0 && looks > 200, `${looks} looks, not hidden ${open}${bare.size ? ": " + [...bare].join(", ") : ""}`); say("windows: " + [...seen].join(", ")); say(bad ? `${bad} FAILED` : "PASS"); process.exit(bad ? 1 : 0);
