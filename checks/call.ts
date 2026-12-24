// How often the menu opened between the first word heard of a question and its answer.
import { readFileSync as r } from "fs";
const lines = (f: string) => r(f, "utf8").split("\n").map((l) => [parseFloat(l), l] as [number, string]).filter(([t]) => t > 0);
const spans: [number, number][] = []; let from = 0;
for (const [t, l] of lines("target/call.log")) { if (l.includes("heard:") && !from) from = t; if (/"state":"(answer|unknown)"/.test(l) && from) { spans.push([from, t]); from = 0; } }
let at = 0, all = 0, during = 0;
for (const [t, l] of lines("target/call-menu.log")) { if (l.includes('"opening"')) at = t; if (l.includes('"open"')) { all++; if (spans.some(([a, b]) => at <= b && t >= a)) during++; } }
console.log(`answers ${spans.length}, menu opened ${all} times, ${during} of them while an answer was coming`);
