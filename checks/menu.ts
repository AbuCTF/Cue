// Drives the menu of the real app through a local debugging port, with both windows off every monitor.
import { mkdirSync, readFileSync } from "fs";
const pics = import.meta.dir + "/../target/pictures"; mkdirSync(pics, { recursive: true });
const t0 = Date.now(), say = (...a: any[]) => console.log(((Date.now() - t0) / 1000).toFixed(1).padStart(5), ...a);
async function connect(page: string) {
  let target: any;
  for (let i = 0; i < 100 && !target; i++) { try { target = (await (await fetch("http://127.0.0.1:9377/json")).json()).find((x: any) => x.url.includes(page)); } catch {} await Bun.sleep(100); }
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
  await menu.run(`void __TAURI__.core.invoke("menu", { what: "pause" })`); const off = await until("rest");
  expect(`pause ${round} shows within 0.3 s`, `${on <= 300 && off <= 300 ? "yes" : "no"}, after ${on} ms, and gone after ${off} ms`, "yes");
}
expect("menu in a call", await lines("menu-call"), "Listening / Just started, 2 files / Answer, or more");
await pick("Pause"); expect("paused", await view(), "Paused. Not listening."); await panel.shot("paused");
expect("menu while paused", await lines("menu-paused"), "Listen again");
await pick("Listen again"); expect("listening again", await view(), "(resting)");
await lines("menu-keys"); await pick("Shortcuts"); expect("shortcuts", await view(), "Ctrl Alt Home"); await panel.shot("shortcuts");
await lines("menu-hide"); await pick("Hide the panel"); expect("menu when hidden", await lines("menu-hidden"), "Show the panel");
await pick("Files"); expect("files from a call", await view(), "Files for this meeting");
await lines("menu-model"); await pick("Model"); expect("model", await view(), "Connect a model");
await lines("menu-files"); await pick("Files"); expect("back to files", await view(), "Files for this meeting");
await panel.run(`[...document.querySelectorAll("#panel button")].find((b) => b.innerText.includes("Start")).click()`);
expect("a second start", await view(), "(resting)"); expect("menu after it", await lines("menu-second"), "Listening");
say(bad ? `${bad} FAILED` : "PASS"); await pick("Quit"); process.exit(bad ? 1 : 0);
