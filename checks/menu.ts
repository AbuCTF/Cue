// Drives the menu of the real app through a local debugging port, with both windows off every monitor.
import { dlopen, JSCallback, ptr } from "bun:ffi";
import { mkdirSync, readFileSync } from "fs";
const pics = import.meta.dir + "/../target/pictures"; mkdirSync(pics, { recursive: true });
const t0 = Date.now(), say = (...a: any[]) => console.log(((Date.now() - t0) / 1000).toFixed(1).padStart(5), ...a);
async function connect(page: string) {
  let target: any;
  for (const end = Date.now() + 60000; !target && Date.now() < end; ) { // reading the key from WSL alone can take half a minute
    try { target = (await (await fetch("http://127.0.0.1:9377/json")).json()).find((x: any) => x.url.includes(page)); } catch {} await Bun.sleep(100); }
  const ws = new WebSocket(target.webSocketDebuggerUrl); await new Promise((r) => (ws.onopen = r));
  let id = 0; const open = new Map<number, (v: any) => void>();
  ws.onmessage = (m) => { const o = JSON.parse(m.data as string); if (o.id) { open.get(o.id)?.(o.result); open.delete(o.id); } else if (o.method === "Runtime.exceptionThrown") say(page, "PAGE ERROR", o.params.exceptionDetails.exception?.description ?? JSON.stringify(o.params.exceptionDetails).slice(0, 400)); };
  const send = (method: string, params = {}) => new Promise<any>((r) => { open.set(++id, r); ws.send(JSON.stringify({ id, method, params })); });
  await send("Runtime.enable");
  const run = async (expression: string) => (await send("Runtime.evaluate", { expression, returnByValue: true, awaitPromise: true })).result?.value;
  const shot = async (name: string) => Bun.write(`${pics}/${name}.png`, Buffer.from((await send("Page.captureScreenshot", { format: "png" })).data, "base64"));
  return { run, shot };
}
const panel = await connect("panel.html"), menu = await connect("menu.html");
let bad = 0;
const expect = (what: string, got: string, want: string) => { const ok = got.includes(want); bad += ok ? 0 : 1; say(ok ? "ok  " : "FAIL", what + ":", got); };
const view = async () => { await Bun.sleep(700); return (await panel.run(`document.querySelector("#panel .layer:not(.old)")?.innerText.replace(/\\n+/g, " / ")`)) || "(resting)"; };
const lines = async (name: string) => { await menu.run(`__TAURI__.core.invoke("menu", { what: "test-open" })`); await Bun.sleep(600); await menu.shot(name);
  return (await menu.run(`innerWidth + "x" + innerHeight + " " + document.querySelector("main").innerText.replace(/\\n+/g, " / ")`)); };
const pick = (label: string) => menu.run(`[...document.querySelectorAll("button:not([hidden])")].find((b) => b.innerText.startsWith(${JSON.stringify(label)})).click()`);
expect("setup screen", await view(), "Files for this meeting");
expect("menu in setup", await lines("menu-setup"), "Not listening yet");
await panel.run(`[...document.querySelectorAll("#panel button")].find((b) => b.innerText.includes("Start")).click()`);
// The panel shows nothing new until the speech model is loaded, so a Pause before then would only appear later.
for (let i = 0; !/^ *[0-9.]+ +ready/m.test(readFileSync(import.meta.dir + "/../target/menu.log", "utf8")); i++) {
  if (i > 300) { say("FAIL the speech model was not loaded within 30 s"); process.exit(1); }
  await Bun.sleep(100);
}
// At once, while what was heard during the loading is still piled up: a pause must not wait behind it.
const state = () => panel.run(`document.getElementById("panel").dataset.state`), until = async (want: string) => { const from = Date.now(); while ((await state()) !== want && Date.now() - from < 10000) await Bun.sleep(10); return Date.now() - from; };
for (const round of [1, 2, 3]) {
  await menu.run(`void __TAURI__.core.invoke("menu", { what: "pause" })`); const on = await until("paused");
  await menu.run(`void __TAURI__.core.invoke("menu", { what: "pause" })`); const off = await until("on");
  expect(`pause ${round} shows within 0.3 s`, `${on <= 300 && off <= 300 ? "yes" : "no"}, after ${on} ms, and gone after ${off} ms`, "yes");
}
expect("menu in a call", await lines("menu-call"), "Listening / Just started, 2 files / Answer, or more");
await pick("Pause"); expect("paused", await view(), "Paused. Not listening"); await panel.shot("paused");
expect("menu while paused", await lines("menu-paused"), "Listen again");
await pick("Listen again"); expect("listening again", await view(), "Listening"); await until("rest");
await lines("menu-keys"); await pick("Shortcuts"); expect("shortcuts", await view(), "Ctrl Alt Esc"); await panel.shot("shortcuts");

// Off and on, as the shortcut does it. Whether the panel is there is asked from Windows.
const u = dlopen("user32.dll", { EnumWindows: { args: ["ptr", "i64"], returns: "bool" }, IsWindowVisible: { args: ["u64"], returns: "i32" }, GetWindowRect: { args: ["u64", "ptr"], returns: "i32" }, GetWindowDisplayAffinity: { args: ["u64", "ptr"], returns: "i32" }, GetWindowTextW: { args: ["u64", "ptr", "i32"], returns: "i32" } }).symbols;
let count = 0; // windows of Cue that are there: the panel, and the menu while it is open
let seen = 0; // how often a window was there without being hidden from capture
function there() {
  const num = new Uint32Array(1), rect = new Int32Array(4), name = new Uint16Array(16); let n = 0;
  const each = new JSCallback((h: bigint) => {
    if (!u.IsWindowVisible(h) || String.fromCharCode(...name.slice(0, u.GetWindowTextW(h, ptr(name), 16))) !== "Cue") return true;
    u.GetWindowRect(h, ptr(rect)); if (rect[0]! > -5000) return true;
    u.GetWindowDisplayAffinity(h, ptr(num)); if (num[0] !== 17 && u.IsWindowVisible(h)) seen++;
    n++; return true;
  }, { args: ["u64", "i64"], returns: "bool" });
  u.EnumWindows(each.ptr, 0); each.close(); count = n; return n > 0;
}
const act = (what: string) => menu.run(`void __TAURI__.core.invoke("menu", { what: ${JSON.stringify(what)} })`);
const closed = () => menu.run(`__TAURI__.core.invoke("menu", { what: "close" })`); // or the menu itself would count as a window of Cue
const now = async (name: string) => { const t = await lines(name); await closed(); await Bun.sleep(200); return t; };
const yes = (what: string, ok: boolean, more = "") => expect(what, `${ok ? "yes" : "no"} ${more}`, "yes");
/** Waits until the panel is there or gone. -1 if that never happens. Also whether "Paused" could be seen before it was gone. */
const turn = async (want: boolean, ms = 3000) => { const from = Date.now(); let flash = false; while (there() !== want) { if (Date.now() - from > ms) return { took: -1, flash }; flash ||= !want && (await state()) === "paused" && Date.now() - from > 120; await Bun.sleep(5); } return { took: Date.now() - from, flash }; };
let t: Awaited<ReturnType<typeof turn>>;
await until("rest"); await closed(); await Bun.sleep(300); yes("the panel is there, and the menu has closed", there() && count === 1, `${count} window`); await lines("menu-open"); there(); yes("the menu opens", count === 2); await pick("Shortcuts"); await Bun.sleep(300); there(); yes("and closes after a click on a line", count === 1); await until("rest");
await act("off"); t = await turn(false); yes("off hides it at once", t.took >= 0 && t.took <= 300 && !t.flash, `after ${t.took} ms`); expect("and it says so in the menu", await now("menu-off"), "Off / Not listening");
await act("off"); t = await turn(true); yes("on brings it back", t.took >= 0 && t.took <= 300, `after ${t.took} ms`); expect("it says so", await view(), "Listening"); expect("and it listens", await now("menu-on"), "Listening /");
await act("hide"); t = await turn(false); yes("the menu hides it", t.took >= 0); expect("and it goes on listening", await now("menu-hidden-on"), "Listening");
await act("off"); t = await turn(true); yes("then the shortcut brings it back", t.took >= 0); expect("still listening", await now("menu-back"), "Listening");
await act("off"); await turn(false); await act("hide"); t = await turn(true); yes("off, then Show the panel", t.took >= 0); expect("it says Paused", await view(), "Paused. Not listening"); expect("and doesn't listen", await now("menu-shown"), "Listen again");
await act("off"); await turn(false); await act("pause"); t = await turn(true); yes("off, then Listen again shows it too", t.took >= 0); expect("and it listens", await now("menu-again"), "Listening");
await act("off"); await turn(false); await act("test-copied"); await Bun.sleep(300); await act("off"); t = await turn(true, 1500); yes("on while the screen is copied: not shown", t.took < 0);
await act("test-copied"); await Bun.sleep(2500); yes("nor afterwards by itself", !there()); expect("and it doesn't listen", await now("menu-copied"), "Listen again");
await act("off"); t = await turn(true); yes("the next press brings it back", t.took >= 0); expect("and it listens", await now("menu-uncopied"), "Listening");
await act("test-moved"); await Bun.sleep(1800); yes("the screen changed: it hides", !there()); await act("off"); t = await turn(true); yes("the shortcut brings it back", t.took >= 0); expect("still listening", await now("menu-moved"), "Listening");
await act("pause"); await until("paused"); await act("test-moved"); await Bun.sleep(1800); yes("the same while paused: it hides", !there()); await act("off"); t = await turn(true); yes("the shortcut brings it back", t.took >= 0); expect("it says Paused", await view(), "Paused. Not listening"); expect("and still doesn't listen", await now("menu-moved-paused"), "Listen again");
await act("pause"); await until("on"); yes("never seen without being hidden from capture", seen === 0);
await lines("menu-hide"); await pick("Hide, but keep listening"); expect("menu when hidden", await lines("menu-hidden"), "Show the panel");
{ const text = await now("menu-end"); yes("in a call it can be ended, and the files and the model wait until then", text.includes("End the call") && !text.includes("Files for this meeting") && !text.includes("Model"), text); }
await lines("menu-ending"); await pick("End the call"); await Bun.sleep(500); expect("after a call of a few seconds the files", await view(), "Files for this meeting"); await closed(); await Bun.sleep(200);
await act("off"); t = await turn(false); yes("in setup the shortcut only hides", t.took >= 0); await act("off"); t = await turn(true); yes("and shows", t.took >= 0); expect("still the files", await view(), "Files for this meeting");
await lines("menu-model"); await pick("Model"); expect("model", await view(), "Connect a model");
await lines("menu-files"); await pick("Files"); expect("back to files", await view(), "Files for this meeting");
await panel.run(`[...document.querySelectorAll("#panel button")].find((b) => b.innerText.includes("Start")).click()`);
expect("a second start", await view(), "(resting)"); expect("menu after it", await lines("menu-second"), "Listening");
say(bad ? `${bad} FAILED` : "PASS"); await pick("Quit"); process.exit(bad ? 1 : 0);
