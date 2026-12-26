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
  await show({ call: { app: null } }); await wait(500); const change = await middle(".from button");
  await clicked(change); await is("Change", await acts(), "call:"); await list(null, app("Zoom"), app("Chrome")); await clicked(change, 2); await is("the second half of a double click on Change", await acts(), "");
  await wait(500); await clicked(await middle(row)); await is("a click on an app", await acts(), "app:id of Chrome");
  await focus("li button"); await press(); await is("Enter on Everything", await acts(), "app:"); await clicked(await middle(".head button")); await is("Back", await acts(), "back:");
  await run(`view(${JSON.stringify({ state: "call", app: "Zoom" })});1`); await focus("[data-act=listen]"); await press(); await is("Listen to", await acts(), "listen:"); await list("id of Zoom", app("Zoom"), app("Chrome")); await is("opened with Enter, on the chosen app", await on(), "app:id of Zoom");
  await list("id of Zoom", app("Zoom"), app("Chrome"), app("Teams")); await is("another app turns up", await on(), "app:id of Zoom");
  // An answer comes just when somebody clicks an app: nothing may be sent.
  for (const ms of [0, 30, 100, 200]) { await list(null, app("Zoom"), app("Chrome")); await wait(500); const at = await middle(row); await run(answer); await wait(ms); await clicked(at); await is(`a click ${ms} ms after an answer took the list's place`, await acts(), ""); }
  await list(null, app("Zoom"), app("Chrome")); await wait(500); const at = await middle(row); await mouse("mousePressed", at); await run(answer); await mouse("mouseReleased", at); await is("pressed on the list, let go on the answer", await acts(), "");
  await list(null, app("Zoom"), app("Chrome")); await wait(300); await focus(row); await run(answer); await press(); await is("Enter just after the answer", await acts(), "");
  await run("solid(1);1"); await is("how much the panel hides", await run("document.getElementById('panel').style.getPropertyValue('--solid')"), "1");
  await run(answer); await clicked(await middle(".big")); await is("a click on the answer", await acts(), "");

  // The facts of one file.
  const key = async (key: string, code: number, more = {}) => { for (const type of ["rawKeyDown", "keyUp"]) await send("Input.dispatchKeyEvent", { type, key, code: key, windowsVirtualKeyCode: code, ...more }); await wait(60); };
  const L = "#panel .layer:not(.old) ", get = (e: string) => run(`(l=>${e})(document.querySelector("#panel .layer:not(.old)"))`);
  const facts = (n = 109) => run(`view({state:"facts",file:"Quote v3.xlsx",facts:Array.from({length:${n}},(_, i)=>({says:i===70?"Net burn averages $185,000 per month.":i===71?"<img src=x onerror=acts.push('BAD')> burn":"Fact number "+i+" about nothing.",place:"page "+(i>>2)}))});1`);
  const type = async (text: string) => { await send("Input.insertText", { text }); await wait(60); };
  const left = () => get("[...l.querySelectorAll('ul li')].filter(x=>x.offsetHeight).length+' '+l.querySelector('output').textContent+' '+l.querySelector('ul').offsetHeight");
  await show({ call: { app: null } }); await wait(500); await clicked(await middle("li:nth-child(2) .row")); await is("a click on a file", await acts(), "facts:Quote v3.xlsx");
  await focus("li:nth-child(2) .remove"); await press(); await is("Enter on its Remove", await acts(), "remove:Quote v3.xlsx");
  await mouse("mouseMoved", await middle("li:nth-child(2) .remove")); await clicked(await middle("li:nth-child(2) .remove")); await is("a click on its Remove", await acts(), "remove:Quote v3.xlsx");
  const pic = async (n: string) => { await wait(250); await Bun.write(root + "/target/pictures/" + n + ".png", Buffer.from((await send("Page.captureScreenshot", { format: "png" })).result.data, "base64")); };
  await mouse("mouseMoved", [354, 650]); await key("Tab", 9); await is("Tab after Remove goes to the next file", await on(), "facts:Kickoff notes.docx"); await pic("k-row"); await key("Tab", 9); await is("and to its Remove", await on(), "remove:Kickoff notes.docx"); await is("which shows", await get("getComputedStyle(l.querySelector('li:nth-child(3) .remove')).opacity"), "1"); await pic("k-remove");
  await mouse("mouseMoved", await middle("li:nth-child(1) .row > span")); await focus(".head button"); await pic("k-hover"); await mouse("mouseMoved", [354, 650]);
  await focus("li:nth-child(2) .row"); await press(); await acts(); await facts(); await wait(500);
  await is("opened with Enter, the keyboard is in the box", await run("document.activeElement.id"), "find"); await is("all of them", await left(), "109 109 facts 306");
  await key("ArrowDown", 40); await is("the arrow moves the list", await get("l.querySelector('ul').scrollTop"), 72);
  await type("BURN 185000"); await is("two words", await left(), "1 1 of 109 306"); await is("the right one", await get("[...l.querySelectorAll('ul li')].find(x=>x.offsetHeight).textContent"), "Net burn averages $185,000 per month.page 17");
  await press(); await is("Enter in the box sends nothing", await acts(), "");
  await key("Escape", 27); await is("Escape clears the box", (await acts()) + (await left()), "109 109 facts 306");
  await type("zebra"); await is("nothing found", await get("l.querySelector('.none').textContent"), "Nothing with \u201czebra\u201d. Try another wordIf it\u2019s missing, write it in a text file and add that"); await is("the tip below is gone meanwhile", await get("getComputedStyle(l.querySelector('.hint')).visibility+l.offsetHeight"), "hidden460"); await pic("k-none"); await key("Escape", 27); await is("and back", await get("getComputedStyle(l.querySelector('.hint')).visibility"), "visible"); await key("Escape", 27); await is("Escape in the empty box goes back", await acts(), "back:");
  await is("words from a file stay text", await get("l.querySelectorAll('img').length"), 0);
  await show({ call: { app: null } }); await is("back on the same file", await on(), "facts:Quote v3.xlsx"); await wait(500);
  await run(`view({state:"facts",file:"deck.md",facts:[{says:"A long one without a page. ".repeat(9),place:""},{says:"x".repeat(150),place:"sheet with a very long name, row 12"}]});1`); await wait(500); await is("nothing is wider than the list", await get("(u=>u.scrollWidth-u.clientWidth)(l.querySelector('ul'))"), 0); await pic("k-long");
  await facts(5); await wait(500); await key("Tab", 9); await is("Tab goes to the list", await on(), "UL"); await key("Tab", 9, { modifiers: 8 }); await key("Tab", 9, { modifiers: 8 }); await is("Shift Tab twice, to Back", await on(), "back:"); await press(); await is("Enter on Back", await acts(), "back:");
  await show({ files: [{ name: "scan.pdf", facts: 0, problem: "Only pictures, no text" }, { name: "new.pdf", facts: null }] }); await is("a file without facts doesn't open", await get("l.querySelectorAll('[data-act=facts]').length"), 0);

  // This call, the screens, the notes and Past calls.
  {
  const v = (o: any) => run(`view(${JSON.stringify(o)});1`), call = { app: null, screen: "Laptop screen", minutes: 0, record: false }, page = (more = {}) => v({ state: "call", ...call, ...more });
  const said = () => get("l.innerText.replace(/\\s*\\n+\\s*/g,' / ')");
  await show({ call }); await is("the line on the files screen", (await get("l.querySelector('.from').textContent")).replace(/\s+/g, " ").trim(), "This callEverything, Laptop screenChange");
  await show({ call: { ...call, minutes: 30, record: true } }); await is("set and recorded", (await get("l.querySelector('.from').textContent")).replace(/\s+/g, " ").trim(), "This callEverything, Laptop screen30 minutes, recordedChange");
  await focus("[data-act=call]"); await press(); await is("Change", await acts(), "call:"); await page(); await is("the page opens on its first row", await on(), "listen:");
  await focus("[data-act=length][data-value='30']"); await press(); await is("30", await acts(), "length:30"); await page({ minutes: 30 }); await is("the keyboard stays there", await on(), "length:30"); await is("it is marked", await get("[...l.querySelectorAll('[aria-pressed=true]')].map(x=>x.textContent).join()"), "30,Off");
  await focus("[data-act=record][data-value='on']"); await press(); await is("On", await acts(), "record:on"); const low = await get("l.offsetHeight"); await page({ minutes: 30, record: true }); await is("then the advice is there", (await said()).includes("Tell the others first") && (await get("l.offsetHeight")) > low, true);
  await focus("[data-act=screens]"); await press(); await acts(); const S = [{ id: "a", name: "Laptop screen", main: true, size: "1920 × 1200" }, { id: "b", name: "Screen 2", size: "1920 × 1080" }];
  await v({ state: "screens", screens: S, chosen: "a" }); await is("the list opens on the chosen one", await on(), "screen:a"); await focus("[data-value=follow]"); await press(); await is("Follow me", await acts(), "screen:follow");
  await page({ screen: "Follow me" }); await is("back on Show on", await on(), "screens:"); await key("Escape", 27); await is("Escape goes back", await acts(), "back:"); await show({ call }); await is("and Change has the keyboard", await on(), "call:");
  await v({ state: "screens", screens: S.slice(0, 1), chosen: "a" }); await is("one screen, no Follow me", await get("l.querySelectorAll('li').length"), 1);
  const past = (n: number) => v({ state: "past", calls: Array.from({ length: n }, (_, i) => ({ id: "c" + i, begun: "2025-03-0" + (i + 1) + " 14:02", minutes: 38, size: 14e6, recorded: !i, notes: i !== 1 })) });
  await past(3); await wait(500); await is("Past calls", await said(), "Past calls / Back / 1 March 2025, 14:02 / 38 minutes, 14 MB / Delete / 2 March 2025, 14:02 / 38 minutes, no notes / Delete / 3 March 2025, 14:02 / 38 minutes / Delete");
  await focus("[data-act=delete][data-value=c1]"); await press(); await is("the first press asks", (await acts()) + (await run("document.activeElement.textContent")), "Press again to delete"); await key("Tab", 9); await is("leaving it takes that back", await get("l.querySelector('[data-act=delete][data-value=c1]').textContent"), "Delete");
  await focus("[data-act=delete][data-value=c1]"); await enter(); await enter({ autoRepeat: true }); await up(); await is("Enter held down doesn't delete", await acts(), ""); await press(); await is("the second press deletes", await acts(), "delete:c1");
  await past(3); const del = async () => middle("li:nth-child(1) .remove"); await mouse("mouseMoved", await middle("li:nth-child(1) .row > span")); await wait(100); await clicked(await del()); await clicked(await del(), 2); await is("a double click doesn't delete", await acts(), "");
  const notes = (more: any) => v({ state: "notes", id: "c0", begun: "2025-03-01 14:02", minutes: 38, ...more }), check = [{ at: "14:05", text: "How long the contract runs", quote: "and how long are we locked in for" }], asked = Array.from({ length: 40 }, (_, i) => ({ at: "14:10", text: "<b>Question</b> " + i, shown: "An answer " + i }));
  await focus("[data-act=notes]"); await press(); await is("opens one", await acts(), "notes:c0"); await notes({ past: true, asked, check }); await is("Back has the keyboard", await on(), "back:"); await wait(500);
  await is("what is left to do is first", await get("[...l.querySelectorAll('h3')].map(x=>x.textContent).join()"), "To check,They asked"); await is("words stay text", await get("l.querySelectorAll('.part b').length"), 0);
  await focus(".note"); await press(); await is("a line shows what was said", await get("l.querySelector('.note').innerText.trim()"), "And how long are we locked in for\n14:05"); await is("and sends nothing", await acts(), "");
  await past(3); await is("back on the same call", await on(), "notes:c0");
  await notes({ silent: true }); await is("nothing heard", await said(), "1 March 2025, 14:02 38 minutes / Done / Nothing was heard, so there are no notes");
  await v({ state: "notes", id: "s", begun: "2025-03-01 14:02", minutes: 12, check: [{ at: "14:05", text: "How long", quote: "and how long are we locked in for" }], asked: [{ at: "14:06", text: "What does it cost", shown: "$1,900" }] }); await wait(400); const lower = await get("document.getElementById('panel').offsetHeight"); await focus(".note"); await press(); await wait(400); await is("the panel grows with an opened line", (await get("document.getElementById('panel').offsetHeight")) > lower && (await get("((p,b)=>Math.round(p.bottom-b.bottom)>=0&&p.bottom-b.bottom<40)(document.getElementById('panel').getBoundingClientRect(),l.querySelector('.body').getBoundingClientRect())")), true); await press(); await wait(400); await is("and shrinks again", await get("document.getElementById('panel').offsetHeight"), lower);
  // Likely questions
  await show({ call, likely: true }); await focus("[data-act=likely]"); await press(); await is("the way in", await acts(), "likely:"); await v({ state: "likely" }); await is("the line has the keyboard", await on(), "INPUT"); await get("l.querySelector('#who').value='a buyer'"); await press(); await is("Enter asks", await acts(), "guess:a buyer");
  const likely = (more = {}) => v({ state: "likely", who: "a buyer", gaps: [{ question: "How long is the notice period?" }, { question: "Who owns the data?" }], shown: [{ question: "What does it cost?", line: "$1,900 per month.", source: "deck" }], ...more });
  await likely({ gaps: undefined, shown: undefined, busy: true }); await is("no second press meanwhile", await get("l.querySelector('[data-act=guess]').disabled"), true); await likely(); await wait(300); await is("both groups", await get("[...l.querySelectorAll('h3')].map(x=>x.textContent).join()"), "Cue found nothing on this,What Cue would show"); await is("who is kept", await get("l.querySelector('#who').value"), "a buyer");
  await focus("li.gap .note"); await press(); await is("a gap opens its line", await get("document.activeElement.placeholder"), "Your answer, in a whole sentence"); await press(); await is("nothing typed, nothing sent", await acts(), ""); await run("document.activeElement.value='90 days.';1"); await press(); await is("the sentence with its question", await acts(), "fill:How long is the notice period?\n90 days.");
  await likely({ unfit: { question: "How long is the notice period?", text: "90 days." } }); await is("it can't be used, and is still there", await get("l.querySelector('.answer:not([hidden]) input').value+l.querySelector('.answer:not([hidden]) .flag').textContent.slice(0,7)"), "90 days.Write a"); await likely({ filled: ["How long is the notice period?"] }); await is("then it is added", await get("l.querySelectorAll('li.gap').length+l.querySelector('.gaps small').textContent"), "1Added to Your notes");
  await v({ state: "facts", file: "Your notes", own: true, facts: [{ id: "n1", says: "Our notice period is 90 days." }] }); await focus("[data-act=drop]"); await press(); await is("a sentence of one's own can go", await acts(), "drop:n1");
  // The size: what is read keeps its own.
  await run("scale('medium');1"); const px = () => get("getComputedStyle(l).fontSize"); await run("scale('large');1"); await is("a page takes a new size at once", await get("l.offsetWidth"), 520); await run("scale('medium');1"); await run(answer); await is("an answer", await px(), "16px"); await run("scale('large');1"); await is("keeps its size", await px(), "16px");
  await run("view({state:'answer',line:'We have 21 months of runway.',source:'deck',detail:'one more'});1"); await is("also with a note", await px(), "16px"); await run("view({state:'answer',line:'Another one.',source:'deck'});1"); await is("the next one has the new size", await px(), "20px");
  await run("view({state:'rest'});1"); await run("scale('small');1"); await run("view({state:'sample'});1"); await is("the sample", (await said()) + (await px()), "This is the size14px");
  await run("view({state:'answer',line:'From the other screen.',source:'deck',moved:3});1"); await is("moved: nothing old is left, and it is all there", (await run("document.querySelectorAll('#panel .layer').length")) + " " + (await get("getComputedStyle(l).opacity")), "1 1");
  }
} catch (e) { bad++; console.log("FAILED", e); }
clearTimeout(stop); b.kill(); await b.exited; server.stop(true); await wait(500);
try { rmSync(profile, { recursive: true, force: true, maxRetries: 8, retryDelay: 300 }); } catch {}
console.log(bad ? bad + " BAD" : "ALL RIGHT"); process.exit(bad ? 1 : 0);
