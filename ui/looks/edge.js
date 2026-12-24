// The Edge look: a black shape that grows out of the top of the screen.

const node = (tag, name, ...inside) => {
  const n = document.createElement(tag);
  if (name) n.className = name;
  n.append(...inside.filter((x) => x != null && x !== ""));
  return n;
};
const words = (text = "") =>
  text.split(/\s+/).filter(Boolean).flatMap((w, i) => {
    const s = node("span", "w", w);
    s.style.setProperty("--i", i);
    return i ? [" ", s] : [s];
  });
/** A file name or a source. A long one is in two pieces, so that the middle can give way and not the end. */
const ends = (tag, name, text = "") => {
  if ([...text].length <= 40) return node(tag, name, text);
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
/** Small print under a line. A source on its own goes on the left, right under the words. */
const row = (left, right) => (left || right ? node("div", "row", left && node("span", "", left), right && ends("span", "src", right)) : null);

/** ["Ctrl Alt Enter", "Ctrl Alt Esc"] becomes "Ctrl Alt Enter and Esc". */
const several = (keys) => keys.map((k, i) => (i ? k.replace("Ctrl Alt ", "") : k)).join(", ").replace(/, ([^,]*)$/, " and $1");
const long = (v) => v.conflict.options.some((o) => o.value.length > 12);

const full = {
  rest: () => [],
  ask: (v) => [node("p", "q", ...words(v.question))],
  answer: (v) => [node("p", "big", ...words(v.line)), row(v.detail, v.source)],
  more: (v) => [
    node("ol", "", ...v.points.map((p) => node("li", "", p.text))),
    node("div", "row", node("span", "src"), node("span", "ticks", ...v.points.map(() => node("i")))),
  ],
  figure: (v) => [node("div", "g", node("span", "fig", v.figure), node("div", "", node("p", "t", v.line), ends("p", "src", v.source)))],
  unknown: (v) => [node("p", "flag", "Not in your files"), node("p", "big", ...words(v.line))],
  offline: () => [node("p", "big", "No connection"), row("Your files are still here. Trying again.")],
  problem: (v) => [node("p", "big", v.line), row("Cue can’t answer until this is fixed")],
  nosound: () => [node("p", "big", "Can’t hear the call"), row("Is it playing on another speaker?")],
  paused: () => [node("p", "q", "Paused. Not listening.")],
  open: () => [node("p", "q", "Cue is already open")],
  on: () => [node("p", "q", "Listening")],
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
    const total = v.files.reduce((n, f) => n + (f.facts ?? 0), 0);
    return [
      node("div", "head", node("h2", "", "Files for this meeting"), button("add", null, "", "Add files")),
      v.files.length ? node("ul", "", ...v.files.map((f) => node("li", "", ends("span", "", f.name), node("span", f.problem ? "flag" : "", f.problem || (f.facts == null ? "Reading" : f.facts === 1 ? "1 fact" : `${f.facts} facts`)), Object.assign(button("remove", f.name, "remove", "Remove"), { ariaLabel: `Remove ${f.name}` })))) : null,
      v.conflict && node("div", `conflict${v.conflict.options.length > 2 || long(v) || v.conflict.options.some((o) => [...o.source].length > 40) ? " rows" : ""}${long(v) ? " long" : ""}`, node("p", "flag", v.conflict.question),
        group(v.conflict.question, ...v.conflict.options.map((o) => button("pick", o.id, "", node("b", "", o.value), ends("small", "", o.source))))),
      v.taken?.length && !v.conflict && !v.failed ? node("p", "taken", `${several(v.taken)} ${v.taken.length > 1 ? "are" : "is"} taken. Use Cue’s icon by the clock.`) : null,
      v.failed && v.files.length && !reading && !v.comparing ? node("div", "foot", node("span", "flag", v.failed === true ? "Couldn’t compare your files" : v.failed), node("div", "", button("compare", null, "", "Try again"), start)) :
      node("div", "foot", node("span", "", !v.files.length ? "Cue answers only from what you add" : ready ? `${total} facts, all checked` : v.conflict ? (v.conflict.of > 1 ? `Question ${v.conflict.at} of ${v.conflict.of}` : "Pick one to go on") : v.comparing ? "Comparing your files" : reading ? "Reading your files" : "Nothing to use in these files"), v.conflict?.both ? node("div", "", button("pick", "", "", v.conflict.options.length > 2 ? "All are right" : "Both are right"), start) : start),
    ];
  },
  keys: (v) => [node("h2", "", "Shortcuts"), node("ul", "", ...v.keys.map((k) => node("li", "", node("span", "", k.does), k.taken ? node("span", "flag", "Taken, use Cue’s menu") : node("kbd", "", k.keys))))],
  lost: (v) => [node("p", "lab", "You were on"), node("p", "big", ...words(v.line)), row(v.next && `Next: ${v.next}`)],
};

export function draw(view) {
  const one = view.one && !["rest", "key", "files", "keys"].includes(view.state);
  const text = view.state === "offline" ? "No connection. Trying again." : view.state === "nosound" ? "Can’t hear the call" : view.state === "paused" ? "Paused. Not listening." : view.state === "open" ? "Cue is already open" : view.state === "on" ? "Listening" : view.state === "figure" ? `${view.figure}, ${view.line}` : (view.question ?? view.line);
  return node("section", view.state + (one ? " one" : ""), ...(one ? [node("p", ["ask", "paused", "open", "on"].includes(view.state) ? "q" : "big", ...words(text))] : full[view.state](view)));
}

/** What changes while the same view stays up: the words already said and the point you are on. */
export function update(layer, view) {
  layer.querySelectorAll(".w").forEach((w, i) => w.classList.toggle("said", i < view.said));
  if (view.state !== "more") return;
  const at = Math.min(Math.max(view.at, 0), view.points.length - 1);
  if (view.one) return layer.querySelector(".big").replaceChildren(...words(view.points[at].text));
  layer.querySelectorAll("li").forEach((li, i) => {
    li.dataset.place = i < at || i > at + 2 ? "off" : i === at ? "now" : "next";
  });
  layer.querySelectorAll("i").forEach((t, i) => t.classList.toggle("on", i <= at));
  layer.querySelector(".src").replaceWith(ends("span", "src", view.points[at].source ?? ""));
  Object.assign(layer.querySelector(".ticks"), { role: "img", ariaLabel: `Point ${at + 1} of ${view.points.length}` });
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
  const [was, now] = [from, to].map((x) => [...x.querySelectorAll("button, input")]);
  const free = now.filter((x) => !x.disabled), next = now[was.indexOf(on)];
  const same = here ? free.find((x) => x.id === on.id && x.dataset.act === on.dataset.act && x.dataset.value === on.dataset.value) : null;
  const near = here && (on.matches(".remove") || !to.matches(".files")); // or Enter pressed twice could take a file out
  const goal = same ?? (near ? (next?.disabled ? null : next) ?? free.at(-1) : to.querySelector(".conflict button, .foot button:enabled"));
  waits = !goal && to.matches(".files");
  goal?.focus({ preventScroll: !!same });
}

/** The one sentence that a screen reader says when the view changes. */
const SPOKEN = { files: ".conflict > .flag, .foot > span", key: "label", figure: ".fig, .t", unknown: ".flag, .big", lost: ".lab, .big, .row > span", more: "[data-place=now]", keys: "h2" };
export const spoken = (layer, view) => [...layer.querySelectorAll(layer.classList.contains("one") ? "p" : (SPOKEN[view.state] ?? ".big, .q, .row > span:not(.src)"))].map((x) => x.textContent.trim()).join(". ").replace(/([.?!])\. /g, "$1 ");

/** Fits the shape to the text and returns the size the window needs. Text shrinks, then wraps. It is never cut. */
export function box(panel, layer, view) {
  if (view.state === "rest") {
    panel.style.setProperty("--w", "112px");
    panel.style.setProperty("--h", "5px");
    return [122, 5];
  }
  layer.classList.remove("small", "wrap");
  const wide = () => Math.ceil(layer.scrollWidth) > MAX;
  if (wide()) layer.classList.add("small");
  if (wide()) layer.classList.add("wrap");
  layer.querySelectorAll(".ends > :first-child").forEach(fit);
  const li = [...layer.querySelectorAll("ol li")];
  if (li.length) {
    // Each point is as tall as its own words. There is room for the tallest three in a row, so the panel keeps its size while stepping.
    const gap = layer.classList.contains("wrap") ? 8 : 2;
    const tall = li.map((x) => x.offsetHeight + gap);
    const sum = (a, z) => tall.slice(a, z).reduce((x, y) => x + y, 0);
    const at = li.findIndex((x) => x.dataset.place === "now"); // always the top one, nearest the camera
    li.forEach((x, i) => x.style.setProperty("--y", `${i < at ? -sum(i, at) : sum(at, i)}px`));
    layer.style.setProperty("--tall", `${Math.max(...li.map((_, i) => sum(i, i + 3)))}px`);
  }
  const h = layer.offsetHeight;
  const w = 2 * Math.ceil(layer.getBoundingClientRect().width / 2); // even, so the centred shape sits on whole pixels
  panel.style.setProperty("--w", `${w}px`);
  panel.style.setProperty("--h", `${h}px`);
  return [layer.classList.contains("one") ? w : w + 2 * FLARE, h];
}
const MAX = 680, FLARE = 14; // the smallest width of each state is in edge.css
