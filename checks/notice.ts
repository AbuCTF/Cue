// notice.ts <seconds that opening takes>   Run by notice.sh. Watches every window of both Cues. No keyboard, no mouse, no sound. How the lines are drawn is a unit test in window.rs.
import { dlopen, JSCallback, ptr } from "bun:ffi";
const u = dlopen("user32.dll", { EnumWindows: { args: ["ptr", "i64"], returns: "bool" }, GetWindowThreadProcessId: { args: ["u64", "ptr"], returns: "u32" }, IsWindow: { args: ["u64"], returns: "i32" }, IsWindowVisible: { args: ["u64"], returns: "i32" }, GetWindowRect: { args: ["u64", "ptr"], returns: "i32" },
  GetWindowDisplayAffinity: { args: ["u64", "ptr"], returns: "i32" }, GetWindowLongPtrW: { args: ["u64", "i32"], returns: "i64" }, GetForegroundWindow: { args: [], returns: "u64" }, GetWindowTextW: { args: ["u64", "ptr", "i32"], returns: "i32" }, GetClassNameW: { args: ["u64", "ptr", "i32"], returns: "i32" } }).symbols;
const root = import.meta.dir + "/..", exe = root + "/" + (process.env.CUE_EXE ?? "target/debug/cue.exe"), hang = Number(process.argv[2]), opens = hang < 180;
const t0 = Date.now(), now = () => (Date.now() - t0) / 1000, say = (...a: any[]) => console.log(now().toFixed(1).padStart(5), ...a); let bad = 0; const check = (what: string, ok: boolean, more: any = "") => { bad += ok ? 0 : 1; say(ok ? "ok  " : "FAIL", what, more); };
const env: any = { ...process.env, CUE_ASIDE: "-9000", CUE_DATA: "2", CUE_HANG: String(hang), CUE_QUIT: "15" }; for (const k of ["DEEPINFRA_API_KEY", "CUE_START", "CUE_SHOWN", "WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS"]) delete env[k];
const run = () => Bun.spawn([exe], { env, cwd: root, stdout: "ignore", stderr: "ignore" });
type Win = { line: boolean; text: string; size: string; hidden: boolean; through: boolean; front: boolean; top: number };
function look(pid: number) { const out: Win[] = [], n = new Uint32Array(1), r = new Int32Array(4), t = new Uint16Array(128), c = new Uint16Array(64);
  const each = new JSCallback((h: any) => { u.GetWindowThreadProcessId(h, ptr(n)); if (n[0] !== pid || !u.IsWindowVisible(h)) return true; u.GetWindowRect(h, ptr(r)); if (r[0]! > -5000) { if (r[2]! - r[0]! > 16) { say("NOT off every monitor, stopping"); first.kill(); process.exit(1); } return true; }
    const text = String.fromCharCode(...t.slice(0, u.GetWindowTextW(h, ptr(t), 128))), cls = String.fromCharCode(...c.slice(0, u.GetClassNameW(h, ptr(c), 64))), style = Number(BigInt(u.GetWindowLongPtrW(h, -20)) & 0xffffffffn); if (!u.GetWindowDisplayAffinity(h, ptr(n))) { if (!u.IsWindow(h)) return true; n[0] = 0; } /* a window that has just closed isn't one that isn't hidden */
    out.push({ line: cls === "CueNotice", text, size: `${r[2]! - r[0]!}x${r[3]! - r[1]!}`, hidden: n[0] === 17, through: (style & 0x80028) === 0x80028, // on top of everything, and clicks go through
      front: BigInt(u.GetForegroundWindow()) === BigInt(h), top: r[1]! }); return true; }, { args: ["u64", "i64"], returns: "bool" });
  u.EnumWindows(each.ptr, 0); each.close(); return out; }
console.log(`== opening takes ${hang} s`);
const first = run(); let over = -1, code = -1, second: ReturnType<typeof run> | null = null, secondAt = 0, secondOver = -1, secondCode = -1, secondShown = 0; first.exited.then((c) => { over = now(); code = c; });
let came = -1, gone = -1, panel = -1, gap = 0, empty = -1, failed = -1, exposed = 0, front = 0, solid = 0, sizes = new Set<string>(), wrong = new Set<string>();
while (over < 0 && now() < hang + 45 && now() < 240) {
  const all = look(first.pid), line = all.find((w) => w.line), other = all.some((w) => !w.line), t = now();
  if (line) { if (came < 0) came = t; gone = -1; sizes.add(`${line.text} ${line.size}`); solid += line.through ? 0 : 1; if (/couldn/.test(line.text)) { if (failed < 0) failed = t; } else if (line.text !== "Cue is opening") wrong.add(line.text); } else if (came >= 0 && gone < 0) gone = t;
  if (other && panel < 0) panel = t; if (came >= 0 && !line && !other && over < 0) { if (empty < 0) empty = t; gap = Math.max(gap, t - empty); } else empty = -1;
  exposed += all.filter((w) => !w.hidden).length; front += all.filter((w) => w.front && w.line).length;
  if (!second && t > Math.min(hang - 8, 12)) { second = run(); secondAt = t; second.exited.then((c) => { secondOver = now(); secondCode = c; }); }
  if (second && secondOver < 0) secondShown += look(second.pid).length;
  if (panel >= 0 && t > panel + 6) break; await Bun.sleep(25);
}
check("the line comes after five seconds", came > 4.5 && came < 14, `after ${came.toFixed(1)} s, ${[...sizes].join(" | ")}`); check("and says nothing else", wrong.size === 0, [...wrong].join());
check("a second start ends by itself, without a window", secondOver > 0 && secondCode === 0 && secondShown === 0, `after ${(secondOver - secondAt).toFixed(1)} s, code ${secondCode}, ${secondShown} looks with a window`);
if (opens) { check("the panel opens all the same", panel >= hang && failed < 0, `after ${panel.toFixed(1)} s`); check("then the line goes, without a gap", gone >= panel - 0.05 && gone - panel < 1 && gap === 0, `${((gone - panel) * 1000).toFixed(0)} ms after the panel, gap ${(gap * 1000).toFixed(0)} ms`);
  const until = now(); while (over < 0 && now() - until < 45) await Bun.sleep(100); check("and Cue ends cleanly", code === 0, `code ${code}`);
} else { check("after three minutes it says that it couldn't open", failed > 178 && failed < 190, `after ${failed.toFixed(1)} s`); check("for ten seconds, then Cue ends", over - failed > 9 && over - failed < 13 && code === 1, `${(over - failed).toFixed(1)} s, code ${code}`); check("no panel meanwhile", panel < 0); }
check("always hidden from capture", exposed === 0, `${exposed} looks`); check("on top, never in front, and clicks go through", front === 0 && solid === 0, `${front} and ${solid} looks`);
if (over < 0) first.kill(); if (second && secondOver < 0) second.kill();
await Bun.sleep(1500); const last = run(); let lastCode = -1; last.exited.then((c) => (lastCode = c)); await Bun.sleep(1500); check("Cue can be started again right away", lastCode < 0, `code ${lastCode}`); last.kill();
say(bad ? `${bad} FAILED` : "PASS"); process.exit(bad ? 1 : 0);
