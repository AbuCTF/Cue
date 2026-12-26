// Shares the whole screen in Chrome or Edge, receives it over WebRTC as a viewer would, and counts pixels in one rectangle that differ from the flat backdrop.
// The browser has no window and its own empty profile. Nothing is saved or leaves this PC.
// bun browser.mjs <chrome|edge> <seconds> <x,y,w,h,screen w,screen h> [extra browser flags]   prints one JSON line per received frame
import { mkdtempSync, readFileSync, rmSync, existsSync } from "node:fs"
const [which, seconds, rect, ...flags] = process.argv.slice(2)
const [X, Y, RW, RH, SW, SH, R = 200, G = 220, B = 235] = rect.split(",").map(Number) // the last three: the colour of the backdrop
const say = (o) => process.stdout.write(JSON.stringify(o) + "\n")
const wait = (ms) => new Promise((r) => setTimeout(r, ms))
const exe = { chrome: "C:/Program Files/Google/Chrome/Application/chrome.exe", edge: "C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe" }[which]
const page = `<!doctype html><title>viewer</title><script>
window.frames_ = []; window.info = {}
async function go() {
  const share = await navigator.mediaDevices.getDisplayMedia({ video: { displaySurface: "monitor", frameRate: 30, width: { ideal: 2560 }, height: { ideal: 1440 } }, audio: false })
  const track = share.getVideoTracks()[0]; info.settings = track.getSettings(); info.label = track.label
  track.onended = () => { info.ended = true }
  const a = new RTCPeerConnection(), b = new RTCPeerConnection()
  a.onicecandidate = (e) => e.candidate && b.addIceCandidate(e.candidate); b.onicecandidate = (e) => e.candidate && a.addIceCandidate(e.candidate)
  const v = document.createElement("video"); v.muted = true
  b.ontrack = (e) => { v.srcObject = new MediaStream([e.track]); v.play() }
  a.addTrack(track, share)
  await a.setLocalDescription(await a.createOffer()); await b.setRemoteDescription(a.localDescription)
  await b.setLocalDescription(await b.createAnswer()); await a.setRemoteDescription(b.localDescription)
  const c = new OffscreenCanvas(${RW}, ${RH}), g = c.getContext("2d", { willReadFrequently: true })
  const look = () => {
    const W = v.videoWidth, H = v.videoHeight; info.received = W + "x" + H
    // The rectangle, at the size the viewer got
    g.drawImage(v, ${X} / ${SW} * W, ${Y} / ${SH} * H, ${RW} / ${SW} * W, ${RH} / ${SH} * H, 0, 0, ${RW}, ${RH})
    const p = g.getImageData(0, 0, ${RW}, ${RH}).data; let n = 0, k = 0, d = 0
    for (let i = 0; i < p.length; i += 4) { const r = p[i], q = p[i + 1], b = p[i + 2]; if (Math.abs(r - 194) < 45 && Math.abs(q - 24) < 45 && Math.abs(b - 107) < 45) n++; if (r < 16 && q < 16 && b < 16) k++; if (Math.abs(r - ${R}) > 24 || Math.abs(q - ${G}) > 24 || Math.abs(b - ${B}) > 24) d++ }
    frames_.push([Date.now(), n, k, d]); v.requestVideoFrameCallback(look)
  }
  v.requestVideoFrameCallback(look)
  return info
}</script>`
// Which of the names the browser gives its screens is the main one differs from PC to PC, so each is tried until one shows the backdrop in the box.
// Without --use-fake-ui-for-media-stream: with it, Chrome and Edge take their first screen, whatever name is asked for.
const SCREENS = ["Entire screen", "Screen 1", "Screen 2", "Screen 3"]
const server = Bun.serve({ port: 0, hostname: "127.0.0.1", fetch: () => new Response(page, { headers: { "content-type": "text/html" } }) })
let code = 0, chrome, profile
const close = async () => {
  chrome?.kill(); await chrome?.exited; await wait(500)
  try { rmSync(profile, { recursive: true, force: true, maxRetries: 5, retryDelay: 300 }) } catch { }
}
// Starts a browser that shares the screen of this name. Returns how to ask its page, or nothing if that isn't the screen with the backdrop.
const share = async (screen) => {
  profile = mkdtempSync(import.meta.dir + "/../target/browser-profile-")
  chrome = Bun.spawn([exe, "--headless=new", "--remote-debugging-port=0", "--user-data-dir=" + profile, "--no-first-run", "--no-default-browser-check", "--mute-audio",
    "--auto-select-desktop-capture-source=" + screen, "--autoplay-policy=no-user-gesture-required", ...flags, "about:blank"], { stdout: "ignore", stderr: "ignore" })
  const file = profile + "/DevToolsActivePort"
  for (let i = 0; i < 100 && !existsSync(file); i++) await wait(100)
  const port = readFileSync(file, "utf8").split("\n")[0]
  const target = await (await fetch(`http://127.0.0.1:${port}/json/new?http://127.0.0.1:${server.port}/`, { method: "PUT" })).json()
  const ws = new WebSocket(target.webSocketDebuggerUrl); await new Promise((r, x) => { ws.onopen = r; ws.onerror = x })
  let id = 0; const open = new Map()
  ws.onmessage = (m) => { const d = JSON.parse(m.data); if (d.id) { open.get(d.id)?.(d); open.delete(d.id) } }
  const run = async (expression, ms = 40000) => {
    const d = await Promise.race([new Promise((r) => { open.set(++id, r); ws.send(JSON.stringify({ id, method: "Runtime.evaluate", params: { expression, awaitPromise: true, returnByValue: true, userGesture: true } })) }), wait(ms).then(() => ({ late: true }))])
    if (d.late) throw new Error(`the browser didn't answer within ${ms / 1000} s`)
    if (d.result?.exceptionDetails) throw new Error(d.result.exceptionDetails.exception?.description ?? d.result.exceptionDetails.text)
    return d.result?.result?.value
  }
  for (let i = 0; i < 50 && !(await run("typeof go === 'function'")); i++) await wait(100)
  await run("go()", 8000) // a name the browser doesn't have leaves it waiting for a person to choose
  for (let i = 0; i < 50 && !(await run("frames_.length")); i++) await wait(100)
  await wait(1000) // the first frames can come before the backdrop is in them
  const last = (await run("frames_.splice(0)")).at(-1)
  return last && last[3] < RW * RH / 2 ? run : null
}
try {
  let run, why = []
  for (const screen of SCREENS) {
    try { run = await share(screen) } catch (e) { why.push(screen + ": " + String(e.message ?? e).slice(0, 80)) }
    if (run) break
    await close()
  }
  if (!run) throw new Error("no screen that could be shared shows the backdrop. " + why.join("; "))
  const info = await run("info"); say({ ready: true, info })
  const end = Date.now() + seconds * 1000
  while (Date.now() < end) {
    for (const [ms, n, k, d] of await run("frames_.splice(0)")) say({ ms, n, k, d })
    if (await run("info.ended")) { say({ stopped: "the browser ended the share" }); break }
    await wait(100)
  }
} catch (e) { say({ stopped: String(e.message ?? e).slice(0, 300) }); code = 1 }
await close(); server.stop(true)
process.exit(code)
