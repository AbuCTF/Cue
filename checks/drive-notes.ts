// For capture.py --notes: waits for the answer, picks "End the call" in the menu, and says when the notes page is up. bun drive-notes.ts <port>
const port = process.argv[2], say = (o: object) => console.log(JSON.stringify(o));
async function connect(page: string) {
  let t: any;
  for (let i = 0; i < 600 && !t; i++) { try { t = (await (await fetch(`http://127.0.0.1:${port}/json`)).json()).find((x: any) => x.url.includes(page)); } catch {} await Bun.sleep(100); }
  const ws = new WebSocket(t.webSocketDebuggerUrl); await new Promise((r) => (ws.onopen = r));
  let id = 0; const open = new Map<number, any>(); ws.onmessage = (m) => { const o = JSON.parse(m.data as string); open.get(o.id)?.(o.result); open.delete(o.id); };
  return async (expression: string) => (await new Promise<any>((r) => { open.set(++id, r); ws.send(JSON.stringify({ id, method: "Runtime.evaluate", params: { expression, returnByValue: true, awaitPromise: true } })); }))?.result?.value;
}
const menu = await connect("menu.html"), panel = await connect("panel.html");
const state = () => panel(`document.getElementById("panel").dataset.state`);
const until = async (want: string[], tries: number) => { for (let i = 0; i < tries; i++) { if (want.includes(await state())) return true; await Bun.sleep(100); } return false; };
if (!(await until(["answer", "unknown"], 450))) say({ failed: "no answer" });
else {
  await Bun.sleep(2000);
  await menu(`void __TAURI__.core.invoke("menu", { what: "end" })`);
  if (await until(["notes"], 200)) say({ open: "notes" });
  else say({ failed: "after End the call the panel shows " + (await state()) });
}
