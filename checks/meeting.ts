// A mock meeting with a model on the other side. It gets a role, never the documents. Its words are spoken by an open-weight voice and played to
// the real app at 1% volume. What Cue shows goes back to it as the person's reply. Run it with checks/meeting.sh.
// Writes target/meeting/<short|long>.md (turn by turn) and .json, and Cue's own log to .log. All of it is invented, so it may be written down.
import { readFileSync, writeFileSync, createWriteStream } from "fs";
const root = import.meta.dir + "/..", out = root + "/target/meeting";
// --live is for a person: the other side is heard at normal volume, Cue's panel is on the screen, and the person answers aloud or just watches.
// CUE_LIVE_TEST=1 runs it quiet and off the screen.
const live = process.argv[2] === "--live", loud = live && !process.env.CUE_LIVE_TEST;
const name = live ? "live" : process.argv[2] === "short" ? "short" : "long";
// Harder sound: CUE_SPEED=1.3 talks faster, CUE_VOICES=a,b,c are other Kokoro voices, CUE_NOISE=20 puts a murmur of voices and a hiss that
// many dB under the speech. CUE_SET=brackenfold is the other company.
const speed = Number(process.env.CUE_SPEED ?? 1), snr = process.env.CUE_NOISE ? Number(process.env.CUE_NOISE) : undefined;
const voices = process.env.CUE_VOICES?.split(",");
const SETS = {
  larkfield: { files: ["samples/larkfield/deck.md", "samples/larkfield/security-and-support.md", "samples/larkfield/call-notes.txt"], company: "Larkfield, a company that sells warehouse planning software", sites: "warehouses" },
  brackenfold: { files: ["checks/questions/brackenfold.md"], company: "Brackenfold, a company that sells software for veterinary practices", sites: "practices and vets" },
};
const setName = (process.env.CUE_SET ?? "larkfield") as keyof typeof SETS, SET = SETS[setName];
if (!SET) { console.log("NOT RUN: no such set"); process.exit(1); }
const prefix = setName == "larkfield" ? "" : setName + "-";
// "again" says the words of the last such meeting once more, so two versions of the app or two kinds of sound can be compared.
const again = process.argv[3] === "again";
const tag = [prefix + name, again && "again", speed != 1 && "speed" + speed, voices && "voices", snr !== undefined && "noise" + snr].filter(Boolean).join("-");
const last: any[] = again ? JSON.parse(require("fs").readFileSync(import.meta.dir + "/../target/meeting/" + prefix + name + ".json", "utf8")) : [];
const key = process.env.DEEPINFRA_API_KEY;
if (!key) { console.log("NOT RUN: no key. Run checks/meeting.sh"); process.exit(1); }
const CHAT = "deepseek-ai/DeepSeek-V4.1-Flash-1214", VOICE = "hexgrad/Kokoro-82M", MOST_CENTS = 40;
const now = () => performance.now() / 1000, sleep = (s: number) => Bun.sleep(Math.max(0, s * 1000));
const say = (...a: any[]) => (live ? console.log(...a) : console.log(now().toFixed(1).padStart(6), ...a)); // a person needs no clock
let spent = 0; // dollars, as DeepInfra estimates them. Cue's own calls are not in it

async function post(path: string, body: object) {
  if (spent * 100 > MOST_CENTS) throw new Error("the money limit was reached");
  for (let i = 0; ; i++) {
    const r = await fetch("https://api.deepinfra.com/v1/openai/" + path, { method: "POST", redirect: "error", headers: { authorization: `Bearer ${key}`, "content-type": "application/json" }, body: JSON.stringify(body), signal: AbortSignal.timeout(60_000) }).catch(() => null);
    if (r?.ok) return r;
    if (i == 2) throw new Error(`DeepInfra ${path}: ${r ? r.status : "no connection"}`);
    await sleep(1);
  }
}
async function chat(system: string, user: string, most: number, effort = "none") {
  const j: any = await (await post("chat/completions", { model: CHAT, temperature: effort == "none" ? 0.7 : 0, max_tokens: most, reasoning_effort: effort, messages: [{ role: "system", content: system }, { role: "user", content: user }] })).json();
  spent += j.usage?.estimated_cost ?? 0;
  return String(j.choices[0].message.content ?? "").trim();
}

async function speech(text: string, who: string) {
  const b = Buffer.from(await (await post("audio/speech", { model: VOICE, input: text, voice: who, speed, response_format: "wav" })).arrayBuffer());
  spent += text.length * 0.62e-6; // Kokoro's price per letter
  const rate = b.readUInt32LE(24), at = b.indexOf("data") + 8;
  return { rate, s: new Int16Array(b.buffer.slice(b.byteOffset + at, b.byteOffset + at + ((b.length - at) & ~1))) };
}
/** Writes a 16-bit file, quiet unless a person is to hear it. */
function save(file: string, rate: number, samples: Int16Array | number[]) {
  const part = Int16Array.from(samples, (x) => Math.max(-32768, Math.min(32767, Math.round(x / (loud ? 1 : 100)))));
  const h = Buffer.alloc(44);
  h.write("RIFF", 0); h.writeUInt32LE(36 + part.length * 2, 4); h.write("WAVEfmt ", 8); h.writeUInt32LE(16, 16); h.writeUInt16LE(1, 20); h.writeUInt16LE(1, 22);
  h.writeUInt32LE(rate, 24); h.writeUInt32LE(rate * 2, 28); h.writeUInt16LE(2, 32); h.writeUInt16LE(16, 34); h.write("data", 36); h.writeUInt32LE(part.length * 2, 40);
  writeFileSync(file, Buffer.concat([h, Buffer.from(part.buffer)]));
}
/** The words as a file, without the silence around them. Returns its length in seconds. */
async function voice(text: string, who: string, file: string) {
  const { rate, s } = await speech(text, who);
  let from = 0, to = s.length;
  while (from < to && Math.abs(s[from]) < 300) from++;
  while (to > from && Math.abs(s[to - 1]) < 300) to--;
  const part = s.slice(Math.max(0, from - rate / 10), Math.min(s.length, to + rate / 20));
  save(file, rate, part);
  return part.length / rate;
}
/** Twenty seconds of four voices over each other and a soft hiss, `db` under the loudness of one voice. All of it is made here. */
async function murmur(db: number, file: string) {
  const texts = ["Well I put the kettle on and then the post came, so we never did get to the garden that morning.",
    "The train was late again, about half an hour, and nobody on the platform seemed to know why.",
    "She said the blue one would suit the hallway better, though I still think it looks a bit cold.",
    "We could try the little place round the corner, they do a decent soup and it's never too busy."];
  const parts = await Promise.all(texts.map((t, i) => speech(t, ["af_bella", "bm_george", "af_nicole", "am_eric"][i])));
  const rate = parts[0].rate, rms = (x: ArrayLike<number>) => Math.sqrt(Array.from(x).reduce((a, v) => a + v * v, 0) / x.length);
  let smooth = 0;
  const mix = Array.from({ length: rate * 20 }, (_, n) => parts.reduce((a, p, i) => a + p.s[(n + i * rate * 2) % p.s.length], 0) + (smooth = 0.85 * smooth + (Math.random() - 0.5) * 600));
  const one = parts.reduce((a, p) => a + rms(p.s), 0) / parts.length, scale = one / 10 ** (db / 20) / rms(mix);
  save(file, rate, mix.map((x) => x * scale));
}

// ---- the other side ----
const BUYER = `You are in a live video meeting. You are on a small team that is thinking about investing in ${SET.company}, and perhaps using it in one of your own companies. You want to find out: how the revenue is growing, whether customers stay, how long the money lasts, what it costs, how safe and reliable it is, and what happens if you leave.
You have not seen any of their documents. Speak the way people really talk in a meeting: short, natural, one to three sentences, contractions, sometimes a "so" or "okay". No lists, no stage directions, no names in front, no quotation marks. Write figures and abbreviations so that they can be read aloud. Never invent what they said.
Reply with only the words you say next.`;
type Turn = { kind: string; who: string; ask: string; reply: boolean; then?: "more" | "back"; cutIn?: boolean };
const [A, B, C] = voices ?? ["am_michael", "bf_emma", "am_adam"];
const LONG: Turn[] = [
  { kind: "small talk", who: A, reply: false, ask: "Open with a friendly greeting and small talk. Ask nothing about their business." },
  { kind: "question", who: A, reply: true, ask: "Ask your first real question, about their revenue or growth." },
  { kind: "follow-up", who: A, reply: true, ask: "Ask a follow-up about what they just told you, using words like 'that' or 'it'." },
  { kind: "question", who: B, reply: true, then: "more", ask: "You are a second person on your team. Ask whether their customers stay or leave." },
  { kind: "two questions", who: B, reply: true, ask: "Ask two different questions in one go, about cash and about how long it lasts or about spending." },
  { kind: "remark", who: A, reply: false, then: "back", ask: "Say something about yourself or the meeting that needs no answer at all. No question." },
  { kind: "question", who: A, reply: true, ask: "Ask about security: audits, certificates or where the data is kept." },
  { kind: "interruption", who: C, reply: true, cutIn: true, ask: "You are a third person. You cut in: start with 'Sorry, can I jump in' and ask what happens when the system goes down." },
  { kind: "question", who: C, reply: true, ask: "Ask what it would cost you, for your number of " + SET.sites + ", which you say." },
  { kind: "worry, no question", who: B, reply: true, ask: "Voice a worry about leaving them later or being locked in, as a statement, without asking a question." },
  { kind: "question they may not know", who: A, reply: true, ask: "Ask something specific that a company may well not have written down, such as a competitor, a valuation or a hiring plan." },
  { kind: "thanks", who: A, reply: false, ask: "Thank them and wrap up the meeting. Ask nothing." },
];
const SHORT: Turn[] = [LONG[0], { ...LONG[1], then: "more" }, { ...LONG[2], then: "back" }, LONG[11]];
const turns = name == "short" ? SHORT : LONG;

// ---- the app ----
type View = { t: number; state: string; line?: string; source?: string; question?: string; points?: { text: string; source: string }[]; next?: string };
const views: View[] = [], heard: { t: number; text: string }[] = [];
let listening = false, ready = false;
const player = Bun.spawn(["powershell.exe", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", import.meta.dir + "/speak.ps1"], { stdin: "pipe", stdout: "pipe", stderr: "inherit", env: { ...process.env, DEEPINFRA_API_KEY: "" } });
const said: string[] = []; let pid = "";
(async () => { let rest = ""; for await (const c of player.stdout) { rest += Buffer.from(c).toString(); const l = rest.split("\n"); rest = l.pop()!; for (const x of l.map((x) => x.trim())) x.startsWith("pid ") ? (pid = x.slice(4)) : said.push(x); } })();
async function until(what: () => unknown, seconds: number) { const end = now() + seconds; while (!what()) { if (now() > end) return false; await sleep(0.03); } return true; }

let app: ReturnType<typeof Bun.spawn> | undefined;
const log = createWriteStream(`${out}/${tag}.log`);
const done: any[] = [];
let over = false, quit = () => {};
/** Ctrl C, or Cue closed by hand: the voice stops at once and Cue is asked to quit. */
async function end(why: string) {
  if (over) return;
  over = true;
  player.kill();
  quit();
  if (app) await Promise.race([app.exited, sleep(4)]);
  app?.kill();
  say(`\n${why} after ${done.length} of ${turns.length} turns. The meeting is over.`);
  process.exit(live ? 0 : 1); // outside --live nobody should be closing anything
}
process.on("SIGINT", () => end("Stopped"));
try {
  if (!(await until(() => pid, 30))) throw new Error("the player didn't start");
  // No switch is taken over from outside: one of them turns the hiding from capture off.
  const env: Record<string, string | undefined> = { ...process.env, CUE_SHOWN: undefined, CUE_HANG: undefined, CUE_ASIDE: undefined, CUE_GAIN: undefined, CUE_DATA: "1", CUE_START: "1", CUE_HEARD: "1", CUE_QUIT: name == "short" ? "240" : "520", WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: "--remote-debugging-port=9377 --remote-debugging-address=127.0.0.1" };
  if (!loud) Object.assign(env, { CUE_ASIDE: "-9000", CUE_GAIN: "100" });
  app = Bun.spawn([out + "/cue.exe", "--app", pid], { cwd: root, stdout: "ignore", stderr: "pipe", env });
  // For meeting.sh, which ends both if this script is stopped without the chance to do it.
  writeFileSync(out + "/pids", `${app.pid} ${pid}\n`);
  app.exited.then(() => { if (!over) end("Cue was closed"); });
  (async () => {
    let rest = "";
    for await (const c of app!.stderr as ReadableStream) {
      rest += Buffer.from(c).toString(); const l = rest.split("\n"); rest = l.pop()!;
      for (const x of l) {
        log.write(x + "\n");
        const v = /^\s*[\d.]+\s+(\{.*\})\s*$/.exec(x), h = /^\s+heard: (.*) \(before: /.exec(x);
        if (v) try { views.push({ t: now(), ...JSON.parse(v[1]) }); } catch {}
        if (h) heard.push({ t: now(), text: h[1] });
        if (x.includes("sound: listening")) listening = true;
        if (/^\s*[\d.]+\s+ready/.test(x)) ready = true;
      }
    }
  })();
  if (!(await until(() => listening && ready, 90))) throw new Error("Cue never got to listening with its model loaded");
  // the panel's page, for "Answer, or more" and "Where was I"
  let page: any;
  for (let i = 0; i < 100 && !page; i++) { try { page = ((await (await fetch("http://127.0.0.1:9377/json")).json()) as any[]).find((x) => x.url.includes("panel.html")); } catch {} await sleep(0.1); }
  if (!page) throw new Error("the panel's page wasn't found");
  const ws = new WebSocket(page.webSocketDebuggerUrl); await new Promise((r, x) => { ws.onopen = r; ws.onerror = x; });
  let id = 0;
  const press = (what: string) => ws.send(JSON.stringify({ id: ++id, method: "Runtime.evaluate", params: { expression: `void __TAURI__.core.invoke("menu", { what: "${what}" })` } }));
  quit = () => press("quit");
  if (snr !== undefined) {
    await murmur(snr, `${out}/noise.wav`);
    player.stdin.write(`noise ${out}/noise.wav\n`); player.stdin.flush();
    await sleep(2);
  }
  say("Cue is listening, the meeting starts");

  const history: string[] = [];
  const next = async (t: Turn, i: number) => {
    const words: string = last[i]?.said ?? (await chat(BUYER, `${history.length ? "The meeting so far:\n" + history.join("\n") : "The meeting is just starting."}\n\nWhat to do now: ${t.ask}`, 90)).replace(/^["']|["']$/g, "").replace(/\s+/g, " ");
    const file = `${out}/${tag}-${i + 1}.wav`;
    const who = voices?.[[A, B, C].indexOf(t.who)] ?? t.who;
    return { words, file, long: await voice(words, who, file) };
  };
  // What Cue heard starts over when it takes a turn to be finished, so the pieces are put together.
  const whole = (texts: string[]) => texts.filter((t, i) => !texts[i + 1] || !texts[i + 1].startsWith(t.slice(0, 8))).join(" ") || undefined;
  const answers = (from: number) => views.filter((v) => v.t >= from && (v.state == "answer" || v.state == "unknown" || v.state == "problem" || v.state == "offline"));
  let early: ReturnType<typeof next> | undefined;
  for (const [i, t] of turns.entries()) {
    const line = await (early ?? next(t, i)); early = undefined;
    // An interruption can't wait to be written until the reply before it is on the screen.
    if (turns[i + 1]?.cutIn) early = next(turns[i + 1], i + 1);
    const start = now();
    said.length = 0;
    player.stdin.write(line.file + "\n"); player.stdin.flush();
    if (!(await until(() => said.includes("start"), 10))) throw new Error("the player didn't play");
    const from = now();
    if (live) say(`${i + 1}. ${line.words}`);
    if (!(await until(() => said.includes("done"), line.long + 10))) throw new Error("the player didn't finish");
    const end = now();
    // Wait for the reply: up to 7 s, or until the newest one has stood for 2 s.
    await until(() => { const a = answers(from); return a.length && now() - a.at(-1)!.t > 2 && now() - end > 2; }, 7);
    const got = answers(from), turn: any = { n: i + 1, kind: t.kind, voice: t.who, needs: t.reply, said: line.words, seconds: +line.long.toFixed(1),
      heard: whole(heard.filter((h) => h.t >= from).map((h) => h.text)), shown: got.map((v) => ({ state: v.state, line: v.line, source: v.source, after: +(v.t - end).toFixed(2) })),
      asked: views.filter((v) => v.t >= from && v.state == "ask").map((v) => v.question) };
    // A person goes on reading and answering aloud for a fixed time, shorter when they are cut off. What Cue shows meanwhile is the reply.
    if (live) {
      await sleep(end + (turns[i + 1]?.cutIn ? 3 : 8) - now());
      const shown = views.filter((v) => v.t >= from).flatMap((v) => v.line ?? v.points?.map((p) => p.text) ?? []);
      history.push(`You (or a colleague): ${line.words}`, `Them: ${[...new Set(shown)].join(" ") || "(you didn't catch the reply, carry on)"}`);
      done.push(turn);
      continue;
    }
    // Nothing came, so the person presses "Answer, or more", as they would.
    if (!got.length && t.reply) {
      const at = now(); press("test-more");
      await until(() => answers(at).length, 6);
      const v = answers(at)[0];
      turn.pressed = v ? { state: v.state, line: v.line, source: v.source, after: +(v.t - at).toFixed(2) } : "nothing came";
    }
    const reply = [...got.map((v) => v.line), turn.pressed?.line].filter(Boolean).join(" ");
    const first = got[0]?.t ?? now();
    if (t.then == "more" && reply) {
      const at = now(); press("test-more");
      await until(() => views.some((v) => v.t >= at && v.state == "more"), 12);
      const v = views.find((v) => v.t >= at && v.state == "more");
      turn.more = v ? { after: +(v.t - at).toFixed(2), points: v.points?.map((p) => ({ line: p.text, source: p.source })) } : "no longer answer within 12 s";
      if (v) await sleep(3);
    }
    if (t.then == "back") {
      const at = now(); press("test-back");
      await until(() => views.some((v) => v.t >= at && v.state == "lost"), 3);
      const v = views.find((v) => v.t >= at && v.state == "lost");
      turn.back = v ? { line: v.line, next: v.next ?? null } : "nothing";
      if (v) await sleep(2);
    }
    done.push(turn);
    history.push(`You (or a colleague): ${line.words}`, `Them: ${reply || "(says nothing)"}`);
    say(`${turn.n}. [${t.kind}] ${line.words}`);
    say(`   -> ${turn.shown.map((s: any) => `${s.line ?? s.state} (${s.after} s)`).join(" / ") || (turn.pressed ? "nothing, then pressed: " + (turn.pressed.line ?? turn.pressed) : "nothing")}`);
    // Reading what is on the screen, 2 to 4 s. An interruption doesn't let the person finish.
    if (turns[i + 1]) await sleep(turns[i + 1].cutIn ? first + 0.4 - now() : Math.max(2 + Math.random() * 2 - (now() - first), 0.8));
  }
  over = true;
  press("quit");
  await Promise.race([app.exited, sleep(5)]);
} catch (e: any) {
  say(live ? "The meeting could not go on:" : "STOPPED:", e.message);
  process.exitCode = 1;
} finally {
  try { player.stdin.end(); } catch {}
  player.kill(); app?.kill();
}

// ---- marking ----
if (!done.length) process.exit(1);
if (live) say("\nThe meeting is over. Marking the answers...");
const facts: any[] = JSON.parse(readFileSync(root + "/data/test/facts.json", "utf8"));
const used = new Set(facts.map((f) => f.file as string));
const docs = Object.fromEntries(SET.files.filter((f) => used.has(f.split("/").at(-1)!)).map((f) => [f.split("/").at(-1)!.replace(/\.[^.]*$/, ""), readFileSync(`${root}/${f}`, "utf8")]));
/** How many of the words that were said Cue did not get, as a share. */
function missedWords(said: string, got = "") {
  const w = (x: string) => x.toLowerCase().replace(/[^a-z0-9' ]+/g, " ").split(" ").filter(Boolean), a = w(said), b = w(got);
  let row = b.map((_, j) => j + 1);
  for (let i = 0; i < a.length; i++) { let diag = i, left = i + 1; row = row.map((up, j) => { const v = Math.min(up + 1, left + 1, diag + (a[i] == b[j] ? 0 : 1)); diag = up; return (left = v); }); }
  return (row.at(-1) ?? a.length) / Math.max(1, a.length);
}
const figures = (s: string) => (s.match(/\d[\d,]*(?:\.\d+)?/g) ?? []).map((x) => x.replace(/,/g, ""));
const MARK = `You mark one turn of a meeting. A private helper shows one person a short line to say, taken from that person's documents. You get the documents, the meeting before this turn, what the other side just said, and what the helper showed.
Reply with only JSON: {"needs_reply": true or false, "verdict": "...", "why": "one short sentence"}
needs_reply: did they ask something, or voice a worry, that the person should respond to now?
verdict, one of:
right: it answers what was asked, correctly by the documents. Saying "I'll check that" is right only if the documents do not answer it.
partial: it answers part of what was asked (for example one of two questions), correctly.
wrong: it states something the documents don't support, answers a different question, or says it will check although the documents do answer.
missed: a reply was needed and nothing was shown.
unneeded: no reply was needed and something was shown.
quiet: no reply was needed and nothing was shown.`;
await Promise.all(done.map(async (t, i) => {
  const shown = t.shown.map((s: any) => s.line).filter(Boolean);
  const before = done.slice(0, i).flatMap((d) => [`Other side: ${d.said}`, `Person: ${d.shown.map((s: any) => s.line).join(" ") || d.pressed?.line || "(nothing)"}`]).join("\n");
  try {
    const raw = await chat(MARK, `Documents:\n${Object.entries(docs).map(([n, d]) => `--- ${n} ---\n${d}`).join("\n")}\n\nBefore:\n${before || "(start)"}\n\nThe other side said: ${t.said}\n\nThe helper showed: ${shown.join(" | ") || "(nothing)"}`, 1500, "low");
    t.mark = JSON.parse(raw.slice(raw.indexOf("{"), raw.lastIndexOf("}") + 1));
  } catch (e: any) { t.mark = { verdict: "unmarked", why: e.message }; }
  // Figures are checked here: each one must stand in the documents, and in the one named as the source.
  const all = [...t.shown, ...(t.pressed?.line ? [t.pressed] : []), ...(t.more?.points ?? [])];
  t.figures = all.flatMap((s: any) => figures(s.line ?? "").flatMap((n) =>
    !figures(Object.values(docs).join("\n")).includes(n) ? [`${n} is in no document`] : s.source && docs[s.source] && !figures(docs[s.source]).includes(n) ? [`${n} is not in ${s.source}, the source shown`] : []));
}));
// The reply to the whole of what was said is the last one. One from before the end of speech was for only a part of it.
const times = done.filter((t) => t.needs && t.shown.at(-1)?.after > 0).map((t) => t.shown.at(-1).after).sort((a, b) => a - b);
const early = done.filter((t) => t.shown.some((s: any) => s.after < 0)).map((t) => t.n);
for (const t of done) t.wordsWrong = +(missedWords(t.said, t.heard) * 100).toFixed(0);
const wrongWords = done.reduce((a, t) => a + t.wordsWrong, 0) / done.length;
const count: Record<string, number> = {};
for (const t of done) count[t.mark.verdict] = (count[t.mark.verdict] ?? 0) + 1;
const md = [`# Mock meeting, ${tag}: ${done.length} of ${turns.length} turns, ${new Date().toISOString().slice(0, 16)}`,
  `Marks: ${Object.entries(count).map(([k, v]) => `${v} ${k}`).join(", ")}. Reply to the whole question, after the end of speech: ${times.length ? `median ${times[times.length >> 1]} s, slowest ${times.at(-1)} s, ${times.filter((x) => x <= 2).length} of ${times.length} within 2 s` : "none"}. Something appeared while they were still talking in turns: ${early.join(", ") || "none"}. Words heard wrong, on average over the turns: ${wrongWords.toFixed(0)}% (numbers written as digits count too). Spent by the harness: ${(spent * 100).toFixed(2)} cents.`,
  ...done.map((t) => [`\n## ${t.n}. ${t.kind} (${t.voice}, ${t.seconds} s)`, `They said: ${t.said}`, `Cue heard (${t.wordsWrong}% wrong): ${t.heard ?? "(nothing)"}`,
    `Cue showed: ${t.shown.map((s: any) => `"${s.line ?? s.state}" [${s.source ?? "no source"}] ${s.after} s after speech ended`).join("; ") || "nothing"}`,
    t.pressed && `Pressed "Answer, or more": ${t.pressed.line ? `"${t.pressed.line}" [${t.pressed.source ?? "no source"}] after ${t.pressed.after} s` : t.pressed}`,
    t.more && `Longer answer: ${t.more.points ? `after ${t.more.after} s: ${t.more.points.map((p: any) => `"${p.line}" [${p.source}]`).join("; ")}` : t.more}`,
    t.back && `Where was I: ${t.back.line ? `"${t.back.line}"${t.back.next ? `, next: "${t.back.next}"` : ""}` : t.back}`,
    `Mark: ${t.mark.verdict}${t.mark.needs_reply === undefined ? "" : `, reply needed: ${t.mark.needs_reply ? "yes" : "no"}`}. ${t.mark.why ?? ""}`,
    t.figures.length && `FIGURES: ${t.figures.join(", ")}`].filter(Boolean).join("\n"))].join("\n");
writeFileSync(`${out}/${tag}.md`, md + "\n");
writeFileSync(`${out}/${tag}.json`, JSON.stringify(done, null, 1));
if (live) {
  const asked = done.filter((t) => t.mark.needs_reply), of = (...v: string[]) => asked.filter((t) => v.includes(t.mark.verdict)).length;
  const uncalled = done.filter((t) => t.mark.verdict == "unneeded").length, unmarked = done.filter((t) => t.mark.verdict == "unmarked").length;
  say(`\nQuestions and worries: ${asked.length}. Cue was right on ${of("right")}, partly right on ${of("partial")}, wrong or silent on ${asked.length - of("right", "partial")}.`);
  if (times.length) say(`Its answer came ${times[times.length >> 1].toFixed(1)} s after the question ended, typically, and ${times.at(-1).toFixed(1)} s at the slowest.`);
  if (uncalled) say(`It also showed something ${uncalled == 1 ? "once" : uncalled + " times"} when nothing was asked.`);
  if (unmarked) say(`${unmarked} could not be marked.`);
  say("A model did the marking, so take it as a guide. Every turn: target\\meeting\\live.md");
} else console.log("\n" + md);
process.exit(process.exitCode ?? 0);
