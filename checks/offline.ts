// A stand-in for the internet connection that is down for the first seconds. It only passes sealed traffic on, and only to DeepInfra.
import net from "net";
const down = Number(process.argv[2] ?? 14) * 1000, t0 = Date.now();
net.createServer((a) => {
  a.on("error", () => {});
  a.once("data", (d) => {
    const to = /^CONNECT (api\.deepinfra\.com):443 /.exec(d.toString());
    const ok = to && Date.now() - t0 >= down; console.log(`         connection ${ok ? "passed on" : "refused"}`);
    if (!ok) return a.destroy();
    const b = net.connect(443, to[1], () => { a.write("HTTP/1.1 200 OK\r\n\r\n"); a.pipe(b).pipe(a); });
    b.on("error", () => a.destroy());
  });
}).listen(9378, "127.0.0.1");
setTimeout(() => process.exit(0), 60000);
