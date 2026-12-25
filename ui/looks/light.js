// The Light look: one small line on thin white, at the top edge. The screen behind it stays visible.

const node = (tag, name, ...inside) => {
  const n = document.createElement(tag);
  if (name) n.className = name;
  n.append(...inside.filter((x) => x != null && x !== ""));
  return n;
};
/** Which words are the figure that was asked for. They are set larger. Not a year, a date or the number in a name such as "ISO 27001". */
const MONTH = /^(jan|feb|mar|apr|may|jun|jul|aug|sep|oct|nov|dec)[a-z]*\.?$/i;
const figures = (list) => list.map((w, i) => {
  const before = list[i - 1] ?? "", after = list[i + 1] ?? "";
  if (/^(thousand|million|billion|trillion)[.,;]?$/i.test(w)) return /^[$€£]?\d/.test(before);
  if (!/^[$€£]?\d[\d.,]*[%kKmM]?[.,;]?$/.test(w)) return false;
  if (/[$€£%]/.test(w) || /^(thousand|million|billion|trillion)/i.test(after)) return true;
  return !/^(19|20)\d\d[.,;]?$/.test(w) && !MONTH.test(before) && !MONTH.test(after) && !/^[A-Z]{2,}$/.test(before);
});
const words = (text = "", plain) => {
  const list = text.split(/\s+/).filter(Boolean), big = plain ? [] : figures(list);
  return list.flatMap((w, i) => (i ? [big[i] && big[i - 1] ? "\u00a0" : " ", node("span", big[i] ? "w n" : "w", w)] : [node("span", big[i] ? "w n" : "w", w)]));
};
/** No line ends with a full stop, whoever wrote it. "a.m.", "Inc." and "..." keep theirs. */
const SHORT = /^(\p{L}{1,2}\.)+\p{L}\.$|^(Inc|Ltd|Corp|Co|Jr|Sr|Jan|Feb|Mar|Apr|Jun|Jul|Aug|Sept?|Oct|Nov|Dec|approx|etc|incl|excl|est|avg|max|min|vs)\.$/u;
const unstop = (line) => {
  let end = line;
  while (end?.lastChild) end = end.lastChild;
  const text = end?.data?.trimEnd() ?? "";
  if (/[^.]\.$/.test(text) && !SHORT.test(text.split(/[\s(]+/).at(-1))) end.data = text.slice(0, -1);
};
/** A file name or a source. A long one is in two pieces, so that the middle can give way and not the end. */
const ends = (tag, name, text = "", most = 40) => {
  if ([...text].length <= most) return node(tag, name, text);
  const end = [...text.match(/[^\s_-]*.{14}$/su)[0].trimStart()].slice(-24).join(""); // from the start of a word, if that isn't far
  return node(tag, `${name} ends`, node("span", "", text.slice(0, -end.length)), node("span", "", end));
};
/** Shortens the first piece until both fit. */
const fit = (first) => {
  const text = [...(first.whole ??= first.textContent)];
  const wide = (n) => ((first.textContent = n < text.length ? text.slice(0, n).join("").trimEnd() + "…" : first.whole), first.scrollWidth > first.clientWidth + 1);
  if (!wide(text.length)) return;
  let [a, z] = [0, text.length]; // a fits, z doesn't
  while (z - a > 1) { const n = (a + z) >> 1; if (wide(n)) z = n; else a = n; }
  wide(a);
};
/** A button. Pressing it sends its name and value to the app. */
const button = (act, value, name, ...inside) => {
  const b = node("button", name, ...inside);
  b.type = "button";
  b.dataset.act = act;
  if (value != null) b.dataset.value = value;
  return b;
};
/** Buttons that belong together, with the question they answer. */
const group = (label, ...inside) => Object.assign(node("div", "", ...inside), { role: "group", ariaLabel: label });
/** One line: what to say, and after it what is only looked at. */
const bar = (...parts) => node("div", "bar", ...parts.filter(Boolean));
const say = (text, plain) => node("p", "big", ...words(text, plain));
/** The second answer. A whole sentence is set smaller, so that the first one stays the one that is read first. */
const second = ({ line, source }) => { const p = say(line, !source); if (line.length > 60) p.classList.add("whole"); return p; };
const side = (text) => (text ? node("span", "side", text) : null);
const src = (text) => (text ? ends("span", "src", text) : null);

/** ["Ctrl Alt Enter", "Ctrl Alt Up"] becomes "Ctrl Alt Enter and Up". */
const several = (keys) => keys.map((k, i) => (i ? k.replace("Ctrl Alt ", "") : k)).join(", ").replace(/, ([^,]*)$/, " and $1");
const long = (v) => v.conflict.options.some((o) => o.value.length > 12);

const many = (n, what) => `${n} ${what}${n === 1 ? "" : "s"}`;
/** What Cue knows is missing from a file: the rest of it, facts it didn't find in the file again, and charts. */
const gaps = ({ dropped, cut, charts }) => [cut ? "not read to the end" : dropped ? `${dropped} left out` : "", charts ? `${many(charts, "chart")} not fully read` : ""].filter(Boolean);
/** How many facts, and what is missing. Two reasons are too long for a row, the list of facts names both. */
const count = (f) => { const why = gaps(f); return many(f.facts, "fact") + (why.length > 1 ? ", some missing" : why[0] ? `, ${why[0]}` : ""); };
/** The line at the bottom. It says "found" and nothing more: a file can have facts that Cue missed, and nobody can know that. What is known to be missing is named, because the row that says so may be out of sight. */
/** Whether something went wrong. Charts alone don't count: of a line with 365 points Cue keeps the two ends on purpose, and that is said, but not in red. */
const short = (f) => f.cut || f.dropped || (f.problem && /\.\w+$/.test(f.name)); // a row without an ending is no file: the window to choose files failed
const sum = (files) => {
  const used = files.filter((f) => !f.problem), add = (what, list = used) => list.reduce((n, f) => n + (f[what] ?? 0), 0);
  const out = files.filter((f) => f.problem && short(f)).length, cut = used.filter((f) => f.cut).length, dropped = add("dropped", used.filter((f) => !f.cut)), charts = add("charts");
  const why = [dropped && `, ${dropped} left out`, out && `. ${many(out, "file")} not used`, cut && `. ${many(cut, "file")} not read to the end`, charts && `. ${many(charts, "chart")} not fully read`].filter(Boolean);
  return `${many(add("facts"), "fact")} found${why.length > 1 ? ", some are missing" : why[0] ?? ""}`; // the rows say which file, and why
};

/** A file. If it has facts, pressing it shows them. */
const row = (f) => {
  const parts = [ends("span", "", f.name, gaps(f).length ? 24 : 40), node("span", f.problem || f.cut || f.dropped ? "flag" : "", f.problem || (f.facts == null ? "Reading" : count(f)))];
  return f.facts && !f.problem ? button("facts", f.name, "row", ...parts) : node("div", "row", ...parts);
};
/** For looking something up: "185000" finds "$185,000", and "creme" finds "Crème". */
const plain = (text) => text.normalize("NFKD").replace(/\p{M}/gu, "").replace(/(\d),(?=\d)/g, "$1").replace(/’/g, "'").toLowerCase();

const full = {
  rest: () => [],
  ask: (v) => [node("p", "q", ...words(v.question, true))],
  answer: (v) => [bar(say(v.line), !v.also || v.also.source !== v.source ? src(v.source) : null), v.also && bar(second(v.also), src(v.also.source)), v.detail && node("p", "detail", v.detail)],
  more: (v) => [node("ol", "", ...v.points.map((p, i) => node("li", "", say(p.text), v.points[i + 1] && node("span", "next", ...words(v.points[i + 1].text, true)),
    node("span", "of", p.source ? ends("span", "src", p.source) : null, node("span", "", `${i + 1} of ${v.points.length}`)))))],
  figure: (v) => [bar(node("p", "big", node("span", "n fig", v.figure), " ", v.line), src(v.source))],
  unknown: (v) => [bar(node("span", "flag", "Not in your files"), say(v.line, true))],
  offline: () => [bar(say("No connection"), side("Your files are still here. Trying again."))],
  problem: (v) => [bar(say(v.line, true), side("Cue can’t answer until this is fixed"))],
  nosound: (v) => [bar(say("Can’t hear the call"), side(v.app ? `${v.app} isn’t open` : "Is it playing on another speaker?"))],
  paused: () => [node("p", "q", "Paused. Not listening.")],
  open: () => [node("p", "q", "Cue is already open")],
  on: () => [node("p", "q", "Listening")],
  copied: (v) => [node("p", "q", v.line)],
  listen: (v) => {
    const line = (id, name, about) => {
      const b = button("app", id, "", node("span", "tick"), node("span", "", name), node("small", "", about));
      if (id === (v.chosen ?? "")) b.ariaCurrent = "true";
      return node("li", "", b);
    };
    return [
      node("div", "head", node("h2", "", "Listen to"), button("back", null, "", "Back")),
      node("ul", "apps", line("", "Everything", "All sound on this PC"), ...v.apps.map((a) => line(a.id, a.name, { playing: "Playing now", quiet: "Quiet", closed: "Not open" }[a.state]))),
      node("p", "hint", "Apps show up here once they play a sound\nIn a browser, Cue hears every tab."),
    ];
  },
  facts: (v) => {
    const all = v.facts.length === 1 ? "1 fact" : `${v.facts.length} facts`;
    const list = node("ul", "", ...v.facts.map((f) => node("li", "", node("span", "", f.says), f.place && node("small", "", f.place))));
    const rows = [...list.children], texts = v.facts.map((f) => plain(`${f.says} ${f.place ?? ""}`));
    const none = node("li", "none"), number = node("output", "", all), input = node("input");
    const known = gaps(v).join(", ").replace(/^(\d+) left/, (_, n) => `${many(+n, "fact")} left`).replace(/^n/, "N");
    const hint = node("p", "hint", known ? node("span", v.cut || v.dropped ? "flag" : "", known) : "Cue can miss facts in a file, and then it doesn’t know them", "\nIf a fact is missing here, write it in a text file and add that");
    none.hidden = true;
    list.append(none);
    Object.assign(list, { tabIndex: 0, ariaLabel: "Facts" }); // the arrow keys move it
    Object.assign(input, { type: "search", id: "find", autocomplete: "off", spellcheck: false, placeholder: "Find a word or a number", ariaLabel: "Find a word or a number" });
    input.addEventListener("input", () => {
      list.style.height = `${list.offsetHeight}px`; // the panel keeps its size, however few are left
      const want = plain(input.value).split(/\s+/).filter(Boolean);
      let n = 0;
      rows.forEach((row, i) => { if (!(row.hidden = !want.every((x) => texts[i].includes(x)))) n++; });
      none.hidden = n > 0;
      none.replaceChildren(...(n ? [] : [node("span", "", `Nothing with “${input.value.trim()}”. Try another word`), node("span", "", "If it’s missing, write it in a text file and add that")]));
      hint.style.visibility = n ? "" : "hidden"; // what to do about it is said right there
      number.textContent = want.length ? `${n} of ${rows.length}` : all;
      list.scrollTop = 0;
    });
    input.addEventListener("keydown", (e) => {
      const step = { ArrowDown: 72, ArrowUp: -72 }[e.key];
      if (step) { e.preventDefault(); list.scrollTop += step; }
    });
    return [
      node("div", "head", ends("h2", "", v.file), button("back", null, "", "Back")),
      node("div", "field", input, number),
      list,
      hint,
    ];
  },
  key: (v) => {
    const input = node("input");
    Object.assign(input, { type: "password", id: "key", autocomplete: "off", spellcheck: false, placeholder: "DeepInfra key" });
    const label = node("label", v.problem && !v.busy ? "flag" : "", v.problem || "Paste your DeepInfra key. It stays on this PC.");
    label.htmlFor = "key";
    const connect = button("key", null, "go", "Connect");
    connect.disabled = !!v.busy;
    return [node("h2", "", "Connect a model"), label, node("div", "field", input, connect)];
  },
  files: (v) => {
    const reading = v.files.some((f) => f.facts == null);
    const ready = v.files.some((f) => f.facts) && !v.conflict && !v.comparing && !v.failed && !reading;
    const start = button("start", null, "go", "Start listening");
    start.disabled = !ready;
    const missing = v.files.some(short);
    return [
      node("div", "head", node("h2", "", "Files for this meeting"), button("add", null, "", "Add files")),
      v.files.length ? node("ul", "", ...v.files.map((f) => node("li", "", row(f), Object.assign(button("remove", f.name, "remove", "Remove"), { ariaLabel: `Remove ${f.name}` })))) : null,
      v.conflict && node("div", `conflict${v.conflict.options.length > 2 || long(v) || v.conflict.options.some((o) => [...o.source].length > 40) ? " rows" : ""}${long(v) ? " long" : ""}`, node("p", "flag", v.conflict.question),
        group(v.conflict.question, ...v.conflict.options.map((o) => button("pick", o.id, "", node("b", "", o.value), ends("small", "", o.source))))),
      v.app !== undefined && v.files.length && !v.conflict ? node("div", "from", node("p", "", "Listen to ", node("b", "", v.app ?? "Everything")), button("listen", null, "", "Change")) : null,
      v.taken?.length && !v.conflict && !v.failed ? node("p", "taken", `${several(v.taken)} ${v.taken.length > 1 ? "are" : "is"} taken. Use Cue’s icon by the clock.`) : null,
      v.failed && v.files.length && !reading && !v.comparing ? node("div", "foot", node("span", "flag", v.failed === true ? "Couldn’t compare your files" : v.failed), node("div", "", button("compare", null, "", "Try again"), start)) :
      node("div", "foot", node("span", ready && missing ? "flag" : "", !v.files.length ? "Cue answers only from what you add" : ready ? sum(v.files) : v.conflict ? (v.conflict.of > 1 ? `Question ${v.conflict.at} of ${v.conflict.of}` : "Pick one to go on") : v.comparing ? "Comparing your files" : reading ? "Reading your files" : "Nothing to use in these files"), v.conflict?.both ? node("div", "", button("pick", "", "", v.conflict.options.length > 2 ? "All are right" : "Both are right"), start) : start),
    ];
  },
  keys: (v) => [node("h2", "", "Shortcuts"), node("ul", "", ...v.keys.map((k) => node("li", "", node("span", "", k.does), k.taken ? node("span", "flag", "Taken, use Cue’s menu") : node("kbd", "", k.keys))))],
  lost: (v) => [node("div", "was", node("span", "lab", "You were on"), say(v.line), ...(v.also ? [node("span", ""), second(v.also)] : v.next ? [node("span", "lab", "Next"), node("span", "next", ...words(v.next, true))] : []))],
};

export function draw(view) {
  const one = view.one && !["rest", "key", "files", "facts", "listen", "keys"].includes(view.state);
  const layer = node("section", view.state + (one ? " one" : ""), ...full[view.state](view));
  if (view.state === "facts") layer.dataset.file = view.file;
  layer.querySelectorAll("p, label, .side, .next, .flag").forEach(unstop);
  if (one) layer.querySelectorAll(".side, .src, .of, .detail, .next, .lab, .flag").forEach((x) => x.remove()); // over full screen only the words
  return layer;
}

/** What changes while the same view stays up: the words already said and the point you are on. */
export function update(layer, view) {
  layer.querySelectorAll(".w").forEach((w, i) => w.classList.toggle("said", i < view.said));
  if (view.state !== "more") return;
  const at = Math.min(Math.max(view.at, 0), view.points.length - 1);
  layer.querySelectorAll("li").forEach((li, i) => {
    li.dataset.place = i === at ? "now" : "off";
    li.ariaHidden = String(i !== at);
  });
}

let waits = false; // the keyboard was on a button that is gone
/** A new drawing of the same screen keeps its place: a file list stays where it was scrolled to. New files are at the end, so then the end is shown. */
export function keep(from, to) {
  const [a, b] = [from, to].map((x) => (x.matches(".files") ? x.querySelector("ul") : null));
  if (a && b) b.scrollTop = b.children.length > a.children.length ? b.scrollHeight : a.scrollTop;
  // The keyboard stays on the same button. If that one is gone, it moves to the one that took its place.
  // While Cue compares, nothing has it, so that Enter does nothing. Then the next question, Try again or Start gets it.
  const on = document.activeElement, here = from.contains(on);
  if (!here && !waits) return;
  if (here && to.matches(".facts") && !from.matches(".facts")) return to.querySelector("input").focus();
  const back = here && from.matches(".facts") && [...to.querySelectorAll("[data-act=facts]")].find((x) => x.dataset.value === from.dataset.file); // to the file it came from
  if (back) return back.focus();
  if (here && to.matches(".listen") && !from.matches(".listen")) return to.querySelector("[aria-current]")?.focus();
  const [was, now] = [from, to].map((x) => [...x.querySelectorAll("button, input")]);
  const free = now.filter((x) => !x.disabled), next = now[was.indexOf(on)];
  const same = here ? free.find((x) => x.id === on.id && x.dataset.act === on.dataset.act && x.dataset.value === on.dataset.value) : null;
  const near = here && (on.matches(".remove") || !to.matches(".files")); // or Enter pressed twice could take a file out
  const goal = same ?? (near ? (next?.disabled ? null : next) ?? free.at(-1) : to.querySelector(".conflict button, .foot button:enabled"));
  waits = !goal && to.matches(".files");
  goal?.focus({ preventScroll: !!same });
}

/** The one sentence that a screen reader says when the view changes. */
const SPOKEN = { files: ".conflict > .flag, .foot > span", key: "label", unknown: ".flag, .big", lost: ".lab, .big, .next", more: "[data-place=now] .big", keys: "h2", listen: "h2", facts: "h2, .hint" };
export const spoken = (layer, view) => [...layer.querySelectorAll((SPOKEN[view.state] ?? ".big, .q, .side, .detail"))].map((x) => x.textContent.trim()).join(". ").replace(/([.?!])\. /g, "$1 ");

/** Makes the panel as big as its words and returns the size the window needs. A long line wraps. It is never cut and never gets smaller. */
export function box(panel, layer, view) {
  const size = (w, h) => {
    // Its edges sit on whole pixels of the screen, also at 125 and 150%, or the thin line around it gets soft on one side.
    const dot = devicePixelRatio, left = Math.floor(((innerWidth - w) / 2) * dot) / dot;
    [w, h] = [["left", "right"].includes(panel.dataset.side) ? Math.ceil(w * dot) / dot : innerWidth - 2 * left, Math.ceil(h * dot) / dot];
    panel.style.setProperty("--w", `${w}px`);
    panel.style.setProperty("--h", `${h}px`);
    return [Math.ceil(w) + 2 * SIDE, Math.ceil(h) + BELOW];
  };
  if (view.state === "rest") return size(44, 3);
  layer.classList.remove("wrap");
  layer.style.width = "";
  const room = parseFloat(panel.style.getPropertyValue("--room")) || Infinity; // the free width beside a sharing bar
  if (layer.scrollWidth > Math.min(room, WIDE * parseFloat(getComputedStyle(layer).fontSize))) {
    layer.classList.add("wrap");
    // Only as wide as its longest line, or there would be empty room at the end.
    const lines = [...layer.querySelectorAll(".big, .q, .next")], text = document.createRange();
    const spare = Math.min(...lines.map((x) => (text.selectNodeContents(x), x.clientWidth - Math.max(...[...text.getClientRects()].map((c) => c.right - x.getBoundingClientRect().left)))));
    if (spare > 1 && spare < Infinity) layer.style.width = `${Math.ceil(layer.offsetWidth - spare) + 1}px`;
  }
  layer.querySelectorAll(".ends > :first-child").forEach(fit);
  return size(Math.ceil(layer.getBoundingClientRect().width), layer.offsetHeight);
}
const WIDE = 32, SIDE = 8, BELOW = 8; // WIDE: the widest a line gets, in sizes of its letters. SIDE and BELOW: the room for the shadow, or the window's edge would cut it off
