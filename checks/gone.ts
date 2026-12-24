// gone.ts   Run by gone.sh.
import { readFileSync, writeFileSync } from "fs"; import { resolve } from "path";
const root = resolve(import.meta.dir + "/.."), t0 = Date.now(), say = (...a: any[]) => console.log(((Date.now() - t0) / 1000).toFixed(1).padStart(5), ...a); let bad = 0;
const check = (what: string, ok: boolean, more: any = "") => { bad += ok ? 0 : 1; say(ok ? "ok  " : "FAIL", what, more); };
const log = () => readFileSync(root + "/target/gone.log", "utf8"), players: any[] = [];
const done = (code: number) => { players.forEach((p) => p.kill()); process.exit(code); }, stop = (why: string) => { say("NOT RUN:", why); done(1); };
const play = (n: number) => { const p = Bun.spawn([root + "/target/player/cue-player.exe", root + "/target/quiet1.wav", root + "/target/go-" + n], { stdout: "ignore", stderr: "ignore" }); players.push(p); return p; };
let page: any; for (let i = 0; i < 300 && !page; i++) { try { page = await (await fetch("http://127.0.0.1:9377/json")).json(); page = ["panel.html", "menu.html"].every((n) => page.find((x: any) => x.url.includes(n))) ? page : null; } catch {} await Bun.sleep(100); }
if (!page) stop("Cue didn't open");
const connect = async (name: string) => { const ws = new WebSocket(page.find((x: any) => x.url.includes(name)).webSocketDebuggerUrl); await new Promise((r) => (ws.onopen = r)); let id = 0; const open = new Map<number, any>(); ws.onmessage = (m) => { const o = JSON.parse(m.data as string); open.get(o.id)?.(o.result); open.delete(o.id); };
  return async (expression: string) => (await new Promise<any>((r) => { open.set(++id, r); ws.send(JSON.stringify({ id, method: "Runtime.evaluate", params: { expression, returnByValue: true, awaitPromise: true } })); }))?.result?.value; };
const panel = await connect("panel.html"), menu = await connect("menu.html"), state = () => panel(`document.getElementById("panel").dataset.state`), words = async () => String(await panel(`document.querySelector("#panel .layer:not(.old)")?.innerText`)).replace(/\n+/g, " / ");
const until = async (want: string, ms = 10000) => { const from = Date.now(); while ((await state()) !== want && Date.now() - from < ms) await Bun.sleep(20); return (await state()) === want ? Date.now() - from : -1; };
const act = (what: string) => menu(`void __TAURI__.core.invoke("menu", { what: ${JSON.stringify(what)} })`);
const inMenu = async () => { await act("test-open"); await Bun.sleep(700); const t = String(await menu(`document.querySelector("main").innerText.replace(/\\n+/g, " / ")`)); await act("close"); return t; };
const views = () => (log().match(/"state":"nosound"/g) ?? []).length;

for (let i = 0; !/^ *[0-9.]+ +ready/m.test(log()); i++) { if (i > 600) stop("the speech model was never loaded"); await Bun.sleep(100); }
say("-- the app isn't open yet"); check("it says so", (await until("nosound", 3000)) >= 0 && /isn.t open/.test(await words()), await words());
let p = play(1), took = await until("rest"); check("it is found once it opens", took >= 0, `after ${took} ms`); check("the menu says Listening", (await inMenu()).startsWith("Listening"));

say("-- it closes"); let before = views(); p.kill(); await p.exited; took = await until("nosound"); check("it says so at once", took >= 0 && took < 1500, `after ${took} ms: ${await words()}`);
check("the menu too", /^Can.t hear the call.*isn.t open/.test(await inMenu()));
await Bun.sleep(27000); check("it stays up, and was sent only once", (await state()) === "nosound" && views() === before + 1, `${views() - before} times in 27 s`);
await act("pause"); check("Paused wins", (await until("paused", 1000)) >= 0); check("and afterwards shows nothing", (await until("rest", 8000)) >= 0); const mark = log().length; await act("pause"); took = await until("nosound", 2000); check("after Listen again it is back", took >= 0, `after ${took} ms, views: ${(log().slice(mark).match(/"state":"[a-z]+"/g) ?? []).join(" ")}`);

say("-- it comes back"); p = play(2); took = await until("rest"); check("the message goes away", took >= 0, `after ${took} ms`);
writeFileSync(root + "/target/go-2", ""); took = await until("answer", 25000); check("and Cue hears it again", took >= 0 && /21 months/.test(await words()), await words());
p.kill(); await p.exited; await Bun.sleep(1500); check("closing it doesn't cover the answer", (await state()) === "answer");
check("its name isn't in the log's own lines", !log().split("\n").some((l) => l.startsWith("sound:") && /player|bun/i.test(l)));
await Promise.race([act("quit"), Bun.sleep(500)]); say(bad ? `${bad} FAILED` : "PASS"); done(bad ? 1 : 0);
