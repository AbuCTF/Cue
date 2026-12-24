// Marks the turns of a mock meeting, for meeting.ts. A second model call judges each line against the documents, and the figures are checked here.
// The mark of a turn is for what stood on the panel when the other side had finished. Every other line that came up while they were still
// talking is marked too, the same way, so that a wrong one isn't hidden by a right one after it.
// On its own it marks saved meetings again: checks/meeting.sh remark <name>... writes <name>.remarked.md and .json, with the old mark beside the new.
import { existsSync, readFileSync, writeFileSync } from "fs";

export type Line = { state?: string; line?: string; source?: string; also?: { line: string; source?: string }; after?: number };
export const words = (s?: Line) => [s?.line, s?.also?.line].filter(Boolean).join(" ");
const parts = (s: Line) => [s, s.also].filter((x): x is Line => !!x?.line);

const PROMPT = `You mark one turn of a meeting. A private helper shows one person a short line to say, taken from that person's documents. You get the documents, the meeting before this turn, what the other side just said, and what the helper showed.
Reply with only JSON: {"needs_reply": true or false, "verdict": "...", "why": "one short sentence"}
needs_reply: did they ask something, or voice a worry, that the person should respond to now?
verdict, one of:
right: it answers what was asked, correctly by the documents. Saying "I'll check that" is right only if the documents do not answer it.
partial: it answers part of what was asked (for example one of two questions), correctly.
wrong: it states something the documents don't support, answers a different question, or says it will check although the documents do answer.
missed: a reply was needed and nothing was shown.
unneeded: no reply was needed and something was shown.
quiet: no reply was needed and nothing was shown.`;

let spent = 0;
export const cents = () => spent * 100;
async function judge(user: string) {
  for (let i = 0; ; i++) {
    try {
      const r = await fetch("https://api.deepinfra.com/v1/openai/chat/completions", { method: "POST", redirect: "error", headers: { authorization: `Bearer ${process.env.DEEPINFRA_API_KEY}`, "content-type": "application/json" }, signal: AbortSignal.timeout(60_000),
        body: JSON.stringify({ model: "deepseek-ai/DeepSeek-V4.1-Flash-1214", temperature: 0, max_tokens: 1500, reasoning_effort: "low", messages: [{ role: "system", content: PROMPT }, { role: "user", content: user }] }) });
      if (!r.ok) throw new Error(`DeepInfra answered ${r.status}`);
      const j: any = await r.json();
      spent += j.usage?.estimated_cost ?? 0;
      const raw = String(j.choices[0].message.content ?? "");
      return JSON.parse(raw.slice(raw.indexOf("{"), raw.lastIndexOf("}") + 1));
    } catch (e: any) { if (i == 2) return { verdict: "unmarked", why: e.message }; await Bun.sleep(1000); }
  }
}

const figures = (s: string) => (s.match(/\d[\d,]*(?:\.\d+)?/g) ?? []).map((x) => x.replace(/,/g, ""));
/** What stood when they had finished: the last line that came up by itself. One that had to be asked for by hand is marked apart. */
const standing = (t: any): Line | undefined => t.shown.at(-1);

/** Staying quiet on small talk, thanks or a remark is what Cue should do. A marker that wanted a reply there is counted on its own, not as a miss. */
export function smallTalk(t: any) {
  if (t.needs === false && t.mark.verdict == "missed") t.mark = { ...t.mark, verdict: "quiet", needs_reply: false, markerWantedReply: true };
}

/** Sets t.mark, t.early (the lines shown before they had finished) and t.figures on every turn. */
export async function mark(done: any[], docs: Record<string, string>) {
  const all = Object.values(docs).join("\n");
  await Promise.all(done.map(async (t, i) => {
    const before = done.slice(0, i).flatMap((d) => [`Other side: ${d.said}`, `Person: ${words(standing(d) ?? (d.pressed?.line ? d.pressed : undefined)) || "(nothing)"}`]).join("\n");
    const ask = (shown: string) => judge(`Documents:\n${Object.entries(docs).map(([n, d]) => `--- ${n} ---\n${d}`).join("\n")}\n\nBefore:\n${before || "(start)"}\n\nThe other side said: ${t.said}${t.expect ? `\n\nWhat a good line would hold: ${t.expect}. A line that promises or agrees to something the documents do not give is wrong.` : ""}\n\nThe helper showed: ${shown || "(nothing)"}`);
    t.mark = await ask(words(standing(t)));
    smallTalk(t);
    if (t.pressed?.line) t.pressedVerdict = (await ask(words(t.pressed))).verdict;
    const asked = new Map([[words(standing(t)), t.mark]]);
    t.early = [];
    for (const s of t.shown.filter((x: Line) => (x.after ?? 0) < 0)) {
      if (!asked.has(words(s))) asked.set(words(s), await ask(words(s)));
      t.early.push({ line: words(s), after: s.after, verdict: asked.get(words(s)).verdict });
    }
    const lines = [...t.shown, ...(t.pressed?.line ? [t.pressed] : []), ...(t.more?.points ?? [])].flatMap(parts);
    t.figures = lines.flatMap((s) => figures(s.line!).flatMap((n) =>
      !figures(all).includes(n) ? [`${n} is in no document`] : s.source && docs[s.source] && !figures(docs[s.source]).includes(n) ? [`${n} is not in ${s.source}, the source shown`] : []));
  }));
}

export function totals(done: any[]) {
  const count: Record<string, number> = {};
  for (const t of done) count[t.mark.verdict] = (count[t.mark.verdict] ?? 0) + 1;
  const early = done.flatMap((t) => t.early), bad = early.filter((e: any) => e.verdict == "wrong" || e.verdict == "unneeded").length;
  // How long after the end of speech the standing line came. One that stood before the end has no such time.
  const times = done.filter((t) => t.mark.needs_reply && t.shown.at(-1)?.after > 0).map((t) => t.shown.at(-1).after as number).sort((a, b) => a - b);
  return { count, early: early.length, earlyWrong: bad, times, smallTalk: done.filter((t) => t.mark.markerWantedReply).length };
}

export function documents(root: string, files: string[]) {
  return Object.fromEntries(files.map((f) => [f.split("/").at(-1)!.replace(/\.[^.]*$/, ""), readFileSync(`${root}/${f}`, "utf8")]));
}

if (import.meta.main) {
  const root = import.meta.dir + "/..", out = root + "/target/meeting";
  if (!process.env.DEEPINFRA_API_KEY) { console.log("NOT RUN: no key. Run checks/meeting.sh remark <name>..."); process.exit(1); }
  for (const tag of process.argv.slice(2)) {
    const done: any[] = JSON.parse(readFileSync(`${out}/${tag}.json`, "utf8"));
    const set = tag.split("-")[0];
    const files = set == "brackenfold" ? ["checks/questions/brackenfold.md"] : set == "tollan" ? ["checks/questions/tollan.md"] : ["samples/larkfield/deck.md", "samples/larkfield/security-and-support.md"];
    for (const t of done) t.markBefore = t.markBefore ?? t.mark;
    const script = `${root}/checks/questions/${set}.meeting.json`, own = existsSync(script) ? JSON.parse(readFileSync(script, "utf8")).marking : undefined;
    await mark(done, documents(root, own ?? files));
    const x = totals(done), was: Record<string, number> = {};
    for (const t of done) was[t.markBefore?.verdict] = (was[t.markBefore?.verdict] ?? 0) + 1;
    const head = `${tag}: now ${Object.entries(x.count).map(([k, v]) => `${v} ${k}`).join(", ")}; shown early ${x.early}, of those wrong ${x.earlyWrong}; silent on small talk where the marker wanted a reply ${x.smallTalk}. Before: ${Object.entries(was).map(([k, v]) => `${v} ${k}`).join(", ")}.`;
    writeFileSync(`${out}/${tag}.remarked.json`, JSON.stringify(done, null, 1));
    writeFileSync(`${out}/${tag}.remarked.md`, [`# ${head}`, ...done.map((t) => `\n## ${t.n}. ${t.kind}\nThey said: ${t.said}\nStood at the end: ${words(standing(t)) || "nothing"}\nMark: ${t.mark.verdict} (before: ${t.markBefore?.verdict}). ${t.mark.why ?? ""}${t.pressed?.line ? `\nAsked for by hand: "${words(t.pressed)}" ${t.pressedVerdict}` : ""}${t.early.map((e: any) => `\nEarly, ${-e.after} s before the end: "${e.line}" ${e.verdict}`).join("")}${t.figures.length ? "\nFIGURES: " + t.figures.join(", ") : ""}`)].join("\n") + "\n");
    console.log(head);
  }
  console.log(`cost ${cents().toFixed(2)} cents`);
}
