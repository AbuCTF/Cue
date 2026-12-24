// Drives the setup screens of the real app through a local debugging port, with the panel off every monitor. Types only made-up keys.
//   ./checks/setup.sh        the key screen, then files, then a disagreement, then start
//   ./checks/both.sh         "Both are right", and that it still counts after a restart
import { existsSync, mkdirSync, readFileSync } from "fs";
const root = import.meta.dir + "/..", [part] = process.argv.slice(2), pics = root + "/target/pictures"; mkdirSync(pics, { recursive: true });
const t0 = Date.now(), say = (...a: any[]) => console.log(((Date.now() - t0) / 1000).toFixed(1).padStart(5), ...a);
let target: any;
for (let i = 0; i < 100 && !target?.url.includes("panel.html"); i++) { try { target = (await (await fetch("http://127.0.0.1:9377/json")).json()).find((x: any) => x.url.includes("panel.html")); } catch {} await Bun.sleep(100); }
const ws = new WebSocket(target.webSocketDebuggerUrl); await new Promise((r) => (ws.onopen = r));
let id = 0; const open = new Map<number, (v: any) => void>();
ws.onmessage = (m) => { const o = JSON.parse(m.data as string); if (o.id) { open.get(o.id)?.(o.result); open.delete(o.id); } else if (o.method === "Runtime.exceptionThrown") say("PAGE ERROR", o.params.exceptionDetails.exception?.description ?? JSON.stringify(o.params.exceptionDetails).slice(0, 400)); };
const send = (method: string, params = {}) => new Promise<any>((r) => { open.set(++id, r); ws.send(JSON.stringify({ id, method, params })); });
const run = async (expression: string) => (await send("Runtime.evaluate", { expression, returnByValue: true, awaitPromise: true })).result?.value;
await send("Runtime.enable");
const text = () => run(`document.querySelector("#panel .layer:not(.old)")?.innerText.replace(/\\n+/g, " / ")`);
async function until(want: string, seconds = 30) {
  let last = "";
  for (const end = Date.now() + seconds * 1000; Date.now() < end; await Bun.sleep(80)) {
    const now = await text(); if (now !== last) say((last = now) || "(resting)");
    if (now?.includes(want)) { await Bun.sleep(700); const s = await send("Page.captureScreenshot", { format: "png" }); await Bun.write(`${pics}/${want.replace(/\W+/g, "-")}.png`, Buffer.from(s.data, "base64"));
      say("   window", await run(`innerWidth + "x" + innerHeight + ", panel " + document.getElementById("panel").offsetWidth + "x" + document.getElementById("panel").offsetHeight`)); return; }
  }
  say("MISSING:", want); process.exit(1);
}
// Cue may be gone before it answers, so nobody waits for the reply.
const quit = async () => { run(`void __TAURI__.core.invoke("menu", { what: "quit" })`); await Bun.sleep(500); process.exit(0); };
const press = (label: string) => run(`[...document.querySelectorAll("#panel .layer:not(.old) button")].find((b) => b.innerText.includes(${JSON.stringify(label)})).click()`);
if (part === "key") {
  await until("Paste your DeepInfra key");
  await run(`document.querySelector("#key").value = "made-up-key"`); await press("Connect");
  await until("refused the key");
  say("the box is empty again:", (await run(`document.querySelector("#key").value`)) === "");
} else if (part === "both" || part === "again" || part === "asks") {
  const data = root + "/data/test/", fail = (why: string) => { say("FAILED:", why); process.exit(1); };
  const wait = async (seconds: number) => { // for the next question, or for the end of the comparison
    for (const end = Date.now() + seconds * 1000; Date.now() < end; await Bun.sleep(80)) {
      const now = (await text()) ?? "";
      if (/disagree|facts? found|Couldn.t compare/.test(now)) { say(now); return now; }
    }
    return fail("nothing after " + seconds + " s: " + (await text())) as never;
  };
  await until("Files for this meeting");
  if (part === "both") {
    const files = ["deck.md", "security-and-support.md", "call-notes.txt"].map((f) => `${root}/samples/larkfield/${f}`).join("|");
    await run(`__TAURI__.core.invoke("act", { name: "test-add", value: ${JSON.stringify(files)} })`);
    await until("Reading", 5);
    let now = await wait(45), pair = false;
    for (let i = 0; now.includes("disagree"); now = await wait(20)) {
      if (++i > 4) fail("it keeps asking");
      pair ||= now.includes("138") && now.includes("141");
      await press("are right"); await Bun.sleep(300);
    }
    const facts = existsSync(data + "facts.json") ? readFileSync(data + "facts.json", "utf8") : "";
    if (!/facts? found/.test(now)) fail("not finished");
    if (!pair) fail("138 against 141 was never asked");
    if (!facts.includes("138") || !facts.includes("141")) fail("one of the two facts is gone");
    if (!existsSync(data + "both.json")) fail("nothing was noted");
  } else {
    const asked = (await wait(35)).includes("disagree");
    if (asked !== (part === "asks")) fail(asked ? "it asked again" : "it didn't ask, so the run before proves nothing");
  }
  const start = await run(`document.querySelector("#panel .layer:not(.old) [data-act=start]").disabled`);
  if (start !== (part === "asks")) fail("Start is " + (start ? "off" : "on"));
  say("OK:", part);
  await quit();
} else {
  await until("Files for this meeting");
  const files = ["deck.md", "security-and-support.md", "call-notes.txt"].map((f) => `${root}/samples/larkfield/${f}`).join("|");
  await run(`__TAURI__.core.invoke("act", { name: "test-add", value: ${JSON.stringify(files)} })`);
  await until("Reading", 5); await until("disagree", 60);
  await press("141"); await until("facts found");
  await run(`__TAURI__.core.invoke("act", { name: "test-add", value: "C:/nothing/missing.pdf" })`); await until("Can't", 10);
  await Bun.sleep(2500); await run(`document.querySelector("[data-act=remove][data-value='call-notes.txt']").focus()`); await Bun.sleep(300); await Bun.write(`${pics}/remove.png`, Buffer.from((await send("Page.captureScreenshot", { format: "png" })).data, "base64"));
  await run(`document.querySelector("[data-act=remove][data-value='call-notes.txt']").click()`); await Bun.sleep(300); await until("1 file not used", 20); say("after removing one:", await text());
  await press("Start listening"); await Bun.sleep(1500); say("after start:", (await text()) || "(resting)");
  await quit();
}
process.exit(0);
