// Opens the menu of the running app the way a click on its icon would, through its local debugging port. Takes neither the focus nor the mouse.
// bun open-menu.ts <port>   prints {"opening":true} just before the first try, then {"open":"218x370","text":...} or {"failed":why}
const port = process.argv[2], say = (o: object) => console.log(JSON.stringify(o));
setTimeout(() => { say({ failed: "gave up after 90 s" }); process.exit(1); }, 90_000);
let target: any;
while (!target) {
  try { target = (await (await fetch(`http://127.0.0.1:${port}/json`)).json()).find((x: any) => x.url.includes("menu.html")); } catch {}
  await Bun.sleep(200);
}
const ws = new WebSocket(target.webSocketDebuggerUrl); await new Promise((r, x) => { ws.onopen = r; ws.onerror = x; });
let id = 0; const open = new Map<number, (v: any) => void>();
ws.onmessage = (m) => { const o = JSON.parse(m.data as string); open.get(o.id)?.(o.result); open.delete(o.id); };
const run = async (expression: string) => (await new Promise<any>((r) => { open.set(++id, r); ws.send(JSON.stringify({ id, method: "Runtime.evaluate", params: { expression, returnByValue: true, awaitPromise: true } })); }))?.result?.value;
while (!(await run("!!(window.menu && window.__TAURI__)"))) await Bun.sleep(200);
await Bun.sleep(1500); // the page still has to start listening, and the panel to wake both pages
say({ opening: true });
for (let i = 0; i < 10; i++) {
  await run(`void __TAURI__.core.invoke("menu", { what: "test-open" })`);
  await Bun.sleep(1000);
  const size = await run(`innerWidth + "x" + innerHeight`);
  if (/^(218|235|268)x/.test(size ?? "")) { // small, medium or large
    say({ open: size, text: await run(`document.querySelector("main").innerText.replace(/\\n+/g, " / ")`) });
    process.exit(0);
  }
}
say({ failed: "the menu page never got its size" });
process.exit(1);
