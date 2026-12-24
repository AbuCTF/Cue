// A quiet player that is a program of its own, for gone.sh: Cue looks for the call's app by its file, and the usual player is powershell.exe, of which there are others on this PC.
// player.exe <recording> <file to wait for>   Plays it once that file exists, then stays open and silent. Ends by itself after 100 seconds.
import { dlopen, ptr } from "bun:ffi"; import { existsSync } from "fs";
setTimeout(() => process.exit(0), 100000);
const { PlaySoundW } = dlopen("winmm.dll", { PlaySoundW: { args: ["ptr", "u64", "u32"], returns: "i32" } }).symbols;
const [file, go] = process.argv.slice(2); while (!existsSync(go!)) await Bun.sleep(100);
PlaySoundW(ptr(Buffer.from(file + "\0", "utf16le")), 0n, 0x20001); // from a file, and without waiting for its end
