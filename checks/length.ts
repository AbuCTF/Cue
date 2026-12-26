// Run by length.sh. With CUE_CLOCK=30 a second is half a minute: a call of 30 minutes lasts 60 s, "gone for 10 minutes" is 20 s.
import { readFileSync, readdirSync, rmSync, writeFileSync } from "fs";
const root = import.meta.dir.replace(/[\\/][^\\/]+$/, ""), CALLS = root + "/data/test/calls", t0 = Date.now(); let bad = 0;
const say = (...a: any[]) => console.log(((Date.now() - t0) / 1000).toFixed(1).padStart(5), ...a), check = (what: string, ok: boolean, more: any = "") => { bad += ok ? 0 : 1; say(ok ? "ok  " : "FAIL", what, more); };
const folders = () => { try { return readdirSync(CALLS); } catch { return []; } }, had = new Set(folders()), made = () => folders().filter((f) => !had.has(f));

// The player: silence all the time, so that Cue hears its app, and a question when asked.
const wav = (name: string, change: (b: Buffer, at: number) => void) => { const b = Buffer.from(readFileSync(`${root}/checks/clips/03-runway.wav`)); change(b, b.indexOf("data") + 8); writeFileSync(`${root}/target/${name}.wav`, b); return `${root}/target/${name}.wav`; };
const silence = wav("length-silence", (b, at) => b.fill(0, at)), question = wav("length-question", (b, at) => { for (let i = at; i + 1 < b.length; i += 2) b.writeInt16LE(Math.round(b.readInt16LE(i) / 100), i); });
let player: any;
const play = () => (player = Bun.spawn([`${root}/target/ask/cue-question.exe`, `${root}/checks/ask.ts`, silence, question], { stdin: "pipe", stdout: "ignore" }));
const ask = () => { player.stdin.write("1\n"); player.stdin.flush(); };

const cues = async () => (await new Response(Bun.spawn(["powershell.exe", "-NoProfile", "-Command", "Get-Process cue -ErrorAction SilentlyContinue | % Id"]).stdout).text()).trim().split(/\s+/).filter(Boolean).map(Number);
async function connect(page: string) {
  let t: any; for (let i = 0; i < 400 && !t; i++) { try { t = (await (await fetch("http://127.0.0.1:9377/json")).json()).find((x: any) => x.url.includes(page)); } catch {} await Bun.sleep(100); }
  if (!t) throw new Error("no page " + page);
  const ws = new WebSocket(t.webSocketDebuggerUrl); await new Promise((r) => (ws.onopen = r)); let id = 0; const open = new Map<number, any>(); ws.onmessage = (m) => { const o = JSON.parse(m.data as string); open.get(o.id)?.(o.result); };
  const run = async (expression: string) => (await Promise.race([new Promise<any>((r) => { open.set(++id, r); ws.send(JSON.stringify({ id, method: "Runtime.evaluate", params: { expression, returnByValue: true, awaitPromise: true } })); }), Bun.sleep(3000)]))?.result?.value;
  for (let i = 0; i < 100 && !(await run(`!!window.__TAURI__`)); i++) await Bun.sleep(100);
  return run;
}

/** One start of Cue. `lines` has everything it printed, with the second it came. Reading the key from WSL fails now and then, so that is tried again. */
async function start(tries = 3): Promise<any> {
  if ((await cues()).length) throw new Error("another cue.exe is open");
  const lines: [number, string][] = [];
  const app = Bun.spawn([process.env.BASH_EXE!, "scripts/run.sh", "--app", `${root}/target/ask/cue-question.exe`.replaceAll("/", "\\")], { cwd: root, stdout: "pipe", stderr: "pipe" });
  for (const stream of [app.stdout, app.stderr]) void (async () => { let rest = ""; for await (const chunk of stream) { const all = (rest + new TextDecoder().decode(chunk)).split(/\r?\n/); rest = all.pop()!; all.forEach((l) => lines.push([Date.now(), l])); } })();
  let pid = 0, noKey = false; for (let i = 0; i < 300 && !pid && !noKey; i++) { pid = (await cues())[0] ?? 0; noKey = lines.some((l) => l[1].includes("No key found")); await Bun.sleep(200); }
  if (noKey && !pid && tries > 1) { say("no key from WSL, starting once more"); await Bun.sleep(5000); return start(tries - 1); }
  if (!pid) { console.log(lines.map((l) => l[1]).join("\n").slice(0, 2000)); throw new Error("Cue didn't start"); }
  const menu = await connect("menu.html"), panel = await connect("panel.html");
  const tell = (what: string) => menu(`void __TAURI__.core.invoke("menu", { what: ${JSON.stringify(what)} })`), act = (name: string, value = "") => panel(`void __TAURI__.core.invoke("act", { name: ${JSON.stringify(name)}, value: ${JSON.stringify(value)} })`);
  /** The first line since `from` that fits, or null after so many seconds. */
  const line = async (fits: RegExp, seconds: number, from = 0) => { for (const end = Date.now() + seconds * 1000; ; await Bun.sleep(50)) { const l = lines.find((l) => l[0] >= from && fits.test(l[1])); if (l || Date.now() > end) return l ?? null; } };
  const count = (fits: RegExp, from = 0) => lines.filter((l) => l[0] >= from && fits.test(l[1])).length;
  const menuText = async () => { await tell("test-open"); await Bun.sleep(800); return String(await menu(`document.body.innerText.replace(/\\s+/g, " ")`)); };
  const quit = async () => { await Promise.race([tell("quit"), Bun.sleep(500)]); await Promise.race([app.exited, Bun.sleep(25000)]); };
  const crash = async () => { process.kill(pid); await Promise.race([app.exited, Bun.sleep(10000)]); };
  return { lines, line, count, tell, act, panel, menuText, quit, crash };
}
const until = async (at: number) => { while (Date.now() < at) await Bun.sleep(50); };
const after = (from: number, l: [number, string] | null) => (l ? `after ${((l[0] - from) / 1000).toFixed(1)} s` : "never");
const id = (l: [number, string] | null) => l?.[1].match(/\d{4}-\d\d-\d\d \d\d-\d\d-\d\d/)?.[0] ?? "";

try {
  play();
  say("-- a call of 30 minutes");
  let cue = await start();
  await Bun.sleep(1500); await cue.act("length", "30"); await Bun.sleep(300); await cue.act("start");
  let begun = await cue.line(/^call begun /, 40); check("the call begins", !!begun, id(begun)); const b = begun![0], call = id(begun);
  check("the PC stays awake while it listens", !!(await cue.line(/^awake: system display/, 5, b - 500)));
  await cue.tell("pause"); let at = Date.now(); check("paused: the PC may sleep", !!(await cue.line(/^awake: off/, 5, at - 200))); await Bun.sleep(1000);
  await cue.tell("pause"); at = Date.now(); check("listening again: awake again", !!(await cue.line(/^awake: system display/, 5, at - 200)));
  await until(b + 48000); const at24 = await cue.menuText(); check("the menu says the minutes", /2[3-5] of 30 minutes/.test(at24), at24.slice(0, 120)); await cue.tell("test-open");
  const five = await cue.line(/"state":"time"/, 15, b); check('"5 minutes left" at 25 of 30', !!five && /"left":5/.test(five[1]) && Math.abs((five[0] - b) / 1000 - 50) < 4, after(b, five) + " " + (five?.[1] ?? ""));
  const over = await cue.line(/"state":"time".*"left":0|"left":0.*"state":"time"/, 20, b); check('"30 minutes are over" at 30', !!over && Math.abs((over[0] - b) / 1000 - 60) < 4, after(b, over));
  await until(b + 68000); check("each note came once", cue.count(/"state":"time"/, b) === 2, cue.count(/"state":"time"/, b));
  at = Date.now(); ask(); const answer = await cue.line(/"state":"(answer|unknown)"/, 15, at); check("past the time it still answers", !!answer, after(at, answer));
  await until(b + 76000); const past = await cue.menuText(); check('the menu says "38 minutes, 8 over" or near', /3[7-9] minutes, [7-9] over/.test(past), past.slice(0, 120)); await cue.tell("test-open");
  const silent = await cue.line(/^call over .*silent/, 80, at); check("30 minutes of silence after the time: the call counts as over", !!silent && (silent[0] - at) / 1000 > 56, after(at, silent));
  check("then the PC may sleep", !!(await cue.line(/^awake: off/, 5, silent?.[0] ?? Date.now())));
  at = Date.now(); ask(); const on = await cue.line(/^call goes on /, 15, at); check("somebody speaks: the same call goes on", id(on) === call, id(on));
  await Bun.sleep(5000);
  say("-- its app is closed");
  at = Date.now(); player.kill(); const closed = await cue.line(/^call over .*app closed/, 20, at); check("app closed for 3 minutes: over", !!closed && (closed[0] - at) / 1000 > 4, after(at, closed));
  play(); await Bun.sleep(3000);
  say("-- End the call, and going on");
  at = Date.now(); await cue.tell("end"); check("End the call", !!(await cue.line(/^call ended /, 8, at)));
  check("after the end the PC may sleep", cue.count(/^awake: (off|system)/) > 0 && /off/.test(cue.lines.filter((l) => /^awake:/.test(l[1])).at(-1)![1]));
  await cue.line(/"state":"notes"/, 5, at); await Bun.sleep(2000); await cue.act("done"); const offer = await cue.line(/^call offered /, 8, at); check("it is offered again", id(offer) === call, id(offer));
  at = Date.now(); ask(); await Bun.sleep(5000); check("nothing is listened to before the press", cue.count(/heard:/, at) === 0 && cue.count(/"state":"(answer|unknown|ask)"/, at) === 0);
  await cue.act("goon", call); check("going on is the same call", id(await cue.line(/^call goes on /, 15, at)) === call); await Bun.sleep(3000);
  check("one folder for all of it", made().join() === call, made().join(", "));

  say("-- a crash in the middle");
  at = Date.now(); await cue.crash(); await Bun.sleep(3000);
  cue = await start(); const found = await cue.line(/^call offered /, 30); check("after a crash it is offered", id(found) === call, id(found));
  at = Date.now(); ask(); await Bun.sleep(5000); check("nothing is listened to before the press", cue.count(/heard:/, at) === 0 && cue.count(/^call (begun|goes)/) === 0);
  await cue.act("goon", call); check("going on is the same call", id(await cue.line(/^call goes on /, 15, at)) === call); await Bun.sleep(3000);
  say("-- quit in the middle");
  await cue.quit(); cue = await start(); const left = await cue.line(/^call offered /, 30); check("after quitting it is offered", id(left) === call, id(left));
  await cue.act("goon", call); check("going on is the same call", id(await cue.line(/^call goes on /, 15)) === call); await Bun.sleep(3000);
  await cue.crash(); say("waiting until it is too late"); await Bun.sleep(23000);
  cue = await start(); await Bun.sleep(6000); check("10 minutes later it isn't offered", cue.count(/^call offered /) === 0, cue.count(/^call offered /));
  say("-- under two minutes");
  const old = new Set(made()); await cue.act("start"); begun = await cue.line(/^call begun /, 40); await Bun.sleep(1500); at = Date.now(); await cue.tell("end"); await Bun.sleep(3000); await cue.act("done"); await Bun.sleep(1500);
  check("a call under 2 minutes leaves nothing", !!begun && made().every((f) => old.has(f)), made().join(", "));
  check("and isn't offered", cue.count(/^call offered /, at) === 0);
  await cue.quit();
} catch (e) { check("the check ran to its end", false, String(e)); }
player?.kill();
for (const pid of await cues()) process.kill(pid); // only ever ones that this check started: it doesn't begin while another is open
for (const f of made()) rmSync(`${CALLS}/${f}`, { recursive: true, force: true });
say(bad ? `${bad} FAILED` : "PASS"); process.exit(bad ? 1 : 0);
