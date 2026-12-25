// Presses "Add files" in the running app, the way a click would, through its local debugging port. Windows then opens its file picker. Only with the samples.
// bun open-picker.ts <port>   waits until the files have been on screen for 3 seconds, then prints {"clicked":true} or {"failed":why}
const port = process.argv[2], say = (o: object) => console.log(JSON.stringify(o));
setTimeout(() => { say({ failed: "gave up after 90 s" }); process.exit(1); }, 90_000);
let target: any;
while (!target) { try { target = (await (await fetch(`http://127.0.0.1:${port}/json`)).json()).find((x: any) => x.url.includes("panel.html")); } catch {} await Bun.sleep(200); }
const ws = new WebSocket(target.webSocketDebuggerUrl); await new Promise((r, x) => { ws.onopen = r; ws.onerror = x; });
let id = 0; const open = new Map<number, (v: any) => void>();
ws.onmessage = (m) => { const o = JSON.parse(m.data as string); open.get(o.id)?.(o.result); open.delete(o.id); };
const run = async (expression: string) => (await new Promise<any>((r) => { open.set(++id, r); ws.send(JSON.stringify({ id, method: "Runtime.evaluate", params: { expression, returnByValue: true, awaitPromise: true } })); }))?.result?.value;
while ((await run(`document.getElementById("panel").dataset.state`)) !== "files") await Bun.sleep(200);
await Bun.sleep(3000);
await run(`document.querySelector("#panel .layer:not(.old) [data-act=add]").click()`);
say({ clicked: true }); process.exit(0);
