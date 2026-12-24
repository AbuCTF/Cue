// Run by facts.sh.
import { dlopen, JSCallback, ptr } from "bun:ffi";
const root = import.meta.dir + "/..", t0 = Date.now(), say = (...a: any[]) => console.log(((Date.now() - t0) / 1000).toFixed(1).padStart(5), ...a); let bad = 0;
const check = (what: string, ok: boolean, more: any = "") => { bad += ok ? 0 : 1; say(ok ? "ok  " : "FAIL", what, more); };
let page: any; for (let i = 0; i < 200 && !page; i++) { try { page = ((await (await fetch("http://127.0.0.1:9377/json")).json()) as any[]).find((x) => x.url.includes("panel.html")); } catch {} await Bun.sleep(100); }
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

if (!(await until("files"))) { say("NOT RUN: no files"); process.exit(1); }
await Bun.sleep(1000);
const counts = await run(`JSON.stringify([...${now}.querySelectorAll("[data-act=facts]")].map((b) => b.innerText.replace(/\\s+/g, " ")))`); check("both files can be opened", JSON.parse(counts).length === 2, counts);
const first = await opens("regions.pdf", 400); await Bun.sleep(700); const w = look(); check("400 facts are there at once", first > 0 && first < 500, `${first?.toFixed(0)} ms after the click`); await shot("facts-400");
check("hidden from capture, and it takes the keyboard", w?.hidden && w.keys, JSON.stringify(w)); const size = await run(`(() => { const p = document.getElementById("panel"); return p.offsetWidth + "x" + p.offsetHeight + " in " + innerWidth + "x" + innerHeight; })()`); const [pw, ph, iw, ih] = size.match(/\d+/g).map(Number); check("it fits its window", pw <= iw && ph <= ih && ph <= 526, size);
check("in the file's order, with the page", await run(`(() => { const l = [...${now}.querySelectorAll("li:not(.none)")]; return l[0].innerText.includes("Region 1 ") && l[399].innerText.includes("Region 400 ") && l[399].innerText.includes("page 50"); })()`));
const typed = await run(`new Promise((done) => { const i = ${now}.querySelector("input"), from = performance.now(); i.value = "15763"; i.dispatchEvent(new Event("input", { bubbles: true })); requestAnimationFrame(() => setTimeout(() => done(JSON.stringify([performance.now() - from, [...${now}.querySelectorAll("li:not(.none)")].filter((x) => !x.hidden).length])))); })`); check("a number is found while typing", JSON.parse(typed)[1] === 1 && JSON.parse(typed)[0] < 200, typed);
const holds = () => run(`document.activeElement.id || document.activeElement.dataset.value || document.activeElement.tagName`); check("the search box is ready for typing", (await holds()) === "find", await holds());
await run(`(() => { const b = [...${now}.querySelectorAll("button")].find((b) => b.innerText.includes("Back")); b.focus(); b.click(); })()`); check("Back shows the files", await until("files")); await Bun.sleep(600); check("and the keyboard is on the same file", (await holds()) === "regions.pdf", await holds());
const times: number[] = []; for (let i = 0; i < 5; i++) { times.push(await opens("regions.pdf", 400)); await Bun.sleep(350); await press("Back"); await until("files"); await Bun.sleep(350); } check("and again, five times", times.every((t) => t > 0 && t < 500), times.map((t) => t.toFixed(0)).join(", ") + " ms");
check("a file with one fact", (await opens("small.md", 1)) > 0); await Bun.sleep(300); await press("Back"); await until("files"); await Bun.sleep(300);
// A file is added and the list opened right after: what happens to the files meanwhile waits.
await run(`${act("test-add", "C:/nowhere/missing.pdf")}; ${act("facts", "regions.pdf")}; 0`); check("the list opens beside a file being read", await until("facts")); let away = 0; for (const end = Date.now() + 4000; Date.now() < end; await Bun.sleep(20)) away += (await state()) === "facts" ? 0 : 1; check("and stays, whatever happens to the files", away === 0, `${away} looks`);
await press("Back"); await until("files"); await Bun.sleep(500); const after = await run(`${now}.innerText.replace(/\\s+/g, " ")`); check("after it the files are up to date", /missing\.pdf Can.t open this file/.test(after), after.slice(0, 160));
await run(`${act("back")}; 0`); await Bun.sleep(500); check("Back without a list changes nothing", (await state()) === "files");
say(bad ? `${bad} FAILED` : "PASS"); run(`__TAURI__.core.invoke("menu", { what: "quit" })`); await Bun.sleep(500); process.exit(bad ? 1 : 0);
