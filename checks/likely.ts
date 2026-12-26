// Run by likely.sh.
import { readFileSync, writeFileSync } from "fs";
import { dlopen, JSCallback, ptr } from "bun:ffi";
const root = import.meta.dir + "/..", t0 = Date.now(), say = (...a: any[]) => console.log(((Date.now() - t0) / 1000).toFixed(1).padStart(5), ...a); let bad = 0;
const check = (what: string, ok: boolean, more: any = "") => { bad += ok ? 0 : 1; say(ok ? "ok  " : "FAIL", what, more); };
let page: any; for (let i = 0; i < 700 && !page; i++) { try { page = ((await (await fetch("http://127.0.0.1:9377/json")).json()) as any[]).find((x) => x.url.includes("panel.html")); } catch {} await Bun.sleep(100); }
if (!page) { say("NOT RUN: Cue didn't open"); process.exit(1); }
const ws = new WebSocket(page.webSocketDebuggerUrl); await new Promise((r) => (ws.onopen = r)); let id = 0; const open = new Map<number, any>();
ws.onmessage = (m) => { const o = JSON.parse(m.data as string); if (o.id) { open.get(o.id)?.(o.result); open.delete(o.id); } else if (o.method === "Runtime.exceptionThrown") check("no error in the page", false, o.params.exceptionDetails.exception?.description); };
const send = (method: string, params = {}) => new Promise<any>((r) => { open.set(++id, r); ws.send(JSON.stringify({ id, method, params })); }); await send("Runtime.enable");
const run = async (expression: string) => (await send("Runtime.evaluate", { expression, returnByValue: true, awaitPromise: true }))?.result?.value;
const shot = async (name: string) => Bun.write(`${root}/target/pictures/${name}.png`, Buffer.from((await send("Page.captureScreenshot", { format: "png" })).data, "base64"));
const now = `document.querySelector("#panel .layer:not(.old)")`, state = () => run(`document.getElementById("panel").dataset.state`), act = (name: string, value = "") => `__TAURI__.core.invoke("act", { name: ${JSON.stringify(name)}, value: ${JSON.stringify(value)} })`;
const until = async (want: string, most = 5000) => { const from = Date.now(); while ((await state()) !== want) { if (Date.now() - from > most) return false; await Bun.sleep(10); } return true; };
const press = (label: string) => run(`[...${now}.querySelectorAll("button")].find((b) => b.innerText.includes(${JSON.stringify(label)})).click()`);
/** From the click to the frame after the last row is there, in ms. */
const opens = (file: string, rows: number) => run(`new Promise((done) => { const from = performance.now(), look = () => { const n = document.getElementById("panel").dataset.state === "facts" ? ${now}.querySelectorAll("li:not(.none)").length : 0; if (n === ${rows}) requestAnimationFrame(() => setTimeout(() => done(performance.now() - from))); else if (performance.now() - from > 5000) done(-1); else setTimeout(look, 1); }; const row = [...${now}.querySelectorAll("[data-act=facts]")].find((b) => b.dataset.value === ${JSON.stringify(file)}); row.focus(); row.click(); look(); })`);
const u = dlopen("user32.dll", { EnumWindows: { args: ["ptr", "i64"], returns: "bool" }, IsWindowVisible: { args: ["u64"], returns: "i32" }, GetWindowRect: { args: ["u64", "ptr"], returns: "i32" }, GetWindowTextW: { args: ["u64", "ptr", "i32"], returns: "i32" }, GetWindowDisplayAffinity: { args: ["u64", "ptr"], returns: "i32" }, GetWindowLongPtrW: { args: ["u64", "i32"], returns: "i64" } }).symbols;
function look() { const r = new Int32Array(4), name = new Uint16Array(16), aff = new Uint32Array(1); let found: any = null;
  const each = new JSCallback((h: any) => { if (!u.IsWindowVisible(h) || String.fromCharCode(...name.slice(0, u.GetWindowTextW(h, ptr(name), 16))) !== "Cue" || !u.GetWindowRect(h, ptr(r)) || r[0]! > -5000) return true;
    const got = u.GetWindowDisplayAffinity(h, ptr(aff)), style = Number(BigInt(u.GetWindowLongPtrW(h, -20)) & 0xffffffffn); found = { hidden: got !== 0 && aff[0] === 17, keys: (style & 0x08000000) === 0, size: `${r[2]! - r[0]!}x${r[3]! - r[1]!}` }; return false; }, { args: ["u64", "i64"], returns: "bool" });
  u.EnumWindows(each.ptr, 0); each.close(); return found; }

const SENTENCE = "We have never been sued by a customer.", saved = () => readFileSync(root + "/data/test/facts.json", "utf8"), text = () => run(`${now}.innerText.replace(/\\s+/g, " ")`), seen = () => { const l = look(); return !!l?.hidden; };
const wav = (name: string, change: (b: Buffer, at: number) => void) => { const b = Buffer.from(readFileSync(`${root}/checks/clips/17-none.wav`)); change(b, b.indexOf("data") + 8); writeFileSync(`${root}/target/${name}.wav`, b); return `${root}/target/${name}.wav`; };
const silence = wav("likely-silence", (b, at) => b.fill(0, at)), question = wav("likely-question", (b, at) => { for (let i = at; i + 1 < b.length; i += 2) b.writeInt16LE(Math.round(b.readInt16LE(i) / 100), i); });
const player = Bun.spawn([`${root}/target/ask/cue-question.exe`, `${root}/checks/ask.ts`, silence, question], { stdin: "pipe", stdout: "ignore" }); process.on("exit", () => player.kill());
const wait = async (what: () => Promise<any>, seconds: number) => { const from = Date.now(); for (;;) { if (await what()) return (Date.now() - from) / 1000; if (Date.now() - from > seconds * 1000) return -1; await Bun.sleep(50); } };
const count = (part: string) => run(`${now}.querySelectorAll(".part.${part} li").length`), last = async () => { say(bad ? `${bad} FAILED` : "PASS"); run(`__TAURI__.core.invoke("menu", { what: "quit" })`); await Bun.sleep(700); process.exit(bad ? 1 : 0); };

if (!(await until("files", 20000))) { say("NOT RUN: no files"); process.exit(1); }
await Bun.sleep(800); check("the files don\u2019t know the answer yet", !/sued/i.test(saved()));
await run(`${now}.querySelector("[data-act=likely]")?.click()`); check("the page opens from the files", await until("likely")); await Bun.sleep(400);
await run(`${now}.querySelector("#who").value = "a bank that may buy"; 0`); await press("Find questions"); await Bun.sleep(300); check("it says that it is working", /about ten seconds/.test(await text()));
let took = await wait(async () => (await count("gaps")) + (await count("shown")) > 0 || (await run(`!!${now}.querySelector(".hint .flag")`)), 60); const gaps = await count("gaps"), shown = await count("shown");
check("up to twelve questions, and at least eight", gaps + shown >= 8 && gaps + shown <= 12, `${gaps} without and ${shown} with an answer, after ${took.toFixed(1)} s`); check("hidden from capture", seen()); await shot("likely-1");
if (!gaps) { say("LOOK  no gap this time, so nothing can be filled. Run it again"); bad++; await last(); }
const fill = (what: string) => run(`(() => { const li = ${now}.querySelector(".gaps li.gap"); if (li.querySelector(".answer").hidden) li.querySelector("button.note").click(); li.querySelector("input").value = ${JSON.stringify(what)}; li.querySelector("[data-act=fill]").click(); })()`);
await fill("Yes"); await Bun.sleep(700); check("one word is refused, and it says why", /whole sentence/i.test(await text()) && !saved().includes("Yes\""));
await fill(SENTENCE); check("a sentence is taken", (await wait(async () => /Added to Your notes/.test(await text()), 5)) >= 0); await shot("likely-2"); check("and saved like the facts of a file", saved().includes(SENTENCE));
await press("Back"); await until("files"); await Bun.sleep(500); check("it is under Your notes", /Your notes/.test(await text()), (await text()).slice(0, 160));
const ready = () => run(`(() => { const b = [...${now}.querySelectorAll("button")].find((b) => b.innerText.includes("Start")); return !!b && !b.disabled; })()`);
took = await wait(ready, 40); check("a call can start", took >= 0, took < 0 ? await text() : `after ${took.toFixed(1)} s`);
await press("Start"); await wait(async () => / ready/.test(readFileSync(root + "/target/likely.log", "utf8")), 40); await Bun.sleep(2500);
const from = Date.now(); player.stdin.write("1\n"); player.stdin.flush(); took = await wait(async () => ["answer", "unknown"].includes(await state()), 20); await Bun.sleep(700); const said = await text();
check("the call answers with that sentence", /never been sued/i.test(said) && /Your notes/.test(said), `after ${((Date.now() - from) / 1000 - 0.7).toFixed(1)} s: ${said}`); check("hidden from capture", seen()); await shot("likely-3");
await run(`__TAURI__.core.invoke("menu", { what: "end" })`); check("back to the files", await until("files", 8000)); await Bun.sleep(700);
await run(`[...${now}.querySelectorAll("[data-act=facts]")].find((b) => b.innerText.includes("Your notes")).click()`); check("Your notes opens", await until("facts")); await Bun.sleep(500); check("with the sentence", (await text()).includes(SENTENCE)); await shot("likely-4");
await run(`${now}.querySelector("[data-act=drop]").click()`); await Bun.sleep(500); if ((await state()) === "facts") await run(`${now}.querySelector("[data-act=drop]")?.click()`);
check("taken away: the files again, without Your notes", (await until("files")) && (await Bun.sleep(600), !/Your notes/.test(await text()))); check("and gone from the saved facts", !/sued/i.test(saved()));
// A sentence that says something else than the files is asked about, like two files that disagree.
await wait(() => run(`!!${now}.querySelector("[data-act=likely]")`), 40); /* not while the files are compared */ await run(`${now}.querySelector("[data-act=likely]")?.click()`); await until("likely"); await run(`${act("fill", "How many customers do you have?\nWe have 512 paying customers.")}; 0`); check("a sentence against the files is saved", (await wait(async () => /512/.test(saved()), 5)) >= 0);
await press("Back"); await until("files"); took = await wait(async () => /disagree/.test(await text()), 40); check("and Cue asks which is right", took >= 0, took < 0 ? await text() : `after ${took.toFixed(1)} s: ${(await text()).match(/Your files disagree.{0,120}/)?.[0]}`); await shot("likely-5");
const log = readFileSync(root + "/target/likely.log", "utf8").split("\n").filter((l) => /"state":"(likely|facts)"/.test(l)); check("the log has the page only by its name", log.length > 0 && log.every((l) => l.length < 60), `${log.length} lines`);
await last();
