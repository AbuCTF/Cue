// A copy of recordings at 1% volume with 5 s of silence after each, in one file.
import { readFileSync, writeFileSync } from "fs";
const [out, ...files] = process.argv.slice(2);
const parts: Int16Array[] = [new Int16Array(16000 * 6)];
for (const f of files) { const b = readFileSync(f), at = b.indexOf("data") + 8; const s = new Int16Array(b.buffer.slice(b.byteOffset + at, b.byteOffset + at + ((b.length - at) & ~1))); parts.push(s.map((x) => Math.round(x / 100)), new Int16Array(16000 * 6)); }
const n = parts.reduce((a, p) => a + p.length, 0), h = Buffer.alloc(44);
h.write("RIFF", 0); h.writeUInt32LE(36 + n * 2, 4); h.write("WAVEfmt ", 8); h.writeUInt32LE(16, 16); h.writeUInt16LE(1, 20); h.writeUInt16LE(1, 22); h.writeUInt32LE(16000, 24); h.writeUInt32LE(32000, 28); h.writeUInt16LE(2, 32); h.writeUInt16LE(16, 34); h.write("data", 36); h.writeUInt32LE(n * 2, 40);
writeFileSync(out, Buffer.concat([h, ...parts.map((p) => Buffer.from(p.buffer, p.byteOffset, p.byteLength))]));
console.log((n / 16000).toFixed(1), "s");
