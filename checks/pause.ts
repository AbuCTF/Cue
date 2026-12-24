// pause.ts pause|answer|off|control   Run by pause.sh. pause: in the middle of the question. answer: right after Cue has understood it, while the answer is on its way.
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
const off = process.argv[2] === "off"; if (!off) writeFileSync(root + "/target/go", ""); const go = Date.now();
for (let i = 0; !/^ *[0-9.]+ +ready/m.test(log()); i++) { if (i > 600) stop("the speech model was never loaded"); await Bun.sleep(20); }
const ready = Date.now() - go; const late = process.argv[2] === "answer"; if (!off && !late) if (Date.now() - go < 8500) await Bun.sleep(8500 - (Date.now() - go)); // the question starts 6 s in and takes 3.5 s
// That the player has closed is no sign of old sound, so "nosound" with its name doesn't count.
const after = (from: number) => log().slice(from).split("\n").filter((l) => /heard:|"state":"(ask|answer|unknown|figure|more|offline|nosound|problem)"/.test(l) && !/"app":"[^"]+","state":"nosound"/.test(l));
if (off) {
  // The whole question is played while Cue is off.
  await Bun.sleep(1500); await menu(`__TAURI__.core.invoke("menu", { what: "off" })`); const from = log().length; await Bun.sleep(300); writeFileSync(root + "/target/go", ""); await Bun.sleep(13000);
  check("nothing is heard while it is off", after(from).length === 0, after(from).join(" | ").slice(0, 200));
  await menu(`__TAURI__.core.invoke("menu", { what: "off" })`); await Bun.sleep(5000);
  check("nor after it is on again", after(from).length === 0, after(from).join(" | ").slice(0, 200));
} else if (control) {
  for (let i = 0; i < 200 && !log().includes("heard:"); i++) await Bun.sleep(100);
  check("without a pause the question is heard", /heard:.*lights/i.test(log()), `ready ${ready} ms after the start of the recording`);
} else {
  if (late) { for (let i = 0; i < 1000 && !log().includes("heard:"); i++) await Bun.sleep(10); if (!log().includes("heard:")) stop("the question was never heard"); if (/"state":"(answer|unknown|figure)"/.test(log())) stop("the answer was there before the pause"); }
  else if (log().includes("heard:")) stop("the question was heard before the pause");
  await menu(`__TAURI__.core.invoke("menu", { what: "pause" })`); const from = log().length, took = await until("paused");
  check("Paused shows within 0.3 s", took <= 300, `after ${took} ms, pressed ${Date.now() - go} ms into the recording, ready at ${ready}`);
  await Bun.sleep(9000);
  check("nothing is heard and nothing comes up after it", after(from).length === 0, after(from).join(" | ").slice(0, 200));
  await menu(`__TAURI__.core.invoke("menu", { what: "pause" })`); check("Listen again is quick too", (await until("on")) <= 300); await Bun.sleep(4000);
  check("nothing from before comes afterwards", after(from).length === 0, after(from).join(" | ").slice(0, 200));
}
await menu(`void __TAURI__.core.invoke("menu", { what: "quit" })`); say(bad ? `${bad} FAILED` : "PASS"); process.exit(bad ? 1 : 0);
