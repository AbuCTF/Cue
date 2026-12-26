// Run by apps.sh.
import { dlopen, JSCallback, ptr } from "bun:ffi";
import { readFileSync, writeFileSync } from "fs";
const root = import.meta.dir + "/..", t0 = Date.now(), say = (...a: any[]) => console.log(((Date.now() - t0) / 1000).toFixed(1).padStart(5), ...a); let bad = 0;
const check = (what: string, ok: boolean, more: any = "") => { bad += ok ? 0 : 1; say(ok ? "ok  " : "FAIL", what, more); };
const log = () => readFileSync(root + "/target/apps.log", "utf8"), stop = (why: string) => { say("NOT RUN:", why); process.exit(1); };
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
import { existsSync, rmSync } from "fs";
const v = dlopen("user32.dll", { MonitorFromPoint: { args: ["i64", "u32"], returns: "u64" }, GetMonitorInfoW: { args: ["u64", "ptr"], returns: "i32" }, GetDpiForWindow: { args: ["u64"], returns: "u32" }, SetProcessDpiAwarenessContext: { args: ["i64"], returns: "i32" } }).symbols; v.SetProcessDpiAwarenessContext(-4n);
/** The panel: where it is without the test's shift, in pixels, and what its window allows. */
function look() {
  const rect = new Int32Array(4), name = new Uint16Array(16), aff = new Uint32Array(1), cut = new Int32Array(4); let found: any = null;
  const each = new JSCallback((h: any) => { if (u.IsWindowVisible(h) && String.fromCharCode(...name.slice(0, u.GetWindowTextW(h, ptr(name), 16))) === "Cue" && u.GetWindowRect(h, ptr(rect)) && rect[0]! < -5000) {
    u.GetWindowDisplayAffinity(h, ptr(aff)); u.GetWindowRgnBox(h, ptr(cut)); const style = Number(BigInt(u.GetWindowLongPtrW(h, -20)) & 0xffffffffn), dpi = v.GetDpiForWindow(h), s = (x: number) => Math.ceil((x * dpi) / 96);
    found = { left: rect[0]! + 9000 + cut[0]! + s(8), right: rect[0]! + 9000 + cut[2]! - s(8), top: rect[1], width: cut[2]! - cut[0]!, hidden: aff[0] === 17, through: (style & 0x20) !== 0, never: (style & 0x08000000) !== 0, s, front: BigInt(u.GetForegroundWindow()) === BigInt(h) }; return false; } return true; }, { args: ["u64", "i64"], returns: "bool" });
  u.EnumWindows(each.ptr, 0); each.close(); return found;
}
const player = root + "/target/player/cue-player.exe", wav = root + "/target/quiet1.wav", play = (go: number) => Bun.spawn([player, go === 2 ? wav.replace("quiet1", "quiet2") : wav, `${root}/target/go-${go}`], { stdout: "ignore", stderr: "ignore" });
const samples = root + "/data/samples/", mine = ["app", "places"].filter((f) => !existsSync(samples + f)), clean = () => mine.forEach((f) => rmSync(samples + f, { force: true })); process.on("exit", clean);
const act2 = (name: string, value = "") => panel(`__TAURI__.core.invoke("act", { name: "${name}", value: ${JSON.stringify(value)} })`);
/** Only our own player's row and how many others there are. */
const rows = async () => JSON.parse(await panel(`JSON.stringify([...document.querySelectorAll("#panel .layer:not(.old) .apps button")].map((b) => [b.children[1].innerText, b.children[2].innerText, b.ariaCurrent === "true", b.dataset.value]))`)) as [string, string, boolean, string][];
const ours = async () => { const all = await rows(), at = all.findIndex((r) => /cue-player\.exe$/.test(r[3])); return { at, n: all.length, row: all[at], first: all[0] }; };
const press = (label: string) => panel(`[...document.querySelectorAll("#panel button")].find((b) => b.innerText.includes("${label}")).click()`);

if ((await until("files", 20000)) < 0) stop("no files screen"); await Bun.sleep(700);
const said = () => panel(`document.querySelector("#panel .layer:not(.old) .from b .give")?.innerText`), named = await said(); check("the files screen names the app", !!named && !/Everything/.test(named), "");
const list = async () => { await press("Change"); const page = await until("call", 3000); await Bun.sleep(400); await press("Listen to"); return page >= 0 && (await until("listen", 3000)) >= 0; }, files = async () => { const page = await until("call", 2000); await act2("back"); return page >= 0 && (await until("files", 2000)) >= 0; };
check("Change opens the page, and that the list", await list()); await Bun.sleep(500); let o = await ours(), l = look(); check("the chosen app is in it, ticked, though it isn't open", o.at === 1 && o.row![1] === "Not open" && o.row![2], `${o.n - 2} others`); check("it can be clicked, hidden from capture", l.hidden && !l.through && !l.never);
const p1 = play(1); await Bun.sleep(500); writeFileSync(root + "/target/go-1", ""); const played = Date.now(); let state2 = ""; for (let i = 0; i < 40 && state2 !== "Playing now"; i++) { await Bun.sleep(100); state2 = (await ours()).row?.[1] ?? ""; } check("it opens and plays: the list says so by itself", state2 === "Playing now", state2);
await press("Everything"); check("Everything: back to the page, and from there to the files", (await files()) && /Everything/.test(await said())); await list(); await Bun.sleep(500); o = await ours(); check("Everything is ticked now", o.first![2] === true && o.at > 0 && !o.row![2]);
await act2("app", o.row![3]); await files(); check("picked: the files screen names it again", (await said()) === named); check("and it is saved", existsSync(samples + "app"));
await act2("app", "made up"); check("an id that isn't in the list changes nothing", (await said()) === named);

await press("Start"); if ((await until("rest")) < 0) stop("the call never began"); for (let i = 0; !/^ *[0-9.]+ +ready/m.test(log()); i++) { if (i > 600) stop("the speech model was never loaded"); await Bun.sleep(50); }
await act("listen"); check("in a call, from the menu", (await until("listen", 3000)) >= 0); await Bun.sleep(300); l = look(); check("it can be clicked, but never has the keyboard", l.hidden && !l.through && l.never && !l.front);
await act2("back"); check("Back", (await until("rest", 2000)) >= 0); await Bun.sleep(200); check("clicks pass through again", look().through);
await Bun.sleep(Math.max(0, played + 18000 - Date.now())); await until("rest", 40000); await Bun.sleep(500); // the recording from before the call has ended, and what it may have brought up is gone
await act("listen"); await until("listen", 3000); const from = Date.now(); let other = ""; while (Date.now() - from < 32000 && (other = await state()) === "listen") await Bun.sleep(50); const closed = Date.now() - from; check("forgotten, it closes by itself", other === "rest" && closed > 23000 && closed < 28000, `after ${closed} ms, then ${other}`);
p1.kill(); if ((await until("nosound", 4000)) < 0) check("the app has closed, and it says so", false); await act("listen"); await until("listen", 3000); const p2 = play(2); await Bun.sleep(1500); writeFileSync(root + "/target/go-2", "");
const got = await until("answer", 25000); check("an answer takes the list's place", got >= 0, `after ${got} ms`); await act2("back"); await Bun.sleep(300); check("and Back does nothing then", (await state()) === "answer"); await Bun.sleep(300); check("nothing passes through the list any more", look().through);
check("no name of an app is in the log", (log().match(/"state":"listen".*/g) ?? []).every((x) => x === '"state":"listen"}') && !/"apps"/.test(log()));

// Beside a sharing bar.
const info = new Int32Array(10); info[0] = 40; v.GetMonitorInfoW(v.MonitorFromPoint(0n, 1), ptr(info)); const middle = (info[1]! + info[3]!) / 2; l = look(); const off = l.s(336), wide = (info[3]! - info[1]!) / l.s(1000) * 1000;
if (wide / 2 - 486 < 300) say("     this screen is too narrow for the sides, so that part wasn't tried"); else {
  const near = async (what: string, side: string) => { await Bun.sleep(700); const p = look(), edge = side === "right" ? p.left - (middle + off) : p.right - (middle - off); check(`${side}, ${what}: the edge beside the bar is where it belongs`, Math.abs(edge) <= 1 && p.top === info[2] && p.hidden && p.through, `${edge} px off, ${p.width} wide`); };
  check("in the middle at first", Math.abs((l.left + l.right) / 2 - middle) <= 1, `${(l.left + l.right) / 2 - middle}`);
  await act("test-right"); await near("an answer", "right"); await act("pause"); await until("paused"); await near("paused", "right"); await act("keys"); await until("keys"); await near("the shortcuts", "right"); await act("test-right"); await near("pressed once more", "right");
  await act("off"); await Bun.sleep(300); await act("off"); await until("on"); await near("off and on", "right"); check("it is remembered", /"right"/.test(readFileSync(samples + "places", "utf8")));
  await act("test-left"); await Bun.sleep(700); l = look(); check("one step back is the middle", Math.abs((l.left + l.right) / 2 - middle) <= 1); await act("test-left"); await near("one more", "left"); await act("keys"); await until("keys"); await near("the shortcuts", "left");
  await act("files"); await until("files"); await Bun.sleep(700); l = look(); check("the files are in the middle, whatever the side", Math.abs((l.left + l.right) / 2 - middle) <= 1 && !l.through); await press("Start"); await until("rest"); await near("the next call", "left"); await act("test-right"); await Bun.sleep(300);
}
p2.kill(); await Promise.race([act("quit").catch(() => {}), Bun.sleep(500)]); say(bad ? `${bad} FAILED` : "PASS"); process.exit(bad ? 1 : 0);
