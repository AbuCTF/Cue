// Which of the facts a buyer would ask about are in a reading of a company's files? The list is written by hand from the documents, in
// checks/questions/<set>.yardstick.json: [what, [patterns one fact must all match], [what the same fact must also say: the condition]].
// bun checks/yardstick.ts <set> <facts.json>...
import { readFileSync } from "fs";

const [set, ...readings] = process.argv.slice(2);
const list: [string, string[], string[]?][] = JSON.parse(readFileSync(`${import.meta.dir}/questions/${set}.yardstick.json`, "utf8"));
const hits = (says: string, patterns: string[] = []) => patterns.every((p) => new RegExp(p, "i").test(says));
const times: Record<string, number> = {};
for (const file of readings) {
  const says: string[] = JSON.parse(readFileSync(file, "utf8")).map((f: any) => f.says);
  const missing: string[] = [], bare: string[] = [];
  for (const [what, value, condition] of list) {
    const of = says.filter((s) => hits(s, value));
    if (!of.length) missing.push(what);
    else if (condition && !of.some((s) => hits(s, condition))) bare.push(what);
    else continue;
    times[what] = (times[what] ?? 0) + 1;
  }
  console.log(`${file.split("/").at(-1)}: ${says.length} facts. Of ${list.length} asked about, ${list.length - missing.length - bare.length} whole, ${missing.length} missing, ${bare.length} without the condition.`);
  if (missing.length) console.log("  missing: " + missing.join("; "));
  if (bare.length) console.log("  no condition: " + bare.join("; "));
}
if (readings.length > 1) console.log("Not whole in how many readings: " + (Object.entries(times).sort((a, b) => b[1] - a[1]).map(([w, n]) => `${w} ${n}`).join("; ") || "none"));
