// Real keys and clicks on the setup page, in a headless browser and without the app: where the keyboard goes while the files are compared, and what is sent.
// They stay inside that browser. bun checks/keys.ts, about ten seconds. CUE_UI=<folder> tries a draft instead of ui/.
import { mkdtempSync, readFileSync, rmSync, existsSync } from "fs";
const root = import.meta.dir + "/..", ui = root + "/" + (process.env.CUE_UI ?? "ui");
const others = (await new Response(Bun.spawn(["tasklist", "/fo", "csv", "/nh"], { stdout: "pipe" }).stdout).text()).split("\n").map((l) => l.split('"')[1] ?? "").filter((n) => /^(cue[^.]*|cargo|rustc)\.exe$/i.test(n));
if (others.length) { console.log("NOT STARTED, running now:", others.join(", ")); process.exit(3); }
const wait = (ms: number) => new Promise((r) => setTimeout(r, ms));
const server = Bun.serve({ port: 0, hostname: "127.0.0.1", fetch(q) { const p = decodeURIComponent(new URL(q.url).pathname); return p.includes("..") ? new Response("", { status: 404 }) : new Response(Bun.file(ui + p)); } });
const profile = mkdtempSync(root + "/target/keys-profile-");
const b = Bun.spawn(["C:/Program Files/Google/Chrome/Application/chrome.exe", "--headless=new", "--remote-debugging-port=0", "--user-data-dir=" + profile, "--no-first-run", "--no-default-browser-check", "--mute-audio", "--disable-extensions", "about:blank"], { stdout: "ignore", stderr: "ignore" });
const stop = setTimeout(() => { b.kill(); process.exit(2); }, 60000);
let bad = 0;
try {
  for (let i = 0; i < 100 && !existsSync(profile + "/DevToolsActivePort"); i++) await wait(100);
  await wait(400);
  const port = readFileSync(profile + "/DevToolsActivePort", "utf8").split("\n")[0];
  const t: any = await (await fetch(`http://127.0.0.1:${port}/json/new?about:blank`, { method: "PUT" })).json();
  const ws = new WebSocket(t.webSocketDebuggerUrl); await new Promise((r) => (ws.onopen = r));
  let id = 0; const open = new Map<number, any>(); ws.onmessage = (m) => { const o = JSON.parse(m.data as string); if (o.id) { open.get(o.id)?.(o); open.delete(o.id); } };
  const send = (method: string, params = {}) => new Promise<any>((r) => { open.set(++id, r); ws.send(JSON.stringify({ id, method, params })); });
  const run = async (e: string) => { const r = (await send("Runtime.evaluate", { expression: e, awaitPromise: true, returnByValue: true })).result; if (r?.exceptionDetails) throw new Error(e + ": " + r.exceptionDetails.exception?.description); return r?.result?.value; };
  await send("Page.enable");
  await send("Page.addScriptToEvaluateOnNewDocument", { source: "window.acts=[];window.__TAURI__={core:{invoke(n,a){if(n==='act')acts.push(a.name+':'+a.value)}},event:{listen(n,f){window[n]=(v)=>f({payload:v})}}}" });
  await send("Emulation.setDeviceMetricsOverride", { width: 708, height: 700, deviceScaleFactor: 1, mobile: false });
  await send("Page.navigate", { url: `http://127.0.0.1:${server.port}/panel.html` });
  for (let i = 0; i < 50 && !(await run("!!window.view")); i++) await wait(100);
  await wait(300);
  const files = [["Rollout plan.pdf", 14], ["Quote v3.xlsx", 21], ["Kickoff notes.docx", 8]].map(([name, facts]) => ({ name, facts, problem: null }));
  const q = (n: number, both = true, three = false) => ({ question: `Question ${n}?`, both, options: [["1", "a"], ["2", "b"], ...(three ? [["3", "c"]] : [])].map(([value, source]) => ({ id: `q${n}-${value}`, value, source })) });
  const show = async (v: any) => { await run(`view(${JSON.stringify({ state: "files", files, comparing: false, failed: false, conflict: null, ...v })});1`); await wait(60); };
  const focus = (sel: string) => run(`document.querySelector(${JSON.stringify("#panel .layer:not(.old) ")}+${JSON.stringify(sel)}).focus();1`);
  const on = () => run("(e=>e.dataset?.act?e.dataset.act+':'+(e.dataset.value??''):e.tagName)(document.activeElement)");
  const acts = () => run("acts.splice(0).join(' ')");
  const enter = async (more = {}) => { await send("Input.dispatchKeyEvent", { type: "keyDown", key: "Enter", code: "Enter", windowsVirtualKeyCode: 13, text: "\r", ...more }); };
  const up = () => send("Input.dispatchKeyEvent", { type: "keyUp", key: "Enter", code: "Enter", windowsVirtualKeyCode: 13 });
  const press = async () => { await enter(); await up(); };
  const is = async (what: string, got: any, want: any) => { if (got !== want) bad++; console.log(got === want ? "ok  " : "BAD ", what, "|", got, got === want ? "" : "| wanted " + want); };

  await show({ conflict: q(1) }); await focus(".conflict button:nth-child(2)"); await press();
  await is("Enter on an option", await acts(), "pick:q1-2");
  await show({ comparing: true });
  await is("while it compares once more, nothing has the keyboard", await on(), "BODY");
  await press(); await is("Enter meanwhile", await acts(), "");
  await show({}); await is("then it is on Start", await on(), "start:");
  await press(); await is("Enter on it", await acts(), "start:");

  await show({ conflict: q(2) }); await focus(".foot button"); await is("Both are right", await run("document.activeElement.textContent"), "Both are right");
  await press(); await is("sends", await acts(), "pick:");
  await show({ comparing: true }); await show({ conflict: q(3) }); await is("another question after comparing", await on(), "pick:q3-1");
  await show({ comparing: true }); await show({ failed: true }); await is("a failure", await on(), "compare:");
  await press(); await is("Try again sends", await acts(), "compare:");
  await show({ comparing: true }); await is("trying again", await on(), "BODY"); await press(); await is("Enter meanwhile", await acts(), "");
  await show({ failed: "DeepInfra refused the key." }); await is("failed again", await on(), "compare:");

  await show({ conflict: q(4, true, true) }); await is("three options", await run("document.querySelector('#panel .layer:not(.old) .foot button').textContent"), "All are right");
  await focus(".foot button"); await enter(); await show({ conflict: q(5) }); await enter({ autoRepeat: true }); await enter({ autoRepeat: true }); await up();
  await is("Enter held down over two questions", await acts(), "pick:");

  await focus(".remove"); await show({ files: files.slice(1) }); await is("after a Remove, the next Remove", await on(), "remove:" + files[1].name);
  await show({ comparing: true, files: files.slice(1) }); await is("still there while it compares", await on(), "remove:" + files[1].name);
  await focus(".head button"); await show({ files }); await is("Add files keeps it", await on(), "add:");
  await run("document.activeElement.blur();1"); await show({ comparing: true }); await show({}); await is("without the keyboard nothing takes it", await on(), "BODY");

  await show({ conflict: q(6) }); await wait(500);
  const [x, y] = await run("(r=>[r.x+r.width/2,r.y+r.height/2])(document.querySelector('#panel .layer:not(.old) .foot button').getBoundingClientRect())");
  const click = async (n: number) => { for (const type of ["mousePressed", "mouseReleased"]) await send("Input.dispatchMouseEvent", { type, x, y, button: "left", clickCount: n }); };
  await click(1); await show({ conflict: q(7) }); await click(2); await is("a double click over two questions", await acts(), "pick:");
  await click(1); await is("a later click", await acts(), "pick:");
  await show({}); await wait(500);
  const [sx, sy] = await run("(r=>[r.x+r.width/2,r.y+r.height/2])(document.querySelector('#panel .layer:not(.old) .go').getBoundingClientRect())");
  const start = async (n: number) => { for (const type of ["mousePressed", "mouseReleased"]) await send("Input.dispatchMouseEvent", { type, x: sx, y: sy, button: "left", clickCount: n }); };
  await start(1); await start(2); await is("a double click on Start", await acts(), "start:");
  await run("view({state:'rest'});1"); await wait(40); await is("the call starts", await on(), "BODY");
  await start(1); await press(); await is("click and Enter while the screen fades out", await acts(), "");

  // Start with the keyboard: the call begins, and nothing on the panel may still look or be chosen.
  const chosen = () => run("[...document.querySelectorAll(':focus, :focus-visible')].filter(e=>e!==document.body&&e!==document.documentElement).map(e=>e.className||e.tagName).join(' ')||'nothing'");
  await show({}); await focus(".go"); await is("before, Start is chosen", await on(), "start:"); await press(); await acts();
  await run("view({state:'rest'});1"); await wait(40); await is("after Start, chosen", await chosen(), "nothing");
  await run("view({state:'answer',line:'We have 21 months of runway.',source:'deck'});1"); await wait(300); await is("while an answer shows, chosen", await chosen(), "nothing");
  await send("Input.dispatchKeyEvent", { type: "rawKeyDown", key: "Tab", code: "Tab", windowsVirtualKeyCode: 9 }); await wait(40); await press(); await is("Tab and Enter during a call", (await chosen()) + (await acts()), "nothing");
  await show({}); await wait(300); await is("back on the files, chosen", await chosen(), "nothing");
  await show({ conflict: q(8) }); await focus(".foot button"); await press(); await acts(); await show({ comparing: true }); await run("view({state:'rest'});1"); await wait(40); await show({}); await is("a wish from before the call is forgotten, chosen", await chosen(), "nothing");

  // The list of apps, before and during a call.
  const app = (name: string, state = "playing") => ({ id: "id of " + name, name, state }), list = (chosen: string | null, ...apps: any[]) => run(`view(${JSON.stringify({ state: "listen", apps, chosen })});1`);
  const middle = (sel: string) => run(`(r=>[r.x+r.width/2,r.y+r.height/2])(document.querySelector(${JSON.stringify("#panel .layer:not(.old) ")}+${JSON.stringify(sel)}).getBoundingClientRect())`);
  const mouse = async (type: string, [x, y]: number[], n = 1) => { await send("Input.dispatchMouseEvent", { type, x, y, button: "left", clickCount: n }); };
  const clicked = async (at: number[], n = 1) => { await mouse("mousePressed", at, n); await mouse("mouseReleased", at, n); };
  const answer = `view({state:'answer',line:'We have 21 months of runway.',source:'deck'});1`, row = "li:nth-child(3) button";
  await show({ app: null }); await wait(500); const change = await middle(".from button");
  await clicked(change); await is("Change", await acts(), "listen:"); await list(null, app("Zoom"), app("Chrome")); await clicked(change, 2); await is("the second half of a double click on Change", await acts(), "");
  await wait(500); await clicked(await middle(row)); await is("a click on an app", await acts(), "app:id of Chrome");
  await focus("li button"); await press(); await is("Enter on Everything", await acts(), "app:"); await clicked(await middle(".head button")); await is("Back", await acts(), "back:");
  await show({ app: "Zoom" }); await focus(".from button"); await press(); await acts(); await list("id of Zoom", app("Zoom"), app("Chrome")); await is("opened with Enter, on the chosen app", await on(), "app:id of Zoom");
  await list("id of Zoom", app("Zoom"), app("Chrome"), app("Teams")); await is("another app turns up", await on(), "app:id of Zoom");
  // An answer comes just when somebody clicks an app: nothing may be sent.
  for (const ms of [0, 30, 100, 200]) { await list(null, app("Zoom"), app("Chrome")); await wait(500); const at = await middle(row); await run(answer); await wait(ms); await clicked(at); await is(`a click ${ms} ms after an answer took the list's place`, await acts(), ""); }
  await list(null, app("Zoom"), app("Chrome")); await wait(500); const at = await middle(row); await mouse("mousePressed", at); await run(answer); await mouse("mouseReleased", at); await is("pressed on the list, let go on the answer", await acts(), "");
  await list(null, app("Zoom"), app("Chrome")); await wait(300); await focus(row); await run(answer); await press(); await is("Enter just after the answer", await acts(), "");
  await run("solid(1);1"); await is("how much the panel hides", await run("document.getElementById('panel').style.getPropertyValue('--solid')"), "1");
  await run(answer); await clicked(await middle(".big")); await is("a click on the answer", await acts(), "");
} catch (e) { bad++; console.log("FAILED", e); }
clearTimeout(stop); b.kill(); await b.exited; server.stop(true); await wait(500);
try { rmSync(profile, { recursive: true, force: true, maxRetries: 8, retryDelay: 300 }); } catch {}
console.log(bad ? bad + " BAD" : "ALL RIGHT"); process.exit(bad ? 1 : 0);
