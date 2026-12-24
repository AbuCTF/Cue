// notice.ts   Run by notice.sh. The line "Cue couldn't open" off every monitor, after CUE_HANG: can it be read, does it lie on top, and is it hidden from capture? No keyboard, no mouse, no sound.
// It looks at the text the window draws, because off every monitor Windows gives a window nothing to paint on. It can't prove that it is seen on a real screen.
import { dlopen, JSCallback, ptr } from "bun:ffi"; import { deflateSync } from "zlib"; import { writeFileSync } from "fs";
const P = "u64" as const, I = "i32" as const, U = "u32" as const, B = "ptr" as const;
const u = dlopen("user32.dll", { EnumWindows: { args: [B, "i64"], returns: "bool" }, GetWindowThreadProcessId: { args: [P, B], returns: U }, IsWindowVisible: { args: [P], returns: I }, GetWindowRect: { args: [P, B], returns: I },
  GetWindowDisplayAffinity: { args: [P, B], returns: I }, GetWindowLongPtrW: { args: [P, I], returns: "i64" }, GetForegroundWindow: { args: [], returns: P }, GetDC: { args: [P], returns: P }, ReleaseDC: { args: [P, P], returns: I },
  PrintWindow: { args: [P, P, U], returns: I }, GetClassNameW: { args: [P, B, I], returns: I }, GetUpdateRect: { args: [P, B, I], returns: I } }).symbols;
const g = dlopen("gdi32.dll", { CreateCompatibleDC: { args: [P], returns: P }, CreateCompatibleBitmap: { args: [P, I, I], returns: P }, SelectObject: { args: [P, P], returns: P }, BitBlt: { args: [P, I, I, I, I, P, I, I, U], returns: I },
  GetDIBits: { args: [P, P, U, U, B, B, U], returns: I }, DeleteObject: { args: [P], returns: I }, DeleteDC: { args: [P], returns: I } }).symbols;
const root = import.meta.dir + "/..", name = process.env.CUE_EXE ?? "target/debug/cue.exe", limit = 85, hidden = !!process.env.PRIVATE, tag = hidden ? "hidden" : "shown";
let bad = 0, light = 0, wrong = new Set<string>(), top = true, under = 0, size = "", came = 0, code = -1;
const crc = (b: Uint8Array) => Bun.hash.crc32(b) >>> 0;
function png(px: Uint8Array, w: number, h: number) { const raw = Buffer.alloc(h * (1 + w * 3)); for (let y = 0; y < h; y++) for (let x = 0; x < w; x++) for (let c = 0; c < 3; c++) raw[y * (1 + w * 3) + 1 + x * 3 + c] = px[(y * w + x) * 4 + 2 - c]!;
  const part = (t: string, b: Buffer) => { const o = Buffer.concat([Buffer.alloc(4), Buffer.from(t), b, Buffer.alloc(4)]); o.writeUInt32BE(b.length, 0); o.writeUInt32BE(crc(o.subarray(4, 8 + b.length)), 8 + b.length); return o; };
  const head = Buffer.alloc(13); head.writeUInt32BE(w, 0); head.writeUInt32BE(h, 4); head[8] = 8; head[9] = 2; return Buffer.concat([Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]), part("IHDR", head), part("IDAT", deflateSync(raw)), part("IEND", Buffer.alloc(0))]); }
/** Asks the window itself to draw its content, and counts the light pixels. Windows refuses that for a window that is hidden from capture. */
function picture(h: bigint, w: number, hh: number) {
  const dc = u.GetDC(h), mem = g.CreateCompatibleDC(dc), bmp = g.CreateCompatibleBitmap(dc, w, hh), old = g.SelectObject(mem, bmp);
  u.PrintWindow(h, mem, 1);
  g.SelectObject(mem, old); const info = new Uint8Array(44), v = new DataView(info.buffer); v.setUint32(0, 40, true); v.setInt32(4, w, true); v.setInt32(8, -hh, true); v.setUint16(12, 1, true); v.setUint16(14, 32, true);
  const px = new Uint8Array(w * hh * 4); g.GetDIBits(mem, bmp, 0, hh, ptr(px), ptr(info), 0); g.DeleteObject(bmp); g.DeleteDC(mem); u.ReleaseDC(h, dc);
  for (let i = 0; i < px.length; i += 4) if (Math.max(px[i]!, px[i + 1]!, px[i + 2]!) > 150) light++;
  writeFileSync(`${root}/target/notice-${tag}.png`, png(px, w, hh));
}
const env: any = { ...process.env, CUE_ASIDE: "-9000", CUE_DATA: hidden ? "1" : "2", CUE_HANG: "100", CUE_SHOWN: process.env.PRIVATE ? undefined : "1" }; for (const k of ["DEEPINFRA_API_KEY", "CUE_START", "CUE_SHOWN"]) if (env[k] === undefined || k !== "CUE_SHOWN") delete env[k];
const t0 = Date.now(), say = (...a: any[]) => console.log(((Date.now() - t0) / 1000).toFixed(1).padStart(5), ...a);
const p = Bun.spawn([`${root}/${name}`], { env, cwd: root, stdout: "ignore", stderr: "inherit" }); let over = false; p.exited.then((c) => { over = true; code = c; });
let seen = 0, front = 0;
while (!over && Date.now() - t0 < limit * 1000) {
  const n = new Uint32Array(1), r = new Int32Array(4), cls = new Uint16Array(64); let above = 0, topAbove = 0, found = 0n;
  const each = new JSCallback((h: bigint) => { if (!u.IsWindowVisible(h)) return true; const high = (Number(u.GetWindowLongPtrW(h, -20)) & 8) !== 0; u.GetWindowThreadProcessId(h, ptr(n)); const mine = n[0] === p.pid;
    const c = mine ? String.fromCharCode(...cls.slice(0, u.GetClassNameW(h, ptr(cls), 64))) : ""; if (c === "CueNotice") { found = h; } else if (!mine) { if (!found) { above++; if (high) topAbove++; } } return true; }, { args: [P, "i64"], returns: "bool" });
  u.EnumWindows(each.ptr, 0); each.close();
  if (found) { seen++; u.GetWindowRect(found, ptr(r)); const [w, h] = [r[2]! - r[0]!, r[3]! - r[1]!]; if (r[0]! > -5000) { say("NOT off every monitor, stopping"); p.kill(); break; }
    u.GetWindowDisplayAffinity(found, ptr(n)); if (n[0] !== (hidden ? 17 : 0)) wrong.add(String(n[0])); front += +(u.GetForegroundWindow() === found);
    size = `${w}x${h}`; came ||= Date.now() - t0; if (!(Number(u.GetWindowLongPtrW(found, -20)) & 8)) top = false; under = Math.max(under, above - topAbove); if (seen === 20 && !hidden) picture(found, w, h); }
  await Bun.sleep(40);
}
if (!over) p.kill();
const check = (what: string, ok: boolean, more: any = "") => { bad += ok ? 0 : 1; say(ok ? "ok  " : "FAIL", what, more); };
check("it comes after a minute and stays", came > 55000 && came < 80000 && seen > 100, `after ${came} ms, ${seen} looks, ${size}`); check("Cue ends by itself", code === 1, `code ${code}`);
check("it is on top", seen > 0 && top && under === 0, `topmost ${top}, ${under} normal windows above it`); check("never in front", front === 0, `${front} looks`);
if (hidden) check("always hidden from capture", seen > 0 && !wrong.size, [...wrong].join()); else check("the text can be read", light > 500, `${light} light pixels, picture in target/notice-shown.png`);
say(bad ? `${bad} FAILED` : "PASS"); process.exit(bad ? 1 : 0);
