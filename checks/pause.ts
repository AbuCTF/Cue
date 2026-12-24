// pause.ts pause|control   Run by pause.sh.
import { readFileSync, writeFileSync } from "fs";
const root = import.meta.dir + "/..", control = process.argv[2] === "control", t0 = Date.now();
const say = (...a: any[]) => console.log(((Date.now() - t0) / 1000).toFixed(1).padStart(5), ...a); let bad = 0;
const check = (what: string, ok: boolean, more: any = "") => { bad += ok ? 0 : 1; say(ok ? "ok  " : "FAIL", what, more); };
const log = () => readFileSync(root + "/target/pause.log", "utf8"), stop = (why: string) => { say("NOT RUN:", why); process.exit(1); };
let page: any; for (let i = 0; i < 300 && !page; i++) { try { page = await (await fetch("http://127.0.0.1:9377/json")).json(); page = page.find((x: any) => x.url.includes("panel.html")) && page.find((x: any) => x.url.includes("menu.html")) ? page : null; } catch {} await Bun.sleep(100); }
if (!page) stop("Cue didn't open");
const connect = async (name: string) => { const ws = new WebSocket(page.find((x: any) => x.url.includes(name)).webSocketDebuggerUrl); await new Promise((r) => (ws.onopen = r)); let id = 0; const open = new Map<number, any>(); ws.onmessage = (m) => { const o = JSON.parse(m.data as string); open.get(o.id)?.(o.result); open.delete(o.id); };
  return async (expression: string) => (await new Promise<any>((r) => { open.set(++id, r); ws.send(JSON.stringify({ id, method: "Runtime.evaluate", params: { expression, returnByValue: true, awaitPromise: true } })); }))?.result?.value; };
const panel = await connect("panel.html"), menu = await connect("menu.html"), state = () => panel(`document.getElementById("panel").dataset.state`);
const until = async (want: string) => { const from = Date.now(); while ((await state()) !== want && Date.now() - from < 10000) await Bun.sleep(10); return Date.now() - from; };
for (let i = 0; !log().includes("sound: listening"); i++) { if (i > 300) stop("Cue never got to listening"); await Bun.sleep(50); }
writeFileSync(root + "/target/go", ""); const go = Date.now();
for (let i = 0; !/^ *[0-9.]+ +ready/m.test(log()); i++) { if (i > 600) stop("the speech model was never loaded"); await Bun.sleep(20); }
const ready = Date.now() - go; if (Date.now() - go < 9200) await Bun.sleep(9200 - (Date.now() - go)); // the question starts 6 s in and takes 3.5 s
if (control) {
  for (let i = 0; i < 200 && !log().includes("heard:"); i++) await Bun.sleep(100);
  check("without a pause the question is heard", /heard:.*lights/i.test(log()), `ready ${ready} ms after the start of the recording`);
} else {
  if (log().includes("heard:")) stop("the question was heard before the pause");
  await menu(`__TAURI__.core.invoke("menu", { what: "pause" })`); const from = log().length, took = await until("paused");
  check("Paused shows within 0.3 s", took <= 300, `after ${took} ms, pressed ${Date.now() - go} ms into the recording, ready at ${ready}`);
  await Bun.sleep(9000); const after = () => log().slice(from).split("\n").filter((l) => /heard:|"state":"(ask|answer|unknown|figure|more|offline|nosound|problem)"/.test(l));
  check("nothing is heard and nothing comes up after it", after().length === 0, after().join(" | ").slice(0, 200));
  await menu(`__TAURI__.core.invoke("menu", { what: "pause" })`); check("Listen again is quick too", (await until("rest")) <= 300); await Bun.sleep(4000);
  check("nothing from before comes afterwards", after().length === 0, after().join(" | ").slice(0, 200));
}
await menu(`void __TAURI__.core.invoke("menu", { what: "quit" })`); say(bad ? `${bad} FAILED` : "PASS"); process.exit(bad ? 1 : 0);
