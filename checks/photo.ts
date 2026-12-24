// For the photo in capture.py: takes the panel of the running app through its four strengths while an answer is up. Never touches the keyboard or the mouse.
// bun photo.ts <port>   prints {"ready":n} when step n (0 to 3) is on the panel, and holds it for 1.2 s. {"failed":why} if there was no answer.
const port = process.argv[2], say = (o: object) => console.log(JSON.stringify(o)), over = (why: string) => { say({ failed: why }); process.exit(1); };
setTimeout(() => over("gave up after 80 s"), 80_000);
async function connect(page: string) {
  let target: any;
  while (!target) { try { target = (await (await fetch(`http://127.0.0.1:${port}/json`)).json()).find((x: any) => x.url.includes(page)); } catch {} await Bun.sleep(200); }
  const ws = new WebSocket(target.webSocketDebuggerUrl); await new Promise((r, x) => { ws.onopen = r; ws.onerror = x; });
  let id = 0; const open = new Map<number, (v: any) => void>();
  ws.onmessage = (m) => { const o = JSON.parse(m.data as string); open.get(o.id)?.(o.result); open.delete(o.id); };
  return async (expression: string) => (await new Promise<any>((r) => { open.set(++id, r); ws.send(JSON.stringify({ id, method: "Runtime.evaluate", params: { expression, returnByValue: true, awaitPromise: true } })); }))?.result?.value;
}
const panel = await connect("panel.html"), menu = await connect("menu.html");
const step = async (what: string) => { await menu(`__TAURI__.core.invoke("menu", { what: "${what}" })`); await Bun.sleep(500); };
while ((await panel(`document.getElementById("panel").dataset.state`)) !== "answer") await Bun.sleep(50);
await Bun.sleep(900); for (let i = 0; i < 3; i++) await step("test-down");
for (let n = 0; n < 4; n++) { if (n) await step("test-up"); say({ ready: n }); await Bun.sleep(1200); }
await step("test-down"); say({ done: true }); process.exit(0); // the usual strength again
