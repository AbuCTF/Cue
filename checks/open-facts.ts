// Opens the facts of the first file in the running app, the way a click on its row would, through its local debugging port. Takes neither the focus nor the mouse.
// bun open-facts.ts <port>   waits until the files have been on screen for 8 seconds, then prints {"open":"520x526","text":...} or {"failed":why}
const port = process.argv[2], say = (o: object) => console.log(JSON.stringify(o));
setTimeout(() => { say({ failed: "gave up after 90 s" }); process.exit(1); }, 90_000);
let target: any;
while (!target) { try { target = (await (await fetch(`http://127.0.0.1:${port}/json`)).json()).find((x: any) => x.url.includes("panel.html")); } catch {} await Bun.sleep(200); }
const ws = new WebSocket(target.webSocketDebuggerUrl); await new Promise((r, x) => { ws.onopen = r; ws.onerror = x; });
let id = 0; const open = new Map<number, (v: any) => void>();
ws.onmessage = (m) => { const o = JSON.parse(m.data as string); open.get(o.id)?.(o.result); open.delete(o.id); };
const run = async (expression: string) => (await new Promise<any>((r) => { open.set(++id, r); ws.send(JSON.stringify({ id, method: "Runtime.evaluate", params: { expression, returnByValue: true, awaitPromise: true } })); }))?.result?.value;
const state = () => run(`document.getElementById("panel").dataset.state`);
while ((await state()) !== "files") await Bun.sleep(200);
const files = JSON.parse(await run(`JSON.stringify([...document.querySelectorAll("#panel .layer:not(.old) [data-act=facts]")].map((b) => b.dataset.value))`));
if (files.join() !== "deck.md,security-and-support.md") { say({ failed: "these aren't the samples" }); process.exit(1); } // never the person's own files, and no name in the log
await Bun.sleep(8000);
await run(`document.querySelector("#panel .layer:not(.old) [data-act=facts]").click()`);
for (let i = 0; i < 50; i++) { await Bun.sleep(100); if ((await state()) === "facts") { await Bun.sleep(500); say({ open: await run(`(() => { const p = document.getElementById("panel"); return p.offsetWidth + "x" + p.offsetHeight; })()`), text: "facts" }); process.exit(0); } }
say({ failed: "the list never came" }); process.exit(1);
