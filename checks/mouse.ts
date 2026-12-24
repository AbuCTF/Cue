// Run by mouse.sh.
import { dlopen, JSCallback, ptr } from "bun:ffi";
import { readFileSync, writeFileSync } from "fs";
const root = import.meta.dir + "/..", t0 = Date.now(), say = (...a: any[]) => console.log(((Date.now() - t0) / 1000).toFixed(1).padStart(5), ...a); let bad = 0;
const check = (what: string, ok: boolean, more: any = "") => { bad += ok ? 0 : 1; say(ok ? "ok  " : "FAIL", what, more); };
const log = () => readFileSync(root + "/target/mouse.log", "utf8"), stop = (why: string) => { say("NOT RUN:", why); process.exit(1); };
let pages: any; for (let i = 0; i < 300 && !pages; i++) { try { const j = await (await fetch("http://127.0.0.1:9377/json")).json() as any[]; pages = ["panel.html", "menu.html"].every((n) => j.some((x) => x.url.includes(n))) ? j : null; } catch {} await Bun.sleep(100); }
if (!pages) stop("Cue didn't open");
const connect = async (name: string) => { const ws = new WebSocket(pages.find((x: any) => x.url.includes(name)).webSocketDebuggerUrl); await new Promise((r) => (ws.onopen = r)); let id = 0; const open = new Map<number, any>(); ws.onmessage = (m) => { const o = JSON.parse(m.data as string); open.get(o.id)?.(o.result); open.delete(o.id); };
  const send = (method: string, params = {}) => new Promise<any>((r) => { open.set(++id, r); ws.send(JSON.stringify({ id, method, params })); });
  return Object.assign(async (expression: string) => (await send("Runtime.evaluate", { expression, returnByValue: true, awaitPromise: true }))?.result?.value,
    { shot: async (name: string) => Bun.write(`${root}/target/pictures/${name}.png`, Buffer.from((await send("Page.captureScreenshot", { format: "png" })).data, "base64")) }); };
const panel = await connect("panel.html"), menu = await connect("menu.html"), act = (what: string) => menu(`__TAURI__.core.invoke("menu", { what: "${what}" })`);
const state = () => panel(`document.getElementById("panel").dataset.state`), until = async (want: string, most = 10000) => { const from = Date.now(); while ((await state()) !== want) { if (Date.now() - from > most) return -1; await Bun.sleep(10); } return Date.now() - from; };

const u = dlopen("user32.dll", { EnumWindows: { args: ["ptr", "i64"], returns: "bool" }, IsWindowVisible: { args: ["u64"], returns: "i32" }, GetWindowRect: { args: ["u64", "ptr"], returns: "i32" }, GetWindowTextW: { args: ["u64", "ptr", "i32"], returns: "i32" }, GetWindowDisplayAffinity: { args: ["u64", "ptr"], returns: "i32" },
  GetWindowRgnBox: { args: ["u64", "ptr"], returns: "i32" }, WindowFromPoint: { args: ["i64"], returns: "u64" }, GetAncestor: { args: ["u64", "u32"], returns: "u64" }, GetWindowLongPtrW: { args: ["u64", "i32"], returns: "i64" }, GetForegroundWindow: { args: [], returns: "u64" } }).symbols;
/** The panel: shown, wide, and a "Cue" window. The menu is hidden whenever this is asked. */
function find() {
  const rect = new Int32Array(4), name = new Uint16Array(16); let found: any = null;
  const each = new JSCallback((h: any) => { if (u.IsWindowVisible(h) && String.fromCharCode(...name.slice(0, u.GetWindowTextW(h, ptr(name), 16))) === "Cue" && u.GetWindowRect(h, ptr(rect)) && rect[0]! < -5000) { found = { h: BigInt(h), rect: [...rect] }; return false; } return true; }, { args: ["u64", "i64"], returns: "bool" });
  u.EnumWindows(each.ptr, 0); each.close(); return found;
}
/** Who gets a click at 20 x 8 points of what is there of the panel: how many of them the panel would get. */
function clicks() {
  const p = find(); if (!p) return null;
  const cut = new Int32Array(4), aff = new Uint32Array(1); u.GetWindowRgnBox(p.h, ptr(cut)); u.GetWindowDisplayAffinity(p.h, ptr(aff));
  const [w, h] = [cut[2]! - cut[0]!, cut[3]! - cut[1]!]; let mine = 0, all = 0;
  for (let i = 0; i < 20; i++) for (let j = 0; j < 8; j++) {
    const x = p.rect[0] + cut[0]! + Math.floor(((i + 0.5) * w) / 20), y = p.rect[1] + cut[1]! + Math.floor(((j + 0.5) * h) / 8);
    all++; if (BigInt(u.GetAncestor(u.WindowFromPoint((BigInt(y) << 32n) | (BigInt(x) & 0xffffffffn)), 2)) === p.h) mine++;
  }
  const style = Number(BigInt(u.GetWindowLongPtrW(p.h, -20)) & 0xffffffffn);
  return { mine, all, size: `${w}x${h}`, hidden: aff[0] === 17, never: (style & 0x08000000) !== 0, front: BigInt(u.GetForegroundWindow()) === p.h };
}
const through = (what: string) => { const c = clicks(); check(`${what}: everything passes through`, !!c && c.mine === 0 && c.hidden && c.never && !c.front, c ? `${c.size}, the panel gets ${c.mine} of ${c.all}, hidden from capture ${c.hidden}, never the keyboard ${c.never}` : "no panel"); };
const takes = (what: string) => { const c = clicks(); check(`${what}: it can be clicked`, !!c && c.mine === c.all && c.hidden && !c.never, c ? `${c.size}, the panel gets ${c.mine} of ${c.all}, hidden from capture ${c.hidden}` : "no panel"); };
const press = (label: string) => panel(`[...document.querySelectorAll("#panel button")].find((b) => b.innerText.includes("${label}")).click()`);

if ((await until("files", 20000)) < 0) stop("no files screen"); await Bun.sleep(700); takes("files"); await panel.shot("app-files");
await press("Start"); if ((await until("rest")) < 0) stop("the call never began"); through("right after Start listening");
for (let i = 0; !/^ *[0-9.]+ +ready/m.test(log()); i++) { if (i > 600) stop("the speech model was never loaded"); await Bun.sleep(50); }
await Bun.sleep(600); through("at rest");
await act("copy"); check("nothing to copy yet", (await until("copied", 1000)) >= 0 && (await panel(`document.querySelector("#panel .layer:not(.old)").innerText`)).includes("Nothing to copy yet") && !log().includes("copied:")); await until("rest");
await act("pause"); await until("paused"); await Bun.sleep(600); through("paused"); await act("pause"); await until("on"); await Bun.sleep(600); through("listening again");
await act("keys"); await until("keys"); await Bun.sleep(600); through("shortcuts");
writeFileSync(root + "/target/go", "");
if ((await until("ask", 20000)) >= 0) through("a question"); else say("     the question itself was never up");
if ((await until("answer", 20000)) < 0) stop("no answer came"); through("an answer, at once"); await Bun.sleep(700); through("an answer"); await panel.shot("app-answer"); const up = await panel(`document.querySelector("#panel .layer:not(.old)").innerText`);
let from = log().length; await act("copy"); check("it says Copied", (await until("copied", 1000)) >= 0); through("copied"); await Bun.sleep(300); await panel.shot("app-copied"); const line = log().slice(from).match(/^copied: (.*)$/m)?.[1] ?? "";
check("what is up was copied, with its source", /21 months.*\(deck.*\)$/.test(line) && up.includes(line.slice(0, 20)), JSON.stringify(line));
const back = await until("answer", 3000); check("the answer comes back", back > 800 && back < 2200 && (await panel(`document.querySelector("#panel .layer:not(.old)").innerText`)) === up, `after ${back} ms`);
for (let i = 0; i < 40 && (await state()) !== "more"; i++) { await act("test-more"); await Bun.sleep(400); }
await Bun.sleep(600); through("the longer answer"); await panel.shot("app-longer"); from = log().length; await act("copy"); await Bun.sleep(300); say("     from the longer answer:", log().slice(from).match(/^copied: (.*)$/m)?.[1]); await until("more", 3000);
await act("test-back"); await until("lost"); await Bun.sleep(600); through("where was I"); await panel.shot("app-lost");
await act("off"); await Bun.sleep(400); check("off: it is gone", !find()); await act("off"); await until("on"); through("on again, at once"); await Bun.sleep(600); through("on again");
await act("test-moved"); await Bun.sleep(1600); check("the screen changed: it is gone", !find()); await act("off"); await Bun.sleep(500); through("brought back after that"); await act("test-moved"); await Bun.sleep(1600); await act("hide"); await Bun.sleep(500); through("and after changing back");
await until("rest", 5000); from = log().length; await act("copy"); await Bun.sleep(300); check("with the panel empty it is the last answer", /21 months/.test(log().slice(from).match(/^copied: (.*)$/m)?.[1] ?? ""));
const solid = () => panel(`getComputedStyle(document.getElementById("panel")).getPropertyValue("--solid").trim()`), at = Number(await solid());
await act("test-down"); await Bun.sleep(200); const less = Number(await solid()); await act("test-up"); await Bun.sleep(200); check("fainter by one step, and stronger again", less < at && Number(await solid()) === at, `${at}, ${less}, ${await solid()}`);
await act("files"); await until("files"); await Bun.sleep(700); takes("back to the files");
await press("Start"); await until("rest"); through("the second call, at once"); from = log().length; await Bun.sleep(400); await act("copy"); await Bun.sleep(300); check("a new call has nothing to copy", !log().slice(from).includes("copied: "));
await act("model"); await until("key"); await Bun.sleep(700); takes("the key screen");
await Promise.race([act("quit").catch(() => {}), Bun.sleep(500)]); say(bad ? `${bad} FAILED` : "PASS"); process.exit(bad ? 1 : 0);
