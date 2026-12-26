"""Does anything of Cue show up in a screen share? Only counts pixels, and saves no pictures except with --photo.

--when-idle   waits until nobody has touched the PC for 15 minutes (gives up after 45), then starts. At the first key or mouse move everything
              goes away and the check ends: it says what is missing and doesn't start again by itself. The box says so in a line under the part that is measured
--now         starts at once, for a PC nobody is using
and what to check, one of these (without one: the panel with an answer):
--menu        the menu of the icon, held open
--notice      the lines "Cue is opening" and "Cue couldn't open", one after the other. Half a minute
--corner      the top left corner of the main screen, where Tauri's window library keeps a window of 16x16 pixels that shows nothing. A minute and a half
--files       the files screen, then the facts of a file. Only the invented Larkfield samples, never the real files. Two minutes
--picker      Windows' own file picker, opened from the files screen. Windows puts it on the main screen and may give it the focus. Two minutes
--notes       the page with the notes after "End the call". Needs a Cue with the length of a call (version B). Two minutes
--all         all six in a row after one wait, about thirteen minutes
--open        the Cue.exe that the person has opened: starts and changes nothing in it. It watches every window of it from the start. Once a call has
              begun and nobody touches the PC for 8 seconds, it plays one question aloud and looks while the answer is up. Cue.exe has no
              switches, so the control is target/check/cue.exe, the same code without privacy, at the same place right after it. Three minutes
--photo       no check, a picture: the panel over stripes at its four strengths, to target/pictures/over-0.png to over-3.png. One minute.
              A picture isn't saved if any other window lies over the box, before or after it was taken.
              Privacy is off for it, and only our own stripes and an invented answer are in it. Goes together with --all
--second      the panel with an answer on the other screen, all four routes and the control. NOT RUN on a PC with one screen. Three minutes
--move        the panel moved back and forth between the two screens while an answer is up, both screens recorded. NOT RUN with one screen. Four minutes
              The last two need a Cue with "Show on" (version A). They pretend screens that have the real ones' place and size, so that the check knows their names
--small       the panel with an answer at the size "Small". The checks above run at "Large", whose measures they know; a Cue without sizes ignores it
--trial       none of that: goes through all of them off every monitor, without capturing anything. It says whether the script and the sizes
              work, and nothing about what a share shows. No waiting, because nothing appears. Seven minutes. The picker and --open run
              on a desktop that is on no monitor, see apart.py

A flat backdrop goes behind the place, so anything Cue adds to a capture, a leak or a black box, shows as changed pixels.
Each check runs twice: privacy on, then off (the control). How much counts is taken from the run itself: the backdrop alone is the noise,
and the control has to show the window clearly on all four routes. PASS: all four saw it with privacy off and none with it on.
The corner has no control, because nothing is drawn there. That a route sees the place shows in the backdrop: every pixel has to be its colour.
SEEN: a route saw something with privacy on. Anything else is NOT RUN, never PASS.
Cue hears only a recording played at 1% volume.
Run it with checks/capture.sh.
"""
import array, contextlib, ctypes, hashlib, json, math, os, shutil, subprocess, sys, threading, time, wave
from collections import Counter
from ctypes import wintypes as w
from pathlib import Path

HERE = Path(__file__).resolve().parent
W, H, BACK = 760, 170, (200, 220, 235)
OTHER = (235, 220, 200)  # the backdrop on a second screen: each capture finds its screen by the colour
TRIAL = -9000  # off every monitor
ASIDE = -700  # left of the overlay that another app keeps at the top centre
AT, PORT = (1000, 1000), 9377  # where "test-open" in main.rs puts the click, and the debugging port that asks for it
u, k32 = ctypes.WinDLL("user32"), ctypes.WinDLL("kernel32")
user_errors = ctypes.WinDLL("user32", use_last_error=True)  # for calls whose reason for failing is wanted
ROUTES = {"wgc": "Windows Graphics Capture", "dxgi": "Desktop Duplication", "browser-chrome": "Chrome share, viewer's side", "browser-edge": "Edge share, viewer's side"}


def say(**o):
    print(json.dumps(o), flush=True)


def last_input():
    """When a key or the mouse was last touched, in Windows' own milliseconds."""
    class Last(ctypes.Structure):
        _fields_ = [("size", w.UINT), ("tick", w.DWORD)]
    x = Last(8, 0)
    u.GetLastInputInfo(ctypes.byref(x))
    return x.tick


def idle():
    return ((k32.GetTickCount() & 0xffffffff) - last_input() & 0xffffffff) / 1000


def pointer_in(rect):
    """Whether the mouse pointer is in or next to this part of the screen. Some captures show it, and it turns while a program starts."""
    p, (x, y, bw, bh) = w.POINT(), rect
    u.GetCursorPos(ctypes.byref(p))
    return x - 40 <= p.x < x + bw + 40 and y - 40 <= p.y < y + bh + 40


def monitors():
    """The screens, the main one first: left, top, width, height, main, dpi."""
    out = []

    class Info(ctypes.Structure):
        _fields_ = [("size", w.DWORD), ("all", w.RECT), ("work", w.RECT), ("flags", w.DWORD)]

    @ctypes.WINFUNCTYPE(w.BOOL, w.HMONITOR, w.HDC, ctypes.POINTER(w.RECT), w.LPARAM)
    def each(m, _, __, ___):
        i, dx, dy = Info(ctypes.sizeof(Info)), w.UINT(96), w.UINT(96)
        u.GetMonitorInfoW(w.HMONITOR(m), ctypes.byref(i))
        ctypes.WinDLL("shcore").GetDpiForMonitor(w.HANDLE(m), 0, ctypes.byref(dx), ctypes.byref(dy))
        r = i.all
        out.append({"left": r.left, "top": r.top, "width": r.right - r.left, "height": r.bottom - r.top, "main": bool(i.flags & 1), "dpi": dx.value})
        return True
    u.EnumDisplayMonitors(None, None, each, 0)
    return sorted(out, key=lambda m: not m["main"])


SCREEN = None  # the screen that box() measures on. None: the main one


def screen():
    return SCREEN or monitors()[0]


def route(name, seconds, rect):
    global BACK
    x, y, rw, rh, sw, sh, *colour = map(int, rect.split(","))  # x and y from the corner of the screen it is on
    BACK = tuple(colour) or BACK

    def there(frame):  # is this the screen with our backdrop
        return frame.shape[:2] == (sh, sw) and changed(frame[y:y + rh, x:x + rw]) < rw * rh // 2
    end, (kind, _, number) = time.perf_counter() + seconds, name.partition("-")
    if kind == "browser":
        shift = time.perf_counter() - time.time()
        p = subprocess.Popen([shutil.which("bun"), str(HERE / "browser.mjs"), number, str(seconds), rect], stdout=subprocess.PIPE, text=True, cwd=HERE)
        for line in p.stdout:
            o = json.loads(line)
            say(t=o["ms"] / 1000 + shift, d=o["d"]) if "ms" in o else say(**o)
    elif kind == "wgc":
        from windows_capture import WindowsCapture
        # Which number is which screen differs from PC to PC, so each is tried until one shows the backdrop
        for number in range(1, len(monitors()) + 1):
            found = {}
            cap = WindowsCapture(cursor_capture=False, draw_border=False, monitor_index=number)

            @cap.event
            def on_frame_arrived(frame, control, found=found):
                t = time.perf_counter()
                if "ok" not in found:
                    found["ok"] = there(frame.frame_buffer[:, :, 2::-1])
                if found["ok"]:
                    d, at = where(frame.frame_buffer[y:y + rh, x:x + rw, 2::-1])
                    say(t=t, d=d, at=at)

            @cap.event
            def on_closed(found=found):
                if found.get("ok"):
                    say(stopped="Windows closed the capture")
            c = cap.start_free_threaded()
            wait = time.perf_counter() + 5
            while "ok" not in found and time.perf_counter() < wait:
                time.sleep(0.05)
            if found.get("ok"):
                break
            c.stop()
        else:
            say(stopped="no screen shows the backdrop")
            return
        say(ready=True)
        while time.perf_counter() < end and not c.is_finished():
            time.sleep(0.05)
        c.stop() if not c.is_finished() else say(stopped="the capture ended early")
    else:
        import dxcam
        for number in range(len(monitors())):
            cam, f, wait = dxcam.create(output_idx=number, output_color="RGB"), None, time.perf_counter() + 5
            while f is None and time.perf_counter() < wait:
                f = cam.grab()
                time.sleep(0.01)
            if f is not None and there(f):
                break
            del cam
        else:
            say(stopped="no screen shows the backdrop")
            return
        say(ready=True)
        while time.perf_counter() < end:
            f = cam.grab()
            t = time.perf_counter()
            if f is not None:
                d, at = where(f[y:y + rh, x:x + rw])
                say(t=t, d=d, at=at)
            time.sleep(0.002)


def scaling():
    """The scaling of the screen that is measured."""
    if SCREEN:
        return SCREEN["dpi"] / 96
    mon, dx, dy = u.MonitorFromPoint(w.POINT(*AT), 2), w.UINT(), w.UINT()
    ctypes.WinDLL("shcore").GetDpiForMonitor(w.HANDLE(mon), 0, ctypes.byref(dx), ctypes.byref(dy))
    return dx.value / 96


def sides(mode):
    """How far from the centre Cue can stand for this check: left and right of the overlay that another app keeps there."""
    s, screen_width = scaling(), screen()["width"]
    if mode == "picker":  # Windows puts it where the panel begins. 1200 wide, so it needs the whole left or right side
        return [-((screen_width - math.ceil(708 * s)) // 2), screen_width - math.ceil(1260 * s) - (screen_width - math.ceil(708 * s)) // 2]
    return [-700, 700]


def box(mode):
    """The part of the screen that is measured: x, y, width, height, on the whole desktop."""
    s, screen = scaling(), monitors()[0]["width"]
    if mode == "menu":  # window.rs puts the menu above AT, centred on it, then moves it aside
        width = math.ceil(268 * s)
        top = max(0, AT[1] - math.ceil(620 * s))  # the menu is 447 high before scaling, and 481 with the row for the app
        left = AT[0] - width // 2 + ASIDE - 20
        return (left if ASIDE == TRIAL else max(0, left), top, width + 40, AT[1] - top)
    if mode == "notice":  # room for the longer line: 403x32 at the top, centred, moved aside
        width = math.ceil(480 * s)
        return ((screen - width) // 2 + ASIDE, 0, width, math.ceil(40 * s))
    if mode == "corner":
        return (0, 0, 80, 60)
    if mode == "picker":
        return (max(0, (screen - math.ceil(708 * s)) // 2 + ASIDE - 15), 0, math.ceil(1230 * s), math.ceil(750 * s))
    if mode == "notes":  # as wide as the panel, and up to 750 high
        return ((screen - math.ceil(W * s)) // 2 + ASIDE, 0, math.ceil(W * s), math.ceil(750 * s))
    if mode == "files":  # 520x526 and the room for its shadow, before scaling
        return ((screen - math.ceil(W * s)) // 2 + ASIDE, 0, math.ceil(W * s), math.ceil(560 * s))
    m = SCREEN or monitors()[0]
    return (m["left"] + (m["width"] - W) // 2 + ASIDE, m["top"], W, H)


SIZE = "large"  # Cue's text size for a check, written to data/samples/size. An answer with one line is 47 high at Large and 40 at Small


def target(mode, windows):
    """Those of Cue's visible windows, as cue_windows lists them, that are the thing being checked: the whole window, then the size that is left of it."""
    s, out = scaling(), []
    for line in windows:
        size, _, place, *cut, _, affinity = line.split()  # "WxH at X,Y cut to WxH affinity N", mostly without the cut
        (fw, fh), (x, y), (ww, wh) = [map(int, v.replace(",", "x").split("x")) for v in (size, place, cut[-1] if cut else size)]
        if (mode == "answer" and ww >= math.ceil(200 * s) and math.ceil((44 if SIZE == "large" else 38) * s) <= wh <= H  # higher than the resting line and notes such as "Paused": at most 40 at Large, 34 at Small
                or mode == "menu" and ww == math.ceil(268 * s)
                or mode == "notice" and ww >= 100 * s and abs(wh - 32 * s) <= 1
                or mode == "files" and ww >= math.ceil(520 * s) and wh >= math.ceil(180 * s)
                or mode == "picker" and ww >= math.ceil(800 * s) and wh >= math.ceil(400 * s)
                or mode == "notes" and ww >= math.ceil(400 * s) and wh >= math.ceil(100 * s)  # only looked for once the page is up
                or mode == "corner" and 0 <= x < 80 and 0 <= y < 60):
            out.append((x, y, fw, fh, ww * wh, int(affinity)))
    return out


def changed(rgb):
    """Pixels that differ from the flat backdrop."""
    return where(rgb)[0]


def where(rgb):
    """How many pixels differ from the flat backdrop, and the smallest box around them: left, top, right, bottom."""
    import numpy as np
    off = (np.abs(rgb.astype(np.int16) - np.array(BACK)) > 12).any(axis=2)
    ys, xs = off.any(axis=1).nonzero()[0], off.any(axis=0).nonzero()[0]
    return int(off.sum()), [int(xs[0]), int(ys[0]), int(xs[-1]) + 1, int(ys[-1]) + 1] if len(xs) else None


def backdrop(x, y, bw, bh, seconds, stripes=False, *colour):
    """A flat, click-through window that never takes the focus. A corner pixel outside the measured box keeps changing, so captures keep sending frames."""
    import tkinter as tk
    r = tk.Tk()
    r.withdraw()
    r.overrideredirect(True)
    r.geometry(f"{bw + 40}x{bh + 40}+{x - 20 if x else 0}+{y}")  # not onto the next monitor
    r.configure(bg="#%02x%02x%02x" % (colour or BACK))
    if stripes:  # the hardest things to read text over: black next to white, a strong colour, and other text
        c = tk.Canvas(r, width=bw + 40, height=bh + 40, highlightthickness=0, bg="#ffffff")
        c.place(x=0, y=0)
        for i in range(0, bw + 40, 160):
            c.create_rectangle(i, 0, i + 40, bh + 40, fill="#000000", width=0)
            c.create_rectangle(i + 80, 0, i + 120, bh + 40, fill="#1f5fbf", width=0)
        for i in range(0, bh + 40, 18):
            c.create_text(4, i, anchor="nw", text="Invented words to read over, nothing real. " * 6, fill="#777777", font=("Segoe UI", 10))
    watched = os.environ.get("CUE_CHECK_WATCH") == "1"
    if watched:  # under the measured part, for the person who comes back and finds the box
        tk.Label(r, text="Cue test. Move the mouse and it goes away", bg="#%02x%02x%02x" % (colour or BACK), fg="#333333", font=("Segoe UI", 9), wraplength=bw + 20, justify="left", bd=0).place(x=8, y=bh + 8)
    came = last_input()
    dot = tk.Frame(r, width=8, height=8, bg="#ffffff")
    dot.place(x=bw + 26, y=bh + 26)
    r.update_idletasks()
    h = u.GetAncestor(r.winfo_id(), 2)
    u.SetWindowLongW(h, -20, u.GetWindowLongW(h, -20) | 0x08000000 | 0x80 | 0x20 | 0x80000)
    u.SetLayeredWindowAttributes(h, 0, 255, 2)
    u.SetWindowPos(w.HWND(h), w.HWND(-1), 0, 0, 0, 0, 0x0001 | 0x0002 | 0x0010 | 0x0040)
    def tick(n=0):
        if watched and last_input() != came:  # by itself, whatever the rest of the check is busy with
            r.destroy()
            return
        dot.configure(bg="#ffffff" if n % 2 else "#dddddd")
        r.after(30, tick, n + 1)
    tick()
    r.after(seconds * 1000, r.destroy)
    print("up", h, flush=True)
    r.mainloop()


def kill(p):
    if p.poll() is None:
        subprocess.run(["taskkill", "/PID", str(p.pid), "/T", "/F"], capture_output=True)


CUTS = {}  # by window


READ = {}  # for the log: what was last read for a window


def affinity(h):
    """The window's privacy setting as Windows gives it. -1 if it can't be read, which counts as not hidden. None if it can't be read because the window is gone right after."""
    a = w.DWORD()
    got = user_errors.GetWindowDisplayAffinity(w.HWND(h), ctypes.byref(a))
    value, error = (a.value, 0) if got else (-1, ctypes.get_last_error())
    if not got:
        for _ in range(20):
            if not u.IsWindow(w.HWND(h)):
                value = None
                break
            time.sleep(0.025)
    r = w.RECT()
    u.GetWindowRect(w.HWND(h), ctypes.byref(r))
    if (not got or r.right - r.left == 16) and READ.get(h) != (value, error):  # the small window, and whatever can't be read
        READ[h] = (value, error)
        said = f"reads {value}" if got else f"not readable, error {error}, " + ("the window is gone" if value is None else "the window is still there")
        print(f"      {time.strftime('%H:%M:%S')}.{int(time.time() * 1000) % 1000:03} window {h} of 16x16 or unreadable: {said}", flush=True)
    return value


def cue_windows(pid):
    """Visible windows of Cue's process: place, the size that Windows leaves of it if it is cut, and privacy setting."""
    out = []

    @ctypes.WINFUNCTYPE(w.BOOL, w.HWND, w.LPARAM)
    def each(h, _):
        p = w.DWORD()
        u.GetWindowThreadProcessId(w.HWND(h), ctypes.byref(p))
        if p.value == pid and u.IsWindowVisible(w.HWND(h)):
            r, c, a = w.RECT(), w.RECT(), w.DWORD()
            u.GetWindowRect(w.HWND(h), ctypes.byref(r))
            if u.GetWindowRgnBox(w.HWND(h), ctypes.byref(c)):
                CUTS[h] = f" cut to {c.right - c.left}x{c.bottom - c.top}"
            cut = CUTS.get(h, "")  # this reading fails now and then, and then the last one counts
            size, value = f"{r.right - r.left}x{r.bottom - r.top}", affinity(h)
            if value is None:  # gone while it was being looked at
                return True
            out.append(f"{size} at {r.left},{r.top}{cut} affinity {value}")
        return True
    u.EnumWindows(each, 0)
    return out


def cue_pid():
    r = subprocess.run(["tasklist", "/FI", "IMAGENAME eq cue.exe", "/FO", "CSV", "/NH"], capture_output=True, text=True).stdout
    return int(r.split('","')[1]) if '","' in r else 0


def player(wait=0):
    """The quiet player and its process id. With wait it never plays, and is only there for Cue to listen to."""
    pidfile, never = HERE.parent / "target" / "player.txt", HERE.parent / "target" / "never"
    pidfile.unlink(missing_ok=True)
    never.unlink(missing_ok=True)
    p = subprocess.Popen(["powershell.exe", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", str(HERE / "play.ps1"), str(HERE.parent / "target" / "quiet.wav"), str(pidfile)] + ([str(never), str(wait)] if wait else ["-stay", "120"]))  # or Cue would say that the call's app has closed
    limit = time.perf_counter() + 30
    while not pidfile.exists() or not pidfile.read_text().strip():
        if time.perf_counter() > limit or p.poll() is not None:
            kill(p)
            raise RuntimeError("the player didn't start")
        time.sleep(0.1)
    return p, pidfile.read_text().strip()


def cue(listen_to, name, env):
    """Starts the copy of Cue with these switches. Its log goes to target/cue-<name>.log. It closes by itself if this script dies."""
    clean = {k: v for k, v in os.environ.items() if k != "WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS"}
    log = open(HERE.parent / "target" / f"cue-{name}.log", "w")
    env = {k: v for k, v in {**clean, "CUE_QUIT": "200", **env}.items() if v is not None}
    return subprocess.Popen([str(HERE.parent / "target" / "check" / "cue.exe"), "--app", listen_to], cwd=HERE.parent, env=env, stdout=log, stderr=log)


def helper(line):
    """The window of 16x16 pixels of Tauri's window library, before Cue has hidden it, in the first moments after a start. It is never drawn."""
    return line.startswith("16x16 at 0,0") and line.endswith("affinity 0")


def listed(windows):
    return " | ".join(line + " (the library's own window, never drawn)" * helper(line) for line in windows)


def nothing_seen():
    return {"polls": 0, "first": None, "last": None, "area": 0, "affinity": [], "outside": 0, "place": None}


def look(mode, pid, seen, windows, rect):
    """Looks once at Cue's windows and adds what it finds. Returns those that are being checked."""
    (bx, by, bw, bh), now, t = rect, cue_windows(pid), time.perf_counter()
    windows += [s for s in now if s not in windows]
    found = target(mode, now)
    if any(map(helper, now)):
        seen["helper"] = t
    if found:
        seen["polls"] += 1
        seen["first"], seen["last"] = seen["first"] or t, t
    for x, y, ww, wh, area, affinity in found:
        seen["area"], seen["place"] = max(seen["area"], area), (x, y, ww)
        seen["outside"] += not (bx <= x and by <= y and x + ww <= bx + bw and y + wh <= by + bh)
        if affinity not in seen["affinity"]:
            seen["affinity"].append(affinity)
    return found


def in_front(pid):
    p = w.DWORD()
    u.GetWindowThreadProcessId(w.HWND(u.GetForegroundWindow()), ctypes.byref(p))
    return p.value == pid


def seen_by(got, a, b):
    """What each capture saw between two moments."""
    return {"frames": {r: [(o["t"], o["d"]) for o in list(g["frames"]) if a <= o["t"] <= b] for r, g in got.items()},
            "places": {r: sorted({str(o["at"]) for o in list(g["frames"]) if a <= o["t"] <= b and o["d"] > 60 and o.get("at")})[:6] for r, g in got.items()},
            "stopped": {r: g["stopped"] for r, g in got.items()}}


OPENERS = {"menu": "open-menu.ts", "files": "open-facts.ts", "picker": "open-picker.ts", "notes": "drive-notes.ts"}


def pretended():
    """Screens for Cue with the place, size and scaling of the real ones, under names the check knows: s0 is the main one, s1 the next."""
    return [{"id": f"s{i}", "name": f"Screen {i + 1}", "main": m["main"], "at": [m["left"], m["top"], m["width"], m["height"]], "dpi": m["dpi"]} for i, m in enumerate(monitors()[:2])]


def run(mode, got, private, watch, drive=None):
    """One run of the app. Returns what each capture saw, what was in front, and whether someone came back."""
    pl, listen_to = player(wait=0 if mode in ("answer", "notes") else 200)
    env = {"CUE_ASIDE": str(ASIDE), **({} if private else {"CUE_SHOWN": "1"})}
    if mode == "notice":
        env |= {"DEEPINFRA_API_KEY": None, "CUE_START": None, "CUE_HANG": "100", "CUE_LATE": "18"}
    else:
        env |= {"CUE_GAIN": "100", "CUE_START": "1"}
    if mode == "notes":
        env["CUE_CLOCK"] = "30"  # a shorter call than 2 minutes has no notes: here 4 seconds are as long
    calls = HERE.parent / "data" / "samples" / "calls"  # what a run saves there is removed after it
    had = set(calls.iterdir()) if calls.exists() else set()
    if mode in ("files", "picker"):
        env |= {"DEEPINFRA_API_KEY": "made-up", "CUE_START": None, "CUE_GAIN": None}  # nothing is asked: the samples are compared already
    if mode in OPENERS or drive:
        env["WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS"] = f"--remote-debugging-port={PORT} --remote-debugging-address=127.0.0.1"
    sizes = HERE.parent / "data" / "samples" / "size"  # read by Cue when it starts. Put back afterwards
    was = sizes.read_bytes() if sizes.exists() else None
    sizes.write_text(SIZE)
    name = {"answer": "", "menu": "menu-", "notice": "notice-", "corner": "corner-", "files": "files-", "picker": "picker-", "notes": "notes-"}[mode] + ("private" if private else "shown")
    a = time.perf_counter()
    app = cue(listen_to, name, env)
    pid, opener, said, opened = app.pid, None, [], None
    menu = {"open": None, "failed": None, "text": None, "checks": 0, "visible": 0}
    seen, windows, front, back, rect = nothing_seen(), [], 0, False, box(mode)
    saved = HERE.parent / "data" / "samples" / "screen"  # Cue writes the choice there. Put back afterwards
    before = saved.read_bytes() if saved.exists() else None
    if drive:
        saved.unlink(missing_ok=True)
        opener = subprocess.Popen([shutil.which("bun"), str(HERE / "drive-screens.ts"), str(PORT), drive, json.dumps(pretended())], stdout=subprocess.PIPE, text=True, cwd=HERE)
        threading.Thread(target=lambda: [said.append((time.perf_counter(), json.loads(line))) for line in opener.stdout], daemon=True).start()
    if mode in OPENERS:
        opener = subprocess.Popen([shutil.which("bun"), str(HERE / OPENERS[mode]), str(PORT)], stdout=subprocess.PIPE, text=True, cwd=HERE)

        def listen():
            for line in opener.stdout:
                said.append((time.perf_counter(), json.loads(line)))
        threading.Thread(target=listen, daemon=True).start()
    try:
        while time.perf_counter() - a < {"answer": 62, "menu": 120, "notice": 45, "corner": 20, "files": 120, "picker": 120, "notes": 90}[mode] and app.poll() is None:
            for t, o in list(said):
                menu.update({k: v for k, v in o.items() if k in menu})
                if "open" in o:
                    opened = t
            if menu["failed"] or opened and time.perf_counter() - opened > 12:
                break
            if watch and idle() < 2:
                back = True
                break
            front += in_front(pid)
            found = look(mode, pid, seen, windows, rect) if mode != "notes" or opened else []
            if mode == "picker" and found and not opened:  # it's Windows' own window, so the page can't say when it is there
                opened, menu["open"] = time.perf_counter(), "yes"
            if opened:
                menu["checks"] += 1
                menu["visible"] += bool(found)
            time.sleep(0.03)
        b = time.perf_counter()
    finally:
        kill(app)
        kill(pl)
        for new in (set(calls.iterdir()) - had if calls.exists() else ()):
            shutil.rmtree(new, ignore_errors=True)
        if opener:
            kill(opener)
        if drive:
            saved.unlink(missing_ok=True) if before is None else saved.write_bytes(before)
        sizes.unlink(missing_ok=True) if was is None else sizes.write_bytes(was)
    time.sleep(3)
    log = (HERE.parent / "target" / f"cue-{name}.log").read_text(errors="replace")
    return {**seen_by(got, a, b), "seen": seen, "menu": menu,
            "answered": any(f'"state":"{x}"' in log for x in ("answer", "more", "figure")),
            "windows": windows, "front": front, "back": back, "start": a, "driver": [o for _, o in said]}


@contextlib.contextmanager
def capturing(rect, disturbed, routes=ROUTES, colour=BACK):
    """The backdrop and all four captures of this part of the screen, and how much each sees with nothing else there. Gives nothing if someone came back."""
    x, y, bw, bh = rect
    life = 300  # seconds. Two starts of the app can each take most of two minutes on a loaded PC
    got = {r: {"frames": [], "ready": False, "stopped": None} for r in routes}
    on = next((m for m in monitors() if m["left"] <= x < m["left"] + m["width"] and m["top"] <= y < m["top"] + m["height"]), monitors()[0])
    there = ",".join(map(str, (x - on["left"], y - on["top"], bw, bh, on["width"], on["height"], *colour)))
    procs = [subprocess.Popen([sys.executable, "-u", __file__, "--backdrop", *map(str, (x, y, bw, bh, life, 0, *colour))], stdout=subprocess.PIPE, text=True)]
    try:
        got["backdrop"] = int(procs[0].stdout.readline().split()[1])
        yield_to = disturbed()
        for r in routes if not yield_to else ():
            g = got[r]
            p = subprocess.Popen([sys.executable, "-u", __file__, "--route", r, str(life + 10), there], stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True)
            procs.append(p)

            def read(p=p, g=g):
                for line in p.stdout:
                    try:
                        o = json.loads(line)
                    except ValueError:
                        continue
                    g["frames"].append(o) if "t" in o else g.update({k: v for k, v in o.items() if k in g})
            threading.Thread(target=read, daemon=True).start()
        limit = time.perf_counter() + 45  # a browser takes long to start on a loaded PC
        while not yield_to and not all(got[r]["ready"] or got[r]["stopped"] for r in routes) and time.perf_counter() < limit:
            yield_to = disturbed()
            time.sleep(0.05)
        yield None if yield_to else (got.pop("backdrop"), got)
    finally:
        for p in procs:
            kill(p)
        time.sleep(1)
        for d in (HERE.parent / "target").glob("browser-profile-*"):  # made by browser.mjs in this run
            shutil.rmtree(d, ignore_errors=True)


def alone(got, rect):
    """How much each capture sees of the backdrop by itself."""
    t = time.perf_counter()
    time.sleep(2)
    for r, g in got.items():
        spot = next((o for o in list(g["frames"]) if o["t"] >= t + 0.5 and o["d"] > 60), None)
        if spot:
            print(f"    backdrop alone, {ROUTES[r]}: {spot['d']} pixels at {spot.get('at')}, pointer in the box: {pointer_in(rect)}", flush=True)
    return {r: max((o["d"] for o in list(g["frames"]) if o["t"] >= t + 0.5), default=-1) for r, g in got.items()}


def stage(mode, watch, disturbed):
    """Privacy on and off for one of the six, with its own backdrop and captures. None if someone came back."""
    global ASIDE
    for ASIDE in sides(mode):
        if not pointer_in(box(mode)):  # else the other side of the overlay, because nobody moves the person's mouse
            break
    if disturbed():
        return None
    with capturing(box(mode), disturbed) as ready:
        if not ready:
            return None
        noise = alone(ready[1], box(mode))
        if disturbed():
            return None
        on = run(mode, ready[1], True, watch)
        if on["back"] or disturbed():
            return None
        off = run(mode, ready[1], False, watch)
        return None if off["back"] else (noise, on, off)


def on_second(watch, disturbed):
    """The answer on the other screen, privacy on and off."""
    global SCREEN, ASIDE
    SCREEN, ASIDE = monitors()[1], 0
    try:
        for ASIDE in sides("answer"):
            if not pointer_in(box("answer")):
                break
        with capturing(box("answer"), disturbed, colour=OTHER) as ready:
            if not ready:
                return None
            global BACK
            main_back, BACK = BACK, OTHER
            try:
                noise = alone(ready[1], box("answer"))
                on = run("answer", ready[1], True, watch, "stay")
                if on["back"] or disturbed():
                    return None
                off = run("answer", ready[1], False, watch, "stay")
            finally:
                BACK = main_back
            return None if off["back"] else (noise, on, off)
    finally:
        SCREEN = None


def moving(watch, disturbed):
    """The panel moved between the screens while an answer is up, both recorded. Returns for each screen: noise, then privacy on and off."""
    global SCREEN, ASIDE
    second = monitors()[1]
    for ASIDE in (-700, 700):
        SCREEN = None
        one = box("answer")
        SCREEN = second
        two = box("answer")
        SCREEN = None
        if not pointer_in(one) and not pointer_in(two):
            break
    with capturing(one, disturbed) as first:
        if not first:
            return None
        with capturing(two, disturbed, colour=OTHER) as other:
            if not other:
                return None
            got = [first[1], other[1]]
            noise = [alone(got[0], one), alone(got[1], two)]
            runs = []
            for private in (True, False):
                # the same run, looked at once through the captures of each screen
                merged = {f"{n}:{r}": g for n, side in enumerate(got) for r, g in side.items()}
                z = run("answer", merged, private, watch, "move")
                if z["back"] or disturbed():
                    return None
                runs.append(z)
            return noise, runs


def moved(noise, runs):
    """What the two screens saw while the panel moved. SEEN, PASS or NOT RUN."""
    on, off = runs
    words, why = [], None
    for z, who, affinity in ((on, "privacy on", 17), (off, "the control", 0)):
        moves = [o for o in z["driver"] if "moved" in o]
        if len(moves) < 4 or z["seen"]["polls"] < 100 or z["seen"]["affinity"] != [affinity] or not z["answered"]:
            why = why or f"{who}: {len(moves)} moves, {z['seen']['polls']} checks, affinity {z['seen']['affinity']}, answered {z['answered']}"
    for n, name in enumerate(("main screen", "other screen")):
        for r, title in ROUTES.items():
            limit = noise[n][r] + 60
            a, b = [d for _, d in on["frames"][f"{n}:{r}"]], [d for _, d in off["frames"][f"{n}:{r}"]]
            seen, clear = sum(d > limit for d in a), sum(d >= max(10 * limit, off["seen"]["area"] // 4) for d in b)
            v = "SEEN" if seen and 0 <= noise[n][r] <= 60 else "PASS" if 0 <= noise[n][r] <= 60 and clear >= 20 and len(a) >= 60 and not on["stopped"][f"{n}:{r}"] and not off["stopped"][f"{n}:{r}"] else "NOT RUN"
            words.append(v)
            print(f"Moving, {name}, {title}: {v}\n    backdrop alone {noise[n][r]}, privacy on: {len(a)} frames, {seen} changed, most {max(a, default=0)}. Privacy off: {len(b)} frames, {clear} clear, most {max(b, default=0)}")
    overall = "SEEN" if "SEEN" in words else "PASS" if set(words) == {"PASS"} and not why else "NOT RUN"
    print(f"RESULT Moving between the screens: {overall}{', ' + why if why else ''}", flush=True)


def strangers(back, pid, rect):
    """Windows that lie over our backdrop in this part of the screen and aren't Cue's, by size only. Nothing if the backdrop itself is gone."""
    out, reached, (x, y, bw, bh) = [], [], rect

    @ctypes.WINFUNCTYPE(w.BOOL, w.HWND, w.LPARAM)
    def each(h, _):  # from the top down
        if h == back:
            reached.append(h)
            return False
        p, r, cloaked = w.DWORD(), w.RECT(), w.DWORD()
        u.GetWindowThreadProcessId(w.HWND(h), ctypes.byref(p))
        u.GetWindowRect(w.HWND(h), ctypes.byref(r))
        ctypes.WinDLL("dwmapi").DwmGetWindowAttribute(w.HWND(h), 14, ctypes.byref(cloaked), 4)
        if p.value != pid and u.IsWindowVisible(w.HWND(h)) and not cloaked.value and r.left < x + bw and r.right > x and r.top < y + bh and r.bottom > y and r.right > r.left and r.bottom > r.top:
            out.append(f"{r.right - r.left}x{r.bottom - r.top} at {r.left},{r.top}")
        return True
    u.EnumWindows(each, 0)
    return out if reached else None


def photo(watch, disturbed, name="over"):
    """The panel over stripes, once for each strength. None if someone came back, or what was saved."""
    from PIL import ImageGrab
    global ASIDE
    ASIDE = TRIAL if ASIDE == TRIAL else -700
    x, y, bw, bh = box("answer")
    pictures, solid = HERE.parent / "target" / "pictures", HERE.parent / "data" / "samples" / "solid"
    pictures.mkdir(exist_ok=True)
    before, saved, why = solid.read_bytes() if solid.exists() else None, [], "no answer in time"
    for old in pictures.glob(f"{name}-?.png"):
        old.unlink()
    if disturbed():
        return None
    solid.unlink(missing_ok=True)  # so the steps begin at the usual strength
    procs = [subprocess.Popen([sys.executable, "-u", __file__, "--backdrop", *map(str, (x, y, bw, bh, 90, 1))], stdout=subprocess.PIPE, text=True)]
    try:
        back = int(procs[0].stdout.readline().split()[1])
        pl, listen_to = player()
        procs.append(pl)
        app = cue(listen_to, "photo", {"CUE_ASIDE": str(ASIDE), "CUE_SHOWN": "1", "CUE_GAIN": "100", "CUE_START": "1", "CUE_QUIT": "85", "WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS": f"--remote-debugging-port={PORT} --remote-debugging-address=127.0.0.1"})
        procs.append(app)
        steps, said = subprocess.Popen([shutil.which("bun"), str(HERE / "photo.ts"), str(PORT)], stdout=subprocess.PIPE, text=True, cwd=HERE), []
        procs.append(steps)
        threading.Thread(target=lambda: [said.append(json.loads(line)) for line in steps.stdout], daemon=True).start()
        limit = time.perf_counter() + 85
        while time.perf_counter() < limit and app.poll() is None:
            if watch and idle() < 2:
                return None
            if not said:
                time.sleep(0.05)
                continue
            o = said.pop(0)
            if "ready" not in o:
                why = o.get("failed")
                break
            if not target("answer", cue_windows(app.pid)):
                why = "the answer wasn't up"
                break
            over = strangers(back, app.pid, (x, y, bw, bh))
            picture = ImageGrab.grab((x, y, x + bw, y + bh)) if over == [] else None  # only the box, which our own stripes fill
            over = strangers(back, app.pid, (x, y, bw, bh)) if picture else over  # a notification may have come just then
            if over != []:
                why = "the backdrop was gone" if over is None else "another window lay over it: " + ", ".join(over)
                print(f"    picture {o['ready']} not saved, {why}", flush=True)
                continue
            picture.save(pictures / f"{name}-{o['ready']}.png")
            saved.append(o["ready"])
    finally:
        for p in reversed(procs):
            kill(p)
        solid.unlink(missing_ok=True) if before is None else solid.write_bytes(before)
    return f"{len(saved)} of 4 saved" + (f", {why}" if why and len(saved) < 4 else "")


def every_window(pid):
    """All visible windows of Cue from the top down: the window, its class, its size, and its privacy setting. None for the setting if the window has just gone."""
    out = []

    @ctypes.WINFUNCTYPE(w.BOOL, w.HWND, w.LPARAM)
    def each(h, _):
        p, r, a, kind = w.DWORD(), w.RECT(), w.DWORD(99), ctypes.create_unicode_buffer(64)
        u.GetWindowThreadProcessId(w.HWND(h), ctypes.byref(p))
        if p.value == pid and u.IsWindowVisible(w.HWND(h)):
            u.GetClassNameW(w.HWND(h), kind, 64)
            u.GetWindowRect(w.HWND(h), ctypes.byref(r))
            got = u.GetWindowDisplayAffinity(w.HWND(h), ctypes.byref(a))
            if a.value != 17 and not u.IsWindowVisible(w.HWND(h)):
                got = 0  # Windows drops the setting once a window is hidden, and it may have closed since the question above
            out.append((h, kind.value, f"{r.right - r.left}x{r.bottom - r.top}", a.value if got else None))
        return True
    u.EnumWindows(each, 0)
    return out


def above(first, second):
    """Whether one window lies over the other."""
    order = []

    @ctypes.WINFUNCTYPE(w.BOOL, w.HWND, w.LPARAM)
    def each(h, _):
        order.append(h)
        return True
    u.EnumWindows(each, 0)
    return first in order and second in order and order.index(first) < order.index(second)


def program(pid):
    """The file a process runs from."""
    k32.OpenProcess.restype = w.HANDLE
    h, name, n = w.HANDLE(k32.OpenProcess(0x1000, False, pid)), ctypes.create_unicode_buffer(1024), w.DWORD(1024)
    ok = k32.QueryFullProcessImageNameW(h, 0, name, ctypes.byref(n))
    k32.CloseHandle(h)
    return Path(name.value) if ok else None


def sounds(loud):
    """Silence, so the player is in Cue's list of apps, and the question."""
    folder, out = HERE.parent / "target", []
    with wave.open(str(HERE / "clips" / "03-runway.wav")) as c:
        kind, words = c.getparams(), array.array("h", c.readframes(c.getnframes()))
    for name, part in (("silence", array.array("h", bytes(2 * 5 * kind.framerate))), ("question", array.array("h", bytes(kind.framerate)) + array.array("h", (x if loud else round(x / 100) for x in words)))):
        with wave.open(str(folder / f"{name}.wav"), "wb") as o:
            o.setparams(kind)
            o.writeframes(part.tobytes())
        out.append(str(folder / f"{name}.wav"))
    return out


def opened(rehearsal=False):
    """Looks at the Cue that the person has opened, while its answer is up. True if it passed. A rehearsal has no captures, and a Cue of its own."""
    global ASIDE, SIZE
    SIZE = "small"  # the person's own Cue can be at any size: take the lowest answer
    root, stop, listed, mine = HERE.parent, threading.Event(), {}, None
    note = root / "target" / "release-commit"
    built = note.read_text().split() if note.exists() else []
    silence, question = sounds(not rehearsal)
    tell = lambda *words: print(time.strftime("%H:%M:%S"), *words, flush=True)
    disturbed = lambda: not rehearsal and idle() < 2
    own = root / "target" / "ask" / "cue-question.exe"  # a copy of bun.exe with a name of its own. Cue counts a program and those of the same name that started it as one app
    own.parent.mkdir(exist_ok=True)
    if not own.exists():
        shutil.copy(shutil.which("bun"), own)
    asker = subprocess.Popen([str(own), str(HERE / "ask.ts"), silence, question], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)
    try:
        if asker.stdout.readline().strip() != "playing":
            sys.exit("NOT RUN: the player didn't start")
        if rehearsal:
            mine = cue(str(own), "opened", {"CUE_DATA": "1", "CUE_START": "1", "CUE_GAIN": "100", "CUE_QUIT": "150"})
        else:
            tell("Open Cue.exe now. In \"Listen to\" choose Bun, that is this check. Then press Start listening and don't touch the PC any more")
        limit, pid = time.time() + 15 * 60, 0
        while not pid:
            ids = [mine.pid] if mine else [int(line.split('","')[1]) for line in subprocess.run(["tasklist", "/FI", "IMAGENAME eq cue.exe", "/FO", "CSV", "/NH"], capture_output=True, text=True).stdout.splitlines() if '","' in line]
            pid = ids[0] if len(ids) == 1 else 0
            if time.time() > limit:
                sys.exit("NOT RUN: there isn't exactly one Cue open")
            time.sleep(0.2)
        path = program(pid)
        sha = hashlib.sha256(path.read_bytes()).hexdigest()
        right = sha in built
        tell(f"Looking at {path}\n         sha256 {sha}\n         {'the one that release.sh built' if right else 'NOT the one that release.sh built'}")
        if not right and not rehearsal:
            sys.exit("NOT RUN: this isn't the Cue.exe for the release")

        def everything():
            while not stop.is_set():
                for h, kind, size, affinity in every_window(pid):
                    if affinity is not None:
                        one = listed.setdefault((kind, affinity), [0, []])
                        one[0] += 1
                        one[1] += [size] if size not in one[1] else []
                time.sleep(0.03)
        threading.Thread(target=everything, daemon=True).start()
        s, since, told, place = scaling(), None, False, None
        for attempt in range(6):
            while True:  # until a call has begun, the panel rests, and nobody touches the PC
                lines = [line for line in cue_windows(pid) if not line.startswith("16x16 ")]
                sizes = [[int(v) for v in line.split(" affinity")[0].split()[-1].split("x")] if " cut to " in line else [int(v) for v in line.split()[0].split("x")] for line in lines]
                resting = len(sizes) == 1 and sizes[0][0] <= 200 * s and sizes[0][1] <= 20 * s
                since = (since or time.time()) if resting else None
                if since and time.time() - since > 3:
                    if not told:
                        tell("The call has begun. Please don't touch the PC until it says so")
                        told = True
                    if rehearsal or idle() >= 8:
                        break
                if time.time() > limit or program(pid) is None:
                    sys.exit("NOT RUN: no call has begun, or Cue was closed")
                time.sleep(0.1)
            (fw, _), (x, y) = [[int(v) for v in part.replace(",", "x").split("x")] for part in (lines[0].split()[0], lines[0].split()[2])]
            ASIDE = x + fw // 2 - u.GetSystemMetrics(0) // 2
            rect = box("answer")
            if y or rect[0] < 0 or rect[0] + W > u.GetSystemMetrics(0):
                sys.exit("NOT RUN: the panel isn't at the top of the main screen")
            if pointer_in(rect):
                tell("The mouse pointer is too close to the panel. Please move it to the middle of the screen")
                while pointer_in(rect):
                    time.sleep(0.2)
                continue
            with capturing(rect, disturbed, {} if rehearsal else ROUTES) as ready:
                if not ready:
                    tell("Someone is at the PC. It begins again when nobody has touched it for 8 seconds")
                    continue
                back, got = ready
                panel = next((h for h, kind, _, _ in every_window(pid) if kind == "Tauri Window"), 0)
                u.SetWindowPos(w.HWND(back), w.HWND(panel), 0, 0, 0, 0, 0x0001 | 0x0002 | 0x0010)  # right under Cue, and over everything else
                over = strangers(back, pid, rect)
                if over != []:
                    sys.exit(f"NOT RUN: something else lies over this place, please close it: {over or 'the backdrop is gone'}")
                noise = alone(got, rect)
                on, a = {"seen": nothing_seen(), "menu": {}, "windows": [], "front": 0, "back": False}, time.perf_counter()
                for _ in range(2):  # once more if the first question wasn't answered
                    tell("Asking the question")
                    asked = time.perf_counter()
                    asker.stdin.write("\n")
                    asker.stdin.flush()
                    while time.perf_counter() - asked < 20 and not (on["seen"]["first"] and time.perf_counter() - on["seen"]["first"] > 9):
                        on["front"] += in_front(pid)
                        look("answer", pid, on["seen"], on["windows"], rect)
                        on["back"] = on["back"] or disturbed()
                        time.sleep(0.03)
                    if on["seen"]["first"] or on["back"]:
                        break
                top = above(panel, back)
                on |= {**seen_by(got, a, time.perf_counter()), "answered": bool(on["seen"]["first"]), "start": a}
                if not on["back"]:
                    tell("The answer was up" if on["answered"] else "There was no answer", "- now the control, the twin without privacy at the same place")
                off = None if on["back"] or not on["answered"] else run("answer", got, False, not rehearsal)
            if on["back"] or off and off["back"]:
                tell("Someone is at the PC. It begins again when nobody has touched it for 8 seconds")
                continue
            if not off:
                sys.exit("NOT RUN: Cue gave no answer to the question. Is it listening to Bun, and does it know deck.md?")
            break
        else:
            sys.exit("NOT RUN: the PC was in use each time")
        stop.set()
        print("Windows' answer for each kind of window of this Cue, since it was opened:")
        for (kind, affinity), (n, all_sizes) in listed.items():
            print(f"    {kind}: {'hidden from capture' if affinity == 17 else f'NOT HIDDEN ({affinity})'}, {n} looks, sizes {', '.join(all_sizes[:8])}{' and more' if len(all_sizes) > 8 else ''}")
        bare = [kind for (kind, affinity), (n, _) in listed.items() if affinity != 17 and not (kind == "Tao Thread Event Target" and n < 60)]  # that one has nothing in it, and is there a moment before Cue can hide it
        middle = [z["seen"]["place"] and z["seen"]["place"][0] + z["seen"]["place"][2] / 2 for z in (on, off)]
        apart = not top or None in middle or abs(middle[0] - middle[1]) > 2
        print(f"The control stood {'at another place, or Cue was under the backdrop' if apart else 'at the same place'}: {on['seen']['place']} and {off['seen']['place']}, {on['seen']['area']} and {off['seen']['area']} pixels")
        if rehearsal:
            why = fault("answer", on, True) or fault("answer", off, False) or bare and "a window wasn't hidden" or apart and "the control stood somewhere else"
            print(f"TRIAL open: {why or 'works'}. In front in {on['front']} checks", flush=True)
            return not why
        good = report("open", noise, on, off) == "PASS" and not bare and not apart
        print(f"RESULT {path}, sha256 {sha}: {'PASS' if good else 'NOT PASSED'}")
        (root / "target" / "checked").write_text(f"{sha}\n{time.strftime('%Y-%m-%d %H:%M:%S')}\n") if good else None
        tell("Done. You can use the PC again")
        return good
    finally:
        stop.set()
        kill(asker)
        if mine:
            kill(mine)


def trial(wanted=()):
    """Everything but the captures, off every monitor. With names, only those of answer menu notice corner files notes second move picker."""
    global ASIDE, SCREEN
    ASIDE, bad = TRIAL, 0
    for mode in ("second", "move"):
        if mode in (wanted or ("second", "move")) and len(monitors()) > 1:
            SCREEN = monitors()[1] if mode == "second" else None
            z = run("answer", {}, True, False, "stay" if mode == "second" else "move")
            SCREEN = None
            if mode == "second":
                why = fault("answer", z, True)
            else:
                moves, s = [o for o in z["driver"] if "moved" in o], z["seen"]
                why = None if len(moves) >= 4 and s["polls"] >= 100 and s["affinity"] == [17] and z["answered"] else f"{len(moves)} moves, {s['polls']} checks, affinity {s['affinity']}, answered {z['answered']}"
            bad += bool(why)
            print(f"TRIAL {mode}: {why or 'works'}. In front in {z['front']} checks. Windows: {listed(z['windows'])}", flush=True)
    for mode in [m for m in ("answer", "menu", "notice", "corner", "files", "notes") if m in (wanted or (m,))]:
        z = run(mode, {}, True, False)
        why = fault(mode, z, True)
        bad += bool(why)
        print(f"TRIAL {mode}: {why or 'works'}. In front in {z['front']} checks. Windows: {listed(z['windows'])}", flush=True)
    if wanted:
        if "picker" in wanted:  # with --open, which shares its desktop
            bad += subprocess.run([sys.executable, str(HERE / "apart.py"), sys.executable, "-u", __file__, "--trial-apart"]).returncode
        print("TRIAL:", f"{bad} FAILED" if bad else f"works: {' '.join(wanted)}", flush=True)
        return bad
    said = photo(False, lambda: False, "trial")  # never over the real ones
    bad += said != "4 of 4 saved"
    print(f"TRIAL photo: {said}. The pictures are empty, because nothing is there", flush=True)
    for old in (HERE.parent / "target" / "pictures").glob("trial-?.png"):
        old.unlink()
    bad += subprocess.run([sys.executable, str(HERE / "apart.py"), sys.executable, "-u", __file__, "--trial-apart"]).returncode
    print("TRIAL:", f"{bad} FAILED" if bad else "all of them work. This says nothing about what a share shows", flush=True)
    return bad


def trial_apart():
    """The two that can't stay off every monitor by themselves, on the desktop of apart.py."""
    global ASIDE
    bad = 0
    for ASIDE in sides("picker"):
        z = run("picker", {}, True, False)
        why = fault("picker", z, True)
        bad += bool(why)
        print(f"TRIAL picker: {why or 'works'}. Windows: {listed(z['windows'])}", flush=True)
    test, samples = HERE.parent / "data" / "test", HERE.parent / "data" / "samples"
    test.mkdir(exist_ok=True)
    for name in ("facts.json", "both.json"):
        shutil.copy(samples / name, test / name)
    try:
        bad += not opened(True)
    except SystemExit as e:
        bad += 1
        print("TRIAL open:", e, flush=True)
    return bad


def during(z, r):
    """The frames captured while the thing checked was on screen."""
    s = z["seen"]
    return [d for t, d in z["frames"][r] if s["first"] is not None and s["first"] + 0.3 <= t <= s["last"]]


def fault(mode, z, private):
    """Why this run can't count, or nothing."""
    s, m, affinity = z["seen"], z["menu"], 17 if private else 0
    who = "privacy on" if private else "the control"
    if mode == "menu" and not m["open"]:
        return f"{who}: the menu didn't open ({m['failed'] or 'no answer in time'})"
    if mode == "picker" and not m["open"]:
        return f"{who}: the file picker didn't open ({m['failed'] or 'not in time'})"
    if mode == "notes" and not m["open"]:
        return f"{who}: the notes page didn't come ({m['failed'] or 'not in time'})"
    if mode == "files" and not m["open"]:
        return f"{who}: the facts of a file didn't open ({m['failed'] or 'no answer in time'})"
    if mode == "files" and len({line.split(" affinity")[0].split()[-1] for line in z["windows"] if target(mode, [line])}) < 2:
        return f"{who}: only one of the two screens came"
    if s["polls"] < 100:
        return f"{who}: the window wasn't on screen long enough ({s['polls']} checks)"
    if mode in OPENERS and m["visible"] < 0.95 * m["checks"]:
        return f"{who}: it didn't stay open ({m['visible']} of {m['checks']} checks)"
    if mode == "notice" and len({line.split()[0] for line in z["windows"] if target(mode, [line])}) < 2:
        return f"{who}: only one of the two lines came"
    if mode == "answer" and not z["answered"]:
        return f"{who}: the log shows no answer"
    if private and s.get("helper", z["start"]) - z["start"] > 10:
        return f"{who}: the library's 16x16 window was still without privacy {s['helper'] - z['start']:.0f} s after the start"
    if s["outside"]:
        return f"{who}: the window reached outside the measured box"
    if (s["affinity"][-1:] if mode == "corner" else s["affinity"]) != [affinity]:  # that window is there a moment before Cue can hide it
        return f"{who}: the window's privacy setting was {s['affinity']}, not [{affinity}]"


def verdict(mode, r, noise, on, off):
    """PASS, SEEN or NOT RUN for one route, with the numbers behind it."""
    limit = noise + (10 if mode == "corner" else 60)  # more than this many changed pixels is something that wasn't there before
    need = max(10 * limit, off["seen"]["area"] // 4)  # what the control has to show, from the noise and the window's own size
    a, b = [d for _, d in on["frames"][r]], during(off, r)
    n = {"noise": noise, "limit": limit, "need": need,
         "on": {"frames": len(a), "while shown": len(during(on, r)), "changed": sum(d > limit for d in a), "most": max(a, default=0)},
         "off": {"frames": len(off["frames"][r]), "while shown": len(b), "clear": sum(d >= need for d in b), "most": max(b, default=0)}}
    if n["on"]["changed"]:  # to tell a leak from a stranger's window: {second after Cue was started: frames}, and when Cue's own was up
        n["on"]["changed at second"] = dict(Counter(int(t - on["start"]) for t, d in on["frames"][r] if d > limit))
        s = on["seen"]
        n["on"]["at"] = on["places"][r]
        n["on"]["cue on screen"] = None if s["first"] is None else (round(s["first"] - on["start"], 1), round(s["last"] - on["start"], 1))
    why = None
    if not 0 <= noise <= 60:
        why = "the backdrop alone wasn't clean" if noise > 60 else "no frames of the backdrop alone"
    elif n["on"]["changed"]:
        return "SEEN", n
    elif mode != "corner" and n["off"]["clear"] < 20:
        why = "the control didn't show it"
    else:
        why = fault(mode, on, True) or fault(mode, off, False)
        if not why and (on["stopped"][r] or off["stopped"][r]):
            why = f"the capture stopped ({on['stopped'][r] or off['stopped'][r]})"
        if not why and n["on"]["while shown"] < 60:
            why = "too few frames while it was on screen"
    return (f"NOT RUN, {why}" if why else "PASS"), n


def report(mode, noise, on, off):
    title = {"answer": "Panel with an answer", "menu": "Menu", "notice": "Both lines at the start", "corner": "Corner at the top left", "files": "Files and their facts", "picker": "Windows' file picker", "notes": "Notes page after a call", "open": "Cue.exe itself, with an answer"}[mode]
    words = []
    for r, route_name in ROUTES.items():
        v, n = verdict("answer" if mode == "open" else mode, r, noise[r], on, off)
        words.append(v.split(",")[0])
        print(f"{title}, {route_name}: {v}\n    backdrop alone {n['noise']}, counts above {n['limit']}, control needs {n['need']}\n    privacy on:  {n['on']}\n    privacy off: {n['off']}")
    for name, z in (("on", on), ("off", off)):
        print(f"{title}, privacy {name}: Cue was in front in {z['front']} checks. Seen: {z['seen']['polls']} checks, affinity {z['seen']['affinity']}. Windows: {listed(z['windows'])}")
    overall = "SEEN" if "SEEN" in words else "PASS" if words == ["PASS"] * len(ROUTES) else "NOT RUN"
    print(f"RESULT {title}: {overall}", flush=True)
    return overall


if __name__ == "__main__":
    u.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
    u.GetForegroundWindow.restype = w.HWND
    if "--route" in sys.argv:
        route(sys.argv[-3], float(sys.argv[-2]), sys.argv[-1])
    elif "--backdrop" in sys.argv:
        backdrop(*map(int, sys.argv[sys.argv.index("--backdrop") + 1:]))
    elif "--trial-apart" in sys.argv:
        sys.exit(trial_apart())
    elif "--trial" in sys.argv:
        sys.exit(trial(sys.argv[sys.argv.index("--trial") + 1:]))
    elif "--open" in sys.argv:
        sys.exit(0 if opened() else 1)
    elif "--now" in sys.argv or "--when-idle" in sys.argv:
        watch, give_up = "--when-idle" in sys.argv, time.time() + 45 * 60
        modes = ["answer", "menu", "notice", "corner", "files", "picker"] if "--all" in sys.argv else ["picker"] if "--picker" in sys.argv else ["menu"] if "--menu" in sys.argv else ["notice"] if "--notice" in sys.argv else ["corner"] if "--corner" in sys.argv else ["files"] if "--files" in sys.argv else ["notes"] if "--notes" in sys.argv else [] if "--photo" in sys.argv else ["answer"]
        modes += ["photo"] if "--photo" in sys.argv else []
        if "--small" in sys.argv:
            SIZE, modes = "small", ["answer"]
        if "--second" in sys.argv or "--move" in sys.argv:
            if len(monitors()) < 2:
                sys.exit("NOT RUN: this PC has one screen")
            modes = [m for m in ("second", "move") if f"--{m}" in sys.argv]
        while watch and idle() < 900:
            if time.time() > give_up:
                sys.exit(f"The PC was in use the whole time, so there is no result for: {', '.join(modes)}.")
            time.sleep(5)
        quiet = time.time()  # since when nobody has touched the PC
        if watch:
            os.environ["CUE_CHECK_WATCH"] = "1"  # the backdrops watch too
        disturbed = lambda: watch and idle() < time.time() - quiet
        while modes:
            print("started", modes[0], time.strftime("%H:%M:%S"), flush=True)
            try:
                result = {"photo": photo, "second": on_second, "move": moving}.get(modes[0], lambda *a: stage(modes[0], *a))(watch, disturbed)
            except Exception as e:  # one check that breaks must not lose the others
                print(f"RESULT {modes[0]}: NOT RUN, {type(e).__name__}: {e}", flush=True)
                modes.pop(0)
                continue
            if result and modes[0] == "photo":
                print("PHOTO:", result, flush=True)
                modes.pop(0)
            elif result and modes[0] == "move":
                modes.pop(0)
                moved(*result)
            elif result and modes[0] == "second":
                modes.pop(0)
                print("On the other screen:")
                report("answer", *result)
            elif result:
                report(modes.pop(0), *result)
            else:
                sys.exit(f"Someone came back at {time.strftime('%H:%M:%S')}, so the check ends here. There is no result for: {', '.join(modes)}.")
    else:
        print(__doc__)
