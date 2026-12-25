// An hour with Cue, by itself: questions with talk and quiet between them, at 1% volume, off every monitor. Run it with checks/hour.sh.
// It answers: are answers as quick and as right at the end as at the start, does Cue's memory grow, and was the PC busy when one was slow.
// Everything is written as it happens (target/hour/), so a run that is cut short still reports: bun checks/hour.ts report
import { appendFileSync, existsSync, readFileSync, utimesSync, writeFileSync } from "fs";
import { freemem } from "os";

const root = import.meta.dir + "/..", out = root + "/target/hour";
const median = (x: number[]) => (x.length ? +[...x].sort((a, b) => a - b)[x.length >> 1].toFixed(2) : NaN);

function report() {
  const turns: any[] = existsSync(out + "/turns.jsonl") ? readFileSync(out + "/turns.jsonl", "utf8").trim().split("\n").filter(Boolean).map((l) => JSON.parse(l)) : [];
  const samples = existsSync(out + "/samples.csv") ? readFileSync(out + "/samples.csv", "utf8").trim().split(/\r?\n/).slice(1).map((l) => { const [s, procs, priv, ws, handles, cpu, load, free, busiest] = l.split(","); return { s: +s, procs: +procs, priv: +priv, ws: +ws, handles: +handles, cpu: +cpu, load: +load, free: +free, busiest }; }) : [];
  if (!turns.length || !samples.length) return console.log(`NOTHING TO REPORT: ${turns.length} questions, ${samples.length} samples`);
  const span = Math.max(turns.at(-1).at, samples.at(-1)!.s) + 1;
  console.log(`${turns.length} questions over ${(span / 60).toFixed(1)} minutes, ${samples.length} samples of the PC.\n`);
  console.log("quarter | questions right/silent/wrong | on screen after speech: typical, slowest | asked after | answered in | lines shown in talk | Cue memory MB private (working) | processes, handles | PC load %, free MB");
  for (let q = 0; q < 4; q++) {
    const t = turns.filter((x) => Math.min(3, Math.floor((x.at / span) * 4)) == q), m = samples.filter((x) => Math.min(3, Math.floor((x.s / span) * 4)) == q);
    const n = (v: string) => t.filter((x) => x.verdict == v).length, after = t.filter((x) => x.after !== undefined).map((x) => x.after);
    console.log(`${q + 1} | ${t.length}: ${n("right")}/${n("silent")}/${n("wrong")} | ${median(after)} s, ${after.length ? Math.max(...after) : "-"} s | ${median(t.filter((x) => x.asked !== undefined).map((x) => x.asked))} s | ${median(t.filter((x) => x.answered !== undefined).map((x) => x.answered))} s | ${t.reduce((a, x) => a + x.talk, 0)} | ${median(m.map((x) => x.priv))} (${median(m.map((x) => x.ws))}) | ${median(m.map((x) => x.procs))}, ${median(m.map((x) => x.handles))} | ${median(m.map((x) => x.load))}, ${median(m.map((x) => x.free))}`);
  }
  // The straight line through all samples after the first two minutes, when everything has been loaded.
  const late = samples.filter((x) => x.s >= 120);
  if (late.length > 2) {
    for (const [name, of] of [["private memory, MB", (x: any) => x.priv], ["handles", (x: any) => x.handles]] as const) {
      const mx = late.reduce((a, x) => a + x.s, 0) / late.length, my = late.reduce((a, x) => a + of(x), 0) / late.length;
      const slope = late.reduce((a, x) => a + (x.s - mx) * (of(x) - my), 0) / late.reduce((a, x) => a + (x.s - mx) ** 2, 0);
      console.log(`\n${name}: ${of(late[0])} at minute 2, ${of(late.at(-1))} at the end, ${(slope * 3600).toFixed(0)} an hour on a straight line through ${late.length} samples.`);
    }
    console.log(`Cue's own processor use: ${((late.at(-1)!.cpu - late[0].cpu) / (late.at(-1)!.s - late[0].s) * 100).toFixed(1)}% of one core.`);
  }
  const gaps = samples.filter((x, i) => i && x.s - samples[i - 1].s > 90);
  if (gaps.length) console.log(`\nGAPS in the samples (the PC slept, or was stuck) before: ${gaps.map((x) => (x.s / 60).toFixed(0) + " min").join(", ")}`);
  const slow = turns.filter((x) => x.verdict != "right" || x.after > 2);
  if (slow.length) console.log("\nSlow, silent or wrong:");
  for (const x of slow) { const m = samples.findLast((s) => s.s <= x.at + 60); console.log(`  minute ${(x.at / 60).toFixed(0)}: ${x.q} -> ${x.line || "nothing"} (${x.after ?? "-"} s; asked ${x.asked ?? "-"}, answered ${x.answered ?? "-"}; PC load ${m?.load}%, busiest ${m?.busiest})`); for (const [t, text] of x.after > 2 ? (x.heard ?? []) : []) console.log(`      heard at ${t} s: ${text}`); }
}
if (process.argv[2] == "report") { report(); process.exit(0); }

const minutes = Number(process.argv[2] ?? 60), key = process.env.DEEPINFRA_API_KEY;
if (!key) { console.log("NOT RUN: no key. Run checks/hour.sh"); process.exit(1); }
// The questions, each with what a right line holds. "" means the files don't say, so a right line says it will check.
const Q: [string, string][] = [
  ["Where's revenue at today?", "4\\.2"], ["And what was it a year before that?", "2\\.6"], ["What's your gross margin these days?", "71"], ["Do your existing accounts spend more over time?", "118"],
  ["How many customers walk away in a year?", "6\\.5"], ["How big is your largest customer?", "11 ?%"], ["And the top five together?", "34"], ["How much have you raised so far?", "9\\.5"],
  ["What's left in the bank?", "3\\.9"], ["How much are you burning every month?", "185"], ["If you didn't raise again, how long would that last?", "21 months"], ["What does it cost you to win a customer?", "14,300"],
  ["How quickly do you earn that back?", "13 months"], ["What do you charge per warehouse?", "1,900"], ["Is there a discount at ten warehouses?", "15 ?%"], ["What does a pilot cost us?", "5,000"],
  ["How long does the pilot run?", "eight weeks|8 weeks"], ["Have you done a SOC 2 audit?", "June 2026"], ["Are you ISO 27001 certified yet?", "2027"], ["How often do you have penetration tests?", "six months|6 months"],
  ["How is our data encrypted?", "AES|TLS"], ["Where would our data be kept?", "Frankfurt|Dublin"], ["How often do you take backups?", "hour"], ["How long does a full restore take?", "four hours|4 hours"],
  ["If we leave, how long can we get our data out?", "60"], ["Do you support Okta?", "Okta|Business|SAML"], ["What uptime do you commit to?", "99\\.9 ?%"], ["And what did you actually measure?", "99\\.97"],
  ["What do we get if you're down?", "10 ?%|credit"], ["When was your last big outage?", "May|48 minutes"], ["How fast do you respond to something critical?", "30 minutes"], ["And for everything else?", "business day"],
  ["How many customers do you have?", "138"], ["How big is the team?", "47"], ["How many of those are engineers?", "26"], ["Where was the company founded?", "Leeds"],
  ["Who led your last round?", "Fenwick"], ["Who do you lose deals to most often?", ""], ["What valuation are you looking for?", ""], ["Are you hiring a sales team next year?", ""],
];
// What fills a meeting between two questions: nothing here asks for anything.
const TALK = [
  "Right, that makes sense.", "Okay, let me just write that down.", "We had a similar conversation with our finance people last week.", "Thanks, that's helpful.",
  "I've been with the company for about six years now, mostly on the operations side.", "Sorry, my camera froze for a second there.", "So from our side the picture is fairly simple.",
  "We run a handful of sites and they all do things a little differently, which has been the pain for a while.", "Let me share a bit of background so this lands properly.",
  "Our team in the north tends to start very early, so mornings are when everything happens.", "That's about what I expected to hear.", "I'll pass that on to my colleague who couldn't join today.",
  "We looked at a couple of options in the spring and then the project got parked.", "Anyway, the weather here has been dreadful all week.", "Good, good.",
  "The board meets at the end of the month and I want to have something sensible to show them.", "Give me one moment, somebody is at the door.", "Okay, I'm back.",
];
const slot = Math.max(30, (minutes * 60) / Q.length), turns = Math.min(Q.length, Math.floor((minutes * 60) / slot));
const now = () => performance.now() / 1000, sleep = (s: number) => Bun.sleep(Math.max(0, s * 1000));
const say = (...a: any[]) => console.log(now().toFixed(0).padStart(5), ...a);

/** The words as a quiet file, at 1% volume. */
async function voice(text: string, who: string, file: string) {
  let r: Response | null = null;
  for (let i = 0; i < 3 && !r?.ok; i++) r = await fetch("https://api.deepinfra.com/v1/openai/audio/speech", { method: "POST", redirect: "error", headers: { authorization: `Bearer ${key}`, "content-type": "application/json" }, body: JSON.stringify({ model: "hexgrad/Kokoro-82M", input: text, voice: who, response_format: "wav" }), signal: AbortSignal.timeout(60_000) }).catch(() => null);
  if (!r?.ok) throw new Error("no speech from DeepInfra");
  const b = Buffer.from(await r.arrayBuffer()), rate = b.readUInt32LE(24), at = b.indexOf("data") + 8;
  const s = new Int16Array(b.buffer.slice(b.byteOffset + at, b.byteOffset + at + ((b.length - at) & ~1)));
  let from = 0, to = s.length;
  while (from < to && Math.abs(s[from]) < 300) from++;
  while (to > from && Math.abs(s[to - 1]) < 300) to--;
  const part = Int16Array.from(s.slice(Math.max(0, from - rate / 10), Math.min(s.length, to + rate / 20)), (x) => Math.round(x / 100)), h = Buffer.alloc(44);
  h.write("RIFF", 0); h.writeUInt32LE(36 + part.length * 2, 4); h.write("WAVEfmt ", 8); h.writeUInt32LE(16, 16); h.writeUInt16LE(1, 20); h.writeUInt16LE(1, 22);
  h.writeUInt32LE(rate, 24); h.writeUInt32LE(rate * 2, 28); h.writeUInt16LE(2, 32); h.writeUInt16LE(16, 34); h.write("data", 36); h.writeUInt32LE(part.length * 2, 40);
  writeFileSync(file, Buffer.concat([h, Buffer.from(part.buffer)]));
}
say(`Making ${turns} questions and ${TALK.length} things to say`);
const questions = Q.slice(0, turns).map((q, i) => ({ text: q[0], want: q[1], file: `${out}/q${i}.wav` })), talk = TALK.map((text, i) => ({ text, file: `${out}/t${i}.wav` }));
for (const [i, x] of [...questions, ...talk].entries()) await voice(x.text, ["am_michael", "bf_emma", "am_adam"][i % 3], x.file);

const views: any[] = [], heard: { t: number; text: string }[] = [], said: string[] = [];
let listening = false, ready = false, pid = "";
const player = Bun.spawn(["powershell.exe", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", import.meta.dir + "/speak.ps1"], { stdin: "pipe", stdout: "pipe", stderr: "inherit", env: { ...process.env, DEEPINFRA_API_KEY: "" } });
(async () => { let rest = ""; for await (const c of player.stdout) { rest += Buffer.from(c).toString(); const l = rest.split("\n"); rest = l.pop()!; for (const x of l.map((x) => x.trim())) x.startsWith("pid ") ? (pid = x.slice(4)) : said.push(x); } })();
async function until(what: () => unknown, seconds: number) { const end = now() + seconds; while (!what()) { if (now() > end) return false; await sleep(0.03); } return true; }
/** Plays a file and returns when it has been heard out. */
async function play(file: string) { said.length = 0; player.stdin.write(file + "\n"); player.stdin.flush(); if (!(await until(() => said.includes("done"), 60))) throw new Error("the player didn't finish"); return now(); }

let app: ReturnType<typeof Bun.spawn> | undefined, watch: ReturnType<typeof Bun.spawn> | undefined, why = "";
const onScreen = (from: number) => views.filter((v) => v.t >= from && ["answer", "figure", "unknown", "problem", "offline"].includes(v.state)).filter((v, i, a) => !i || v.line != a[i - 1].line || v.state != a[i - 1].state);
try {
  if (!(await until(() => pid, 30))) throw new Error("the player didn't start");
  // No switch is taken over from outside: one of them turns the hiding from capture off. CUE_QUIT ends Cue even if this script can't.
  const env: Record<string, string | undefined> = { ...process.env, DEEPINFRA_API_KEY: key, CUE_SHOWN: undefined, CUE_HANG: undefined, CUE_DATA: "1", CUE_START: "1", CUE_HEARD: "1", CUE_ASIDE: "-9000", CUE_GAIN: "100", CUE_QUIT: String(Math.round(minutes * 60 + 240)) };
  app = Bun.spawn([out + "/cue.exe", "--app", pid], { cwd: root, stdout: "ignore", stderr: "pipe", env });
  (async () => {
    let rest = "";
    for await (const c of app!.stderr as ReadableStream) {
      rest += Buffer.from(c).toString(); const l = rest.split("\n"); rest = l.pop()!;
      for (const x of l) {
        const v = /^\s*[\d.]+\s+(\{.*\})\s*$/.exec(x);
        if (v) try { views.push({ t: now(), ...JSON.parse(v[1]) }); appendFileSync(out + "/views.log", `${now().toFixed(2)} ${v[1]}\n`); } catch {}
        const h = /^\s+heard: (.*) \(before: /.exec(x);
        if (h) heard.push({ t: now(), text: h[1] });
        if (x.includes("sound: listening")) listening = true;
        if (/^\s*[\d.]+\s+ready/.test(x)) ready = true;
      }
    }
  })();
  if (!(await until(() => listening && ready, 90))) throw new Error("Cue never got to listening with its model loaded");
  watch = Bun.spawn(["powershell.exe", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", import.meta.dir + "/watch.ps1", "-cue", String(app.pid), "-parent", String(process.pid), "-out", out + "/samples.csv", "-most", String(Math.round(minutes * 60 + 300))], { stdout: "ignore", stderr: "inherit", env: { ...process.env, DEEPINFRA_API_KEY: "" } });
  const start = now();
  say(`Cue is listening. ${turns} questions, one every ${slot.toFixed(0)} s`);
  let next = 0;
  for (let i = 0; i < turns; i++) {
    const at = start + i * slot; await sleep(at - now());
    // Somebody who wants to try Cue goes first, and an hour is too long to keep them waiting. The turn is kept fresh meanwhile.
    if (existsSync(root + "/target/turn.next") && readFileSync(root + "/target/turn.next", "utf8").trim() == "meeting") { why = "a meeting is waiting"; break; }
    try { utimesSync(root + "/target/turn", new Date(), new Date()); } catch {}
    if (app.exitCode !== null) { why = "Cue closed by itself, exit " + app.exitCode; break; }
    if (freemem() < 1.2e9) { why = `memory got short, ${(freemem() / 1e6).toFixed(0)} MB free`; break; }
    const x = questions[i], from = now(), end = await play(x.file);
    await until(() => { const a = onScreen(from); return a.length && now() - a.at(-1)!.t > 2; }, 8);
    const shown = onScreen(from).at(-1), line = shown ? [shown.line, shown.also?.line].filter(Boolean).join(" ") : "";
    const asked = shown && heard.filter((h) => h.t >= from && h.t <= shown.t).at(-1)?.t;
    const right = !!shown && (x.want ? shown.state != "unknown" && new RegExp(x.want, "i").test(line) : shown.state == "unknown" || /check/i.test(line));
    // The talk until the next question, then quiet. Every fifth time it is quiet all the way. Nothing said here should put a line up.
    const talkFrom = now(); let spoken = 0;
    if (i % 5 != 4) while (now() < at + slot * 0.7 && spoken < 4) { await play(talk[next++ % talk.length].file); spoken++; await sleep(2); }
    await sleep(at + slot - 1 - now());
    const extra = onScreen(talkFrom).filter((v) => v.line != shown?.line).length;
    const turn = { at: +(from - start).toFixed(0), q: x.text, line, verdict: !shown ? "silent" : right ? "right" : "wrong", after: shown && +(shown.t - end).toFixed(2), asked: asked && +(asked - end).toFixed(2), answered: asked && +(shown.t - asked).toFixed(2), talk: extra, heard: heard.filter((h) => h.t >= from && h.t < talkFrom).map((h) => [+(h.t - end).toFixed(2), h.text]) };
    appendFileSync(out + "/turns.jsonl", JSON.stringify(turn) + "\n");
    say(`${i + 1}. ${x.text} -> ${line || "nothing"} (${turn.after ?? "-"} s) ${turn.verdict}${extra ? `, and ${extra} more in the talk after it` : ""}`);
  }
  await sleep(2);
} catch (e: any) {
  why = e.message;
  process.exitCode = 1;
} finally {
  watch?.kill(); player.kill(); app?.kill();
}
if (why) console.log(`STOPPED EARLY: ${why}`);
report();
