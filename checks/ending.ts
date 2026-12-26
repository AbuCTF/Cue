// Run by ending.sh. Windows shuts down in the middle of a call: only the message goes to Cue, the PC stays on. With CUE_CLOCK=30 a second is half a minute.
import { readFileSync, readdirSync, rmSync, writeFileSync } from "fs";
const root = import.meta.dir.replace(/[\\/][^\\/]+$/, ""), CALLS = root + "/data/test/calls", t0 = Date.now(); let bad = 0;
const say = (...a: any[]) => console.log(((Date.now() - t0) / 1000).toFixed(1).padStart(5), ...a), check = (what: string, ok: boolean, more: any = "") => { bad += ok ? 0 : 1; say(ok ? "ok  " : "FAIL", what, more); };
const folders = () => { try { return readdirSync(CALLS); } catch { return []; } }, had = new Set(folders()), made = () => folders().filter((f) => !had.has(f));

// The player: silence all the time, so that Cue hears its app, and a question when asked.
const wav = (name: string, change: (b: Buffer, at: number) => void, clip = "03-runway") => { const b = Buffer.from(readFileSync(`${root}/checks/clips/${clip}.wav`)); change(b, b.indexOf("data") + 8); writeFileSync(`${root}/target/${name}.wav`, b); return `${root}/target/${name}.wav`; };
const silence = wav("ending-silence", (b, at) => b.fill(0, at)), quieter = (b, at) => { for (let i = at; i + 1 < b.length; i += 2) b.writeInt16LE(Math.round(b.readInt16LE(i) / 100), i); },
  question = wav("ending-question", quieter), other = wav("ending-other", quieter, "01-arr");
let player: any;
const play = () => (player = Bun.spawn([`${root}/target/ask/cue-question.exe`, `${root}/checks/ask.ts`, silence, question, other], { stdin: "pipe", stdout: "ignore" }));
const ask = (n = 1) => { player.stdin.write(n + "\n"); player.stdin.flush(); };

const cues = async () => (await new Response(Bun.spawn(["powershell.exe", "-NoProfile", "-Command", "Get-Process cue -ErrorAction SilentlyContinue | % Id"]).stdout).text()).trim().split(/\s+/).filter(Boolean).map(Number);
async function connect(page: string) {
  let t: any; for (let i = 0; i < 400 && !t; i++) { try { t = (await (await fetch("http://127.0.0.1:9377/json")).json()).find((x: any) => x.url.includes(page)); } catch {} await Bun.sleep(100); }
  if (!t) throw new Error("no page " + page);
  const ws = new WebSocket(t.webSocketDebuggerUrl); await new Promise((r) => (ws.onopen = r)); let id = 0; const open = new Map<number, any>(); ws.onmessage = (m) => { const o = JSON.parse(m.data as string); open.get(o.id)?.(o.result); };
  const run = async (expression: string) => (await Promise.race([new Promise<any>((r) => { open.set(++id, r); ws.send(JSON.stringify({ id, method: "Runtime.evaluate", params: { expression, returnByValue: true, awaitPromise: true } })); }), Bun.sleep(3000)]))?.result?.value;
  for (let i = 0; i < 100 && !(await run(`!!window.__TAURI__`)); i++) await Bun.sleep(100);
  return run;
}

/** One start of Cue. `lines` has everything it printed, with the second it came. */
async function start() {
  if ((await cues()).length) throw new Error("another cue.exe is open");
  const lines: [number, string][] = [];
  const app = Bun.spawn([process.env.BASH_EXE!, "scripts/run.sh", "--app", `${root}/target/ask/cue-question.exe`.replaceAll("/", "\\")], { cwd: root, stdout: "pipe", stderr: "pipe" });
  for (const stream of [app.stdout, app.stderr]) void (async () => { let rest = ""; for await (const chunk of stream) { const all = (rest + new TextDecoder().decode(chunk)).split(/\r?\n/); rest = all.pop()!; all.forEach((l) => lines.push([Date.now(), l])); } })();
  let pid = 0; for (let i = 0; i < 300 && !pid; i++) { pid = (await cues())[0] ?? 0; await Bun.sleep(200); }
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
  say("-- Windows shuts down in the middle of a call");
  let cue = await start(); await Bun.sleep(1500); await cue.act("start");
  const begun = await cue.line(/^call begun /, 40), call = id(begun); check("the call begins", !!begun, call); await Bun.sleep(5000);
  let at = Date.now(); ask(); check("it answers", !!(await cue.line(/"state":"(answer|unknown)"/, 20, at))); await Bun.sleep(1000);
  const read = (f: string) => { try { return JSON.parse(readFileSync(`${CALLS}/${call}/${f}`, "utf8")); } catch { return null; } };
  check("before it the call is open, without notes", read("call.json")?.open === true && !read("notes.json"));
  at = Date.now(); void cue.tell("test-ending"); let took = -1; while (took < 0 && Date.now() - at < 5000) { if (read("notes.json") && read("call.json")?.open === false) took = Date.now() - at; await Bun.sleep(5); }
  check("saved within a second", took >= 0 && took < 1000, `after ${took} ms`);
  const n = read("notes.json"); check("the question is in the notes", (n?.asked?.length ?? 0) + (n?.check?.length ?? 0) >= 1, `asked ${n?.asked?.length}, check ${n?.check?.length}`);
  at = Date.now(); ask(); await Bun.sleep(5000); check("nothing is heard any more", cue.count(/heard:/, at) === 0 && cue.count(/"state":"(answer|unknown|ask)"/, at) === 0);
  await cue.crash(); await Bun.sleep(1500); // Windows ends what is still there
  cue = await start(); check("after the restart it is offered", id(await cue.line(/^call offered /, 30)) === call);
  await cue.act("goon", call); check("the same call goes on", id(await cue.line(/^call goes on /, 15)) === call); await Bun.sleep(3000);
  at = Date.now(); ask(2); check("it answers another question", !!(await cue.line(/"state":"(answer|unknown)"/, 20, at))); await Bun.sleep(1000); await cue.quit(); // another one, because the same with the same answer is one entry
  const all = read("notes.json"); check("after quitting the notes have both halves, and no gap", (all?.asked?.length ?? 0) + (all?.check?.length ?? 0) >= 2 && !read("call.json")?.from, `asked ${all?.asked?.length}, check ${all?.check?.length}`);
} catch (e) { check("the check ran to its end", false, String(e)); }
player?.kill();
for (const pid of await cues()) process.kill(pid); // only ever ones that this check started: it doesn't begin while another is open
for (const f of made()) rmSync(`${CALLS}/${f}`, { recursive: true, force: true });
say(bad ? `${bad} FAILED` : "PASS"); process.exit(bad ? 1 : 0);
