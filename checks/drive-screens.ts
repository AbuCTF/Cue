// For capture.py --second and --move: pretends screens with the real ones' place and size, then puts the panel on the other one ("stay")
// or takes it back and forth while an answer is up ("move"). bun drive-screens.ts <port> <stay|move> <screens as json>   prints one JSON line per step
const [port, how, screens] = process.argv.slice(2), say = (o: object) => console.log(JSON.stringify(o));
async function connect(page: string) {
  let t: any;
  for (let i = 0; i < 600 && !t; i++) { try { t = (await (await fetch(`http://127.0.0.1:${port}/json`)).json()).find((x: any) => x.url.includes(page)); } catch {} await Bun.sleep(100); }
  const ws = new WebSocket(t.webSocketDebuggerUrl); await new Promise((r) => (ws.onopen = r));
  let id = 0; const open = new Map<number, any>(); ws.onmessage = (m) => { const o = JSON.parse(m.data as string); open.get(o.id)?.(o.result); open.delete(o.id); };
  return async (expression: string) => (await new Promise<any>((r) => { open.set(++id, r); ws.send(JSON.stringify({ id, method: "Runtime.evaluate", params: { expression, returnByValue: true, awaitPromise: true } })); }))?.result?.value;
}
const menu = await connect("menu.html"), panel = await connect("panel.html");
const state = () => panel(`document.getElementById("panel").dataset.state`);
const go = async (to: string) => { await panel(`void __TAURI__.core.invoke("act", { name: "screen", value: ${JSON.stringify(to)} })`); say({ moved: to, state: await state() }); };
// Only during the call: another set of screens than the one the panel is on hides it, as it should. The next line brings it back.
for (let i = 0; i < 600 && (await state()) !== "rest"; i++) await Bun.sleep(100);
await menu(`void __TAURI__.core.invoke("menu", { what: ${JSON.stringify("test-screens:" + JSON.stringify({ screens: JSON.parse(screens!), front: null }))} })`);
await Bun.sleep(900);
await menu(`void __TAURI__.core.invoke("menu", { what: "back" })`); // shows a hidden panel, never hides one, and before the first answer does nothing else
await Bun.sleep(600);
if (how === "stay") await go("s1");
else {
  for (let i = 0; i < 600 && !["answer", "unknown"].includes(await state()); i++) await Bun.sleep(100);
  await Bun.sleep(1500);
  for (const to of ["s1", "s0", "s1", "s0", "s1", "s0"]) { await go(to); await Bun.sleep(1500); }
}
