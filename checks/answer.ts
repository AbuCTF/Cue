// Asks one question in the real app and watches the panel change: its window from Windows, its page through the local debugging port.
// Works with a window as big as the panel, and with a wider one that Windows cuts to the panel's size.
// CUE_PORT is another port, to try this file out without the app.
// Saves pictures/answer.png, you-were-on.png, longer-answer.png, longer-answer-step.png and every measured moment in pictures/answer-moves.json.
import { dlopen, FFIType as T, ptr } from "bun:ffi";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "fs";
const now = () => performance.timeOrigin + performance.now();

if (!Bun.isMainThread) {
  // Notes every change of the window's place, as fast as it can. It only reads. One pass costs a few microseconds.
  const { symbols: win } = dlopen("user32.dll", {
    FindWindowExW: { args: [T.ptr, T.ptr, T.ptr, T.ptr], returns: T.ptr }, GetWindowRect: { args: [T.ptr, T.ptr], returns: T.i32 },
    GetWindowRgnBox: { args: [T.ptr, T.ptr], returns: T.i32 }, WindowFromPoint: { args: [T.i64], returns: T.ptr }, GetAncestor: { args: [T.ptr, T.u32], returns: T.ptr },
    IsWindowVisible: { args: [T.ptr], returns: T.i32 }, SetProcessDpiAwarenessContext: { args: [T.i64], returns: T.i32 },
  });
  win.SetProcessDpiAwarenessContext(-4n); // real pixels
  const title = Buffer.from("Cue\0", "utf16le"), r = new Int32Array(4), c = new Int32Array(4), wait = new Int32Array(new SharedArrayBuffer(4));
  // Which one is it? The menu and a Cue in real use have the same title. Only a test copy sits that far to the side, and only the panel is as big as its page.
  const find = (w: number, h: number) => { const all: any[] = [];
    for (let x: any = null, i = 0; i < 50 && (x = win.FindWindowExW(null, x, null, ptr(title))); i++)
      if (win.IsWindowVisible(x) && win.GetWindowRect(x, ptr(r)) && r[0] < -5000 && Math.abs(r[2] - r[0] - w) < 2 && Math.abs(r[3] - r[1] - h) < 2) all.push(x);
    return all; };
  // The window's place, and then the part of it that Windows leaves: all of it, or what a region cuts out.
  const place = (h: any) => {
    if (!h || !win.IsWindowVisible(h) || !win.GetWindowRect(h, ptr(r))) return [0, 0, 0, 0, 0, 0, 0, 0];
    const [x, y, w, t] = [r[0], r[1], r[2] - r[0], r[3] - r[1]];
    if (!win.GetWindowRgnBox(h, ptr(c))) return [x, y, w, t, x, y, w, t];
    const [a, b] = [Math.max(c[0], 0), Math.max(c[1], 0)];
    return [x, y, w, t, x + a, y + b, Math.max(Math.min(c[2], w) - a, 0), Math.max(Math.min(c[3], t) - b, 0)];
  };
  // Whom a click would hit. Nothing is clicked. The first point is on the panel, the others are right beside it.
  const hits = () => { const [, , , , x, y, w, t] = place(h);
    const ours = (px: number, py: number) => { const at = win.WindowFromPoint((BigInt(py) << 32n) | BigInt.asUintN(32, BigInt(px))); return !!at && win.GetAncestor(at, 2) === h; };
    return [ours(x + (w >> 1), y + (t >> 1)), ours(x - 3, y + 1), ours(x + w + 2, y + 1), ours(x + (w >> 1), y + t + 2)]; };
  let h: any = null;
  self.onmessage = ({ data }: any) => {
    if (data.panel) { const all = find(...(data.panel as [number, number])); h = all.length === 1 ? all[0] : null; return postMessage(all.length); }
    if (data.hits) return postMessage(hits());
    const flag = data, seen: number[][] = []; let last = "";
    while (!Atomics.load(flag, 0)) {
      const p = place(h);
      if (`${p}` !== last) { last = `${p}`; seen.push([now(), ...p]); }
      Atomics.wait(wait, 0, 0, 1);
    }
    postMessage(seen);
  };
} else {
  const root = import.meta.dir + "/..", pics = root + "/target/pictures"; mkdirSync(pics, { recursive: true });
  const t0 = Date.now(), say = (...a: any[]) => console.log(((Date.now() - t0) / 1000).toFixed(1).padStart(5), ...a);
  let bad = 0; const fail = (...a: any[]) => { bad++; say("FAIL", ...a); };
  let target: any;
  for (let i = 0; i < 400 && !target; i++) { try { target = (await (await fetch(`http://127.0.0.1:${process.env.CUE_PORT ?? 9377}/json`)).json()).find((x: any) => x.url.includes("panel.html")); } catch {} await Bun.sleep(100); }
  if (!target) { say("NOT RUN: Cue didn't open"); process.exit(1); }
  const ws = new WebSocket(target.webSocketDebuggerUrl); await new Promise((r) => (ws.onopen = r));
  let id = 0; const open = new Map<number, (v: any) => void>();
  ws.onmessage = (m) => { const o = JSON.parse(m.data as string); if (o.id) { open.get(o.id)?.(o.result); open.delete(o.id); } else if (o.method === "Runtime.exceptionThrown") fail("PAGE ERROR", o.params.exceptionDetails.exception?.description ?? ""); };
  const send = (method: string, params = {}) => new Promise<any>((r) => { open.set(++id, r); ws.send(JSON.stringify({ id, method, params })); });
  await send("Runtime.enable");
  const run = async (expression: string) => (await send("Runtime.evaluate", { expression, returnByValue: true, awaitPromise: true })).result?.value;
  const shot = async (name: string) => Bun.write(`${pics}/${name}.png`, Buffer.from((await send("Page.captureScreenshot", { format: "png" })).data, "base64"));
  const quit = async () => { run(`__TAURI__.core.invoke("menu", { what: "quit" })`); await Bun.sleep(300); process.exit(bad ? 1 : 0); };
  const app = (what: string) => run(`__TAURI__.core.invoke("menu", { what: "${what}" }).then(() => 1)`);
  const show = (view: object) => run(`cue.show(${JSON.stringify(view)}); 1`);

  // What the page draws, frame by frame. A layer is the text of one view; two of them are there while one fades into the other.
  await run(`(() => { const ids = new WeakMap; let n = 0, last = ""; window.moves = []; (function frame() {
    const p = document.getElementById("panel"), b = p.getBoundingClientRect(), mid = b.left + b.width / 2;
    const text = [...p.querySelectorAll(".layer")].filter((l) => l.innerText.trim()).map((l) => { if (!ids.has(l)) ids.set(l, ++n);
      const first = l.querySelector(".big, .q, .fig, ol") ?? l; return { id: ids.get(l), seen: +(+getComputedStyle(l).opacity).toFixed(2), x: +(first.getBoundingClientRect().left - mid).toFixed(1) }; });
    const f = { w: innerWidth, h: innerHeight, mid: +mid.toFixed(2), pw: +b.width.toFixed(1), ph: +b.height.toFixed(1), side: parseFloat(getComputedStyle(p).getPropertyValue("--s")) || 0, state: p.dataset.state, text }, s = JSON.stringify(f);
    if (s !== last) { last = s; moves.push({ t: performance.timeOrigin + performance.now(), ...f }); }
    requestAnimationFrame(frame); })(); return 1; })()`);

  const watcher = new Worker(import.meta.url), all: Record<string, any> = {};
  /** Does something, waits for the view it leads to, and measures how the panel got there. */
  async function watch(name: string, what: () => any, state: string, seconds: number, optional = false) {
    const flag = new Int32Array(new SharedArrayBuffer(4)), places = new Promise<number[][]>((r) => (watcher.onmessage = (m) => r(m.data)));
    await run("moves.length = 0; 1"); watcher.postMessage(flag); await Bun.sleep(100);
    await what();
    let there = false;
    for (const end = Date.now() + seconds * 1000; Date.now() < end && !there; await Bun.sleep(20)) there = (await run(`document.getElementById("panel").dataset.state`)) === state;
    await Bun.sleep(there ? 800 : 0); Atomics.store(flag, 0, 1);
    const windows = await places, frames: any[] = await run("moves"), dpr: number = await run("devicePixelRatio");
    if (!there) { if (!optional) fail(`${name}: "${state}" didn't appear within ${seconds} s`); return false; }
    all[name] = { dpr, windows, frames }; report(name, windows, frames, dpr); if (known) await clicks(name); return true;
  }
  // Page and window have to be still for this: the panel is at rest.
  async function findWindow() {
    const [w, h] = await run(`[innerWidth * devicePixelRatio, innerHeight * devicePixelRatio].map(Math.round)`);
    const found = new Promise<number>((r) => (watcher.onmessage = (m) => r(m.data))); watcher.postMessage({ panel: [w, h] }); const n = await found;
    if (n !== 1) fail(`${n} windows look like the panel (${w}x${h}), so only the page is checked`); return n === 1;
  }
  async function clicks(name: string) {
    const said = new Promise<boolean[]>((r) => (watcher.onmessage = (m) => r(m.data))); watcher.postMessage({ hits: true }); const [on, ...beside] = await said;
    // During a call the mouse passes through. checks/mouse.sh proves that this question can also be answered with yes.
    if (on || beside.some(Boolean)) fail(`${name}: a click would hit Cue (on it, left, right, below: ${[on, ...beside].join(", ")})`); else say(`ok    ${name}: clicks on the panel and beside it don't hit Cue`);
  }
  function report(name: string, windows: number[][], frames: any[], dpr: number) {
    say(`${name}:`, (frames.at(-1)?.text.length ? "" : "no text, ") + `${frames.length} frames that differ, ${windows.length} places of the window`);
    const placed = windows.filter((w) => w[3] > 0);
    if (!frames.length || known && !placed.length) return fail(`${name}: nothing to measure`);
    const spread = (x: number[]) => Math.max(...x) - Math.min(...x), off = known ? Math.max(spread(placed.map((w) => w[1] + w[3] / 2)), spread(placed.map((w) => w[5] + w[7] / 2))) : 0;
    if (off >= 1) fail(`${name}: the middle of the window moved by ${off} px`);
    // Inside the page a text has to stay where it is, seen from the middle.
    const places = new Map<number, number[]>(); for (const f of frames) for (const l of f.text) if (l.seen > 0.05) places.set(l.id, [...(places.get(l.id) ?? []), l.x]);
    for (const x of places.values()) if (Math.max(...x) - Math.min(...x) >= 1) fail(`${name}: a text moved sideways inside the page by ${(Math.max(...x) - Math.min(...x)).toFixed(1)} px`);
    if (!known) return;
    // Between the window's change and the page's next frame, the old drawing sits in the new window: off by half the difference.
    const times = [...new Set([...placed.map((w) => w[0]), ...frames.map((f) => f.t)])].sort((a, b) => a - b);
    let far = 0, ms = 0, cut = 0; const lines: string[] = [], spots = new Map<number, { t: number; x: number; lasts: number }[]>();
    times.forEach((t, i) => {
      const w = placed.findLast((x) => x[0] <= t), f = frames.findLast((x) => x.t <= t); if (!w || !f) return;
      const lasts = (times[i + 1] ?? t) - t, seen = Math.max(0, ...f.text.map((l: any) => l.seen)), apart = (f.w * dpr - w[3]) / 2;
      for (const l of f.text) if (l.seen > 0.05) spots.set(l.id, [...(spots.get(l.id) ?? []), { t, x: w[1] + (f.mid + l.x) * dpr, lasts }]);
      if (Math.abs(apart) >= 1 && seen > 0.05) { far = Math.max(far, Math.abs(apart)); ms += lasts; }
      const half = (f.pw / 2 + f.side) * dpr, mid = w[1] + f.mid * dpr; // the panel with its corners, on the screen
      if (w[5] - (mid - half) > 1 || mid + half - (w[5] + w[7]) > 1 || f.ph * dpr > w[8] + 2) cut += lasts;
      if (i % 4 === 0 || Math.abs(apart) >= 1) lines.push(`${(t - times[0]).toFixed(0).padStart(7)} ms  window x ${w[1]} ${w[3]}x${w[4]}${`${w.slice(1, 5)}` === `${w.slice(5)}` ? "" : `  cut to x ${w[5]} ${w[7]}x${w[8]}`}  page ${f.w}x${f.h}  panel ${f.pw}x${f.ph}  text ${seen}${Math.abs(apart) >= 1 ? `  APART ${apart} px` : ""}`);
    });
    console.log(lines.length > 16 ? [...lines.slice(0, 11), "        ...", ...lines.slice(-4)].join("\n") : lines.join("\n"));
    say(far ? `LOOK  ${name}: window and page were apart by up to ${far} px for ${ms.toFixed(0)} ms in all, with text on the panel. One frame is about 17 ms` : `ok    ${name}: window and page were never apart while text was up`);
    // The question that counts: where was each text on the screen, against where it was most of the time?
    for (const [id, all] of spots) {
      const held = new Map<number, number>(); for (const s of all) held.set(Math.round(s.x), (held.get(Math.round(s.x)) ?? 0) + s.lasts);
      const home = [...held].sort((a, b) => b[1] - a[1])[0][0], away = all.filter((s) => Math.abs(s.x - home) >= 1);
      const most = Math.max(0, ...away.map((s) => Math.abs(s.x - home)));
      say(most ? `JUMP  ${name}: text ${id} was up to ${most.toFixed(1)} px off its place on the screen, ${away.reduce((a, s) => a + s.lasts, 0).toFixed(0)} ms in all, ${away.length} moments` : `ok    ${name}: text ${id} stayed on its pixel, x ${home}`);
    }
    const end = placed.at(-1)!, last = frames.at(-1), wide = end[7] / dpr - last.pw, high = end[8] / dpr - last.ph;
    // SIDE and BELOW in ui/looks/light.js: the room for the shadow. Less would cut it off, more would be window for nothing.
    if (Math.abs(wide - 2 * 8) > 2 || Math.abs(high - 8) > 2) fail(`${name}: at the end the window is ${wide.toFixed(1)} px wider and ${high.toFixed(1)} px higher than the panel, not 16 and 8`);
    if (cut > 0) say(`LOOK  ${name}: the panel was larger than its window for ${cut.toFixed(0)} ms, so an edge was cut`);
  }

  const log = () => readFileSync(root + "/target/answer.log", "utf8");
  for (let i = 0; !(log().includes("sound: listening") && /^ *[0-9.]+ +ready/m.test(log())); i++) { if (i > 700) { say("NOT RUN: Cue never got to listening with its model loaded"); bad++; await quit(); } await Bun.sleep(100); }
  await Bun.sleep(700); const known = await findWindow();
  say("listening, the question starts");

  if (!(await watch("answer", () => writeFileSync(root + "/target/go", ""), "answer", 40))) await quit();
  await shot("answer"); const line = await run(`document.querySelector("#panel .layer:not(.old) .big").innerText`); say("answer:", line);
  await Bun.sleep(4000); // the longer answer is on its way, and "You were on" takes its next point from there

  if (await watch("you were on", () => app("test-back"), "lost", 1.5, true)) {
    await shot("you-were-on");
    if (await watch("question again, then its answer", () => app("test-more"), "answer", 25)) {
      if (await watch("longer answer", () => app("test-more"), "more", 20)) {
        await shot("longer-answer"); await app("test-more"); await Bun.sleep(700); await shot("longer-answer-step");
      }
    }
  } else {
    say("This build can't open the next views without the shortcuts. The page is told to show them, so they prove the drawing and the window, not the app's own way there.");
    const source = await run(`document.querySelector("#panel .layer:not(.old) .src")?.innerText`) || "deck";
    const points = ["Runway is 21 months at current burn", "Net burn is $185,000 per month on average", "Cash on hand is $3.9 million", "The last round was $7 million"].map((text) => ({ text, source }));
    await watch("you were on", () => show({ state: "lost", line, next: points[1].text, source }), "lost", 5); await shot("you-were-on");
    await watch("question again", () => show({ state: "ask", question: "How long does your runway last?" }), "ask", 5);
    await watch("answer after the question", () => show({ state: "answer", line, source }), "answer", 5);
    await watch("longer answer", () => show({ state: "more", points, at: 0 }), "more", 5); await shot("longer-answer");
    await show({ state: "more", points, at: 1 }); await Bun.sleep(700); await shot("longer-answer-step");
  }
  await watch("a long answer", () => show({ state: "answer", line: "Below the commitment, customers get a 10% service credit for each full hour of downtime, capped at 50% of the monthly fee.", source: "security-and-support" }), "answer", 5);
  await watch("back to rest", () => show({ state: "rest" }), "rest", 5);
  writeFileSync(`${pics}/answer-moves.json`, JSON.stringify(all));
  say(bad ? `${bad} FAILED` : "PASS. Look at the pictures and at every LOOK"); await quit();
}
