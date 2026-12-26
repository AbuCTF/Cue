// The player for capture.py --open and follow.sh: ask.ts <silence.wav> <question.wav> ... It plays silence, so Cue lists it among the apps, and a question for each line it gets: the first, or the one with that number.
// It runs from target/ask/cue-question.exe, a copy of bun.exe, so that nothing else has its name. It ends with the script that started it.
import { dlopen, ptr } from "bun:ffi";
const { PlaySoundW } = dlopen("winmm.dll", { PlaySoundW: { args: ["ptr", "u64", "u32"], returns: "i32" } }).symbols;
const [silence, ...questions] = process.argv.slice(2).map((f) => Buffer.from(f + "\0", "utf16le"));
const hush = () => PlaySoundW(ptr(silence!), 0 as any, 0x20000 | 0x8 | 0x1); // from a file, again and again, without waiting
hush(); console.log("playing");
for await (const line of console) { const question = questions[(Number(line) || 1) - 1]; PlaySoundW(null, 0 as any, 0); console.log(PlaySoundW(ptr(question!), 0 as any, 0x20000) ? "asked" : "failed"); hush(); }
