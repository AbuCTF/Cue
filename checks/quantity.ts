// The other half of quantity.sh: writes the lines for `cue ask`, and judges what came back. A reply is right if it holds every pattern of
// "all" and none of "not"; a reply that matches "false" says something untrue about a limit and is counted on its own. With "none", "I'll check" (NONE) is right as well. "before" is an earlier question: [pattern of its fact, words].
import { existsSync, readFileSync } from "fs";

const root = import.meta.dir + "/..", [set, what, arg] = process.argv.slice(2);
const sets: Record<string, any[]> = JSON.parse(readFileSync(`${root}/checks/questions/${set}.json`, "utf8"));
if (what === "companies") console.log(Object.keys(sets).join(" "));
else if (what === "asks") {
  const facts: any[] = JSON.parse(readFileSync(`${root}/checks/questions/${set}-${arg}.facts.json`, "utf8"));
  const id = (p: string) => facts.find((f) => new RegExp(p, "i").test(f.says))?.id;
  for (const x of sets[arg]) {
    const before = (x.before ?? []).map(([p, words]: string[]) => { if (!id(p)) console.error(`no fact for ${p} in ${arg}, asked without its id`); return `[${id(p) ?? "-"}] ${words} >> `; }).join("");
    console.log(`zzqq | ${before}${x.q}`); // no reply matches "zzqq", so every one is printed
  }
} else {
  const total = { right: 0, wrong: 0, false: 0, check: 0, all: 0 }, bad: string[] = [];
  for (const [co, list] of Object.entries(sets)) for (let run = 1; run <= Number(arg); run++) {
    const file = `${root}/target/quantity/${co}-${run}.out`;
    const got = existsSync(file) ? [...readFileSync(file, "utf8").matchAll(/^ +wanted zzqq, got (\S+): ?(.*)$/gm)] : [];
    if (got.length !== list.length * 3) { console.log(`NOT COMPLETE: ${co} run ${run} has ${got.length} of ${list.length * 3} replies`); continue; }
    got.forEach(([, fact, line], i) => {
      const x = list[i / 3 | 0], has = (p: string) => new RegExp(p, "i").test(line);
      const check = fact === "NONE", untrue = !check && (x.false ?? []).some(has), right = untrue ? false : check ? !!x.none : fact !== "SKIP" && x.all.length > 0 && x.all.every(has) && !(x.not ?? []).some(has);
      total.all++; if (right) total.right++; else if (untrue) total.false++; else if (check) total.check++; else total.wrong++;
      if (!right) bad.push(`${untrue ? "FALSE " : ""}${co}: ${x.q} -> ${fact}: ${line}`);
    });
  }
  console.log(`${total.right} of ${total.all} right. False about a limit ${total.false}. Other wrong line ${total.wrong}. "I'll check" although the file settles it ${total.check}.`);
  const count = new Map<string, number>(); for (const b of bad) count.set(b, (count.get(b) ?? 0) + 1);
  for (const [b, n] of count) console.log(`${String(n).padStart(2)} x ${b}`);
}
