// Answers the files screen's question for a mock meeting, as a person would: of two facts that disagree, the one that holds the right
// value stays. Run by meeting.sh after `cue facts`, for a set whose meeting.json has "pick". It only touches data/test.
import { existsSync, readFileSync, rmSync, writeFileSync } from "fs";

const root = import.meta.dir + "/..", set = process.argv[2];
const { pick } = JSON.parse(readFileSync(`${root}/checks/questions/${set}.meeting.json`, "utf8"));
const found = readFileSync(`${root}/target/meeting/facts.log`, "utf8").split("\n").flatMap((l) => { const m = l.trim().match(/^Disagree on (.*): ([^:]+)$/); return m ? [m] : []; });
let facts: any[] = JSON.parse(readFileSync(`${root}/data/test/facts.json`, "utf8"));
const settled = new Set<string>();
for (const [, about, ids] of found) {
  const these = facts.filter((f) => ids.split(", ").includes(f.id)), right = these.filter((f) => pick.some((v: string) => f.says.includes(v)));
  if (right.length && right.length < these.length) {
    facts = facts.filter((f) => !these.includes(f) || right.includes(f));
    right.forEach((f) => pick.filter((v: string) => f.says.includes(v)).forEach((v: string) => settled.add(v)));
    console.log(`Picked on "${about}": ${right.map((f) => f.says).join(" / ")} Dropped: ${these.filter((f) => !right.includes(f)).map((f) => f.says).join(" / ")}`);
  } else console.log(`Both kept on "${about}": ${these.map((f) => f.says).join(" / ")}`);
}
for (const v of pick) if (!settled.has(v)) console.log(`NOT ASKED: Cue found no disagreement about "${v}", so both versions stay in its facts`);
writeFileSync(`${root}/data/test/facts.json`, JSON.stringify(facts, null, 2));
// As after the last answer on the files screen: compared, no question open.
writeFileSync(`${root}/data/test/both.json`, "[]");
if (existsSync(`${root}/data/test/uncompared`)) rmSync(`${root}/data/test/uncompared`);
console.log(`${facts.length} facts for the call`);
