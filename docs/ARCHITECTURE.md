# How Cue works

One Windows program in Rust (Tauri 2) with two small web pages, the panel and the menu. There is no server and no installer. Everything Cue keeps is in `data/`, next to the program.

```
setup:   files -> document.rs -> model.rs (prompts/facts.txt) -> facts.rs checks each fact -> data/facts.json
                                 model.rs (prompts/conflicts.txt) -> the person picks the right value

call:    sound.rs -> speech.rs -> live.rs -> model.rs (prompts/answer.txt) -> facts.rs checks -> view -> ui/panel.js
                                          -> model.rs (prompts/longer.txt) -> kept until asked for
```

## The parts

| File | What it does |
| --- | --- |
| `src/main.rs` | Commands (`facts`, `text`, `ask`, `wav`, or no command for the app), shared state, the menu's actions, shortcuts, the icon next to the clock, and the loop between setup and a call |
| `src/setup.rs` | Key, files, reading, files that disagree. Ends when Start listening is pressed. Knows nothing about windows |
| `src/document.rs` | PDF, Word, PowerPoint with notes, Excel, CSV, text and Markdown into parts such as "page 4". Excel numbers and dates look the way Excel shows them |
| `src/facts.rs` | The fact sheet and every check on what the model writes |
| `src/likely.rs` | Likely questions before a call. The model that writes them sees one general line and not the files, then each one is asked twice exactly as in a call. A gap means that Cue finds nothing, not that the files have nothing. A sentence of the person's own goes through the same checks as one from a file |
| `src/live.rs` | The call: sound in, views out. When to ask, when to show, when to clear. Knows nothing about windows |
| `src/model.rs` | DeepInfra, over HTTPS only. Model `deepseek-ai/DeepSeek-V4.1-Flash-1214`, thinking off |
| `src/sound.rs` | Records what the PC plays, or only one app (`--app`), as 16 kHz mono. Follows a change of speaker. Stops recording while paused |
| `src/speech.rs` | Live transcription on this PC: Nemotron through sherpa-onnx's C interface |
| `src/apps.rs` | The app that Cue listens to: finding it again after a restart, noticing that it has closed, and the list of apps that play sound |
| `src/window.rs` | The panel and menu windows: hidden from capture, place (middle, beside the sharing bar or below it), size, full screen, the file picker |
| `src/screens.rs` | Which screens there are, their names, which one Cue belongs on, and whether two show the same picture. What decides is plain functions with tests |
| `src/calls.rs`, `src/calls/notes.rs` | One call from its beginning to its notes, the list of past calls, and going on with a call. What was heard is only in memory. The notes are the questions that Cue reacted to and what it showed, made without the model |
| `src/awake.rs` | Keeps the PC and the screen awake while Cue listens to a call |
| `src/key.rs` | Saves the key encrypted by Windows, for this person on this PC |
| `ui/panel.js` | Draws one view at a time and tells the app how big the panel is |
| `ui/looks/light.js`, `light.css` | The light look. It can be swapped on its own. The size of everything on the panel during a call follows from `--size` |
| `ui/menu.*` | The menu of the icon next to the clock |
| `prompts/` | What the model is told. Built into the program, so a change needs a build |

## The view: what the app and the page agree on

`live.rs` and `setup.rs` send one JSON object per change, for example `{ "state": "answer", "line": ..., "source": ... }`. The list of states and their fields is the comment at the top of `ui/panel.js`. `main.rs` adds `one: true` over full-screen apps, which means a single line.

Back from the page: `size` (the panel's width and height), `ready`, and `act` with a button's name and value (`key`, `add`, `remove`, `pick`, `start`). The menu sends `menu` with a name, and `menu_ready` with its height.

`figure`, and the fields `detail` and `said`, are drawn by the page but never sent by the app yet.

## Facts and answers

1. The model turns a document into facts: `id`, `says`, `quote`, `asked`. A fact is kept only if its quote is in the document and every number in it is there too. `asked` holds everyday ways to ask for it, and only the model sees them.
2. `Sheet` replaces each number, price and date with a placeholder, such as `{runway.2=21}`. Names such as SOC 2 are left alone. The whole sheet goes with every question, ahead of what was said, so DeepInfra can reuse the start of the prompt.
3. The model replies `SKIP`, or a fact's id and a line of at most eight words, or `NONE` and an honest line.
4. `Sheet::read` fills in the placeholders. If the line has a number of its own, or one from another fact, the fact's checked sentence is shown in its place. In the longer answer, a point that fails is left out.

What this can't catch: a wrong claim without a number, and a right number from the wrong fact. That is why the source is always shown.

## The timing of an answer

The constants are at the top of `src/live.rs`.

- 0.24 s of quiet: ask for a draft. A new draft replaces the last one.
- 0.6 s of quiet: a finished draft may be shown, if nothing new was said.
- 1.2 s of quiet: what they said is over, and it becomes the "before" of the next question.
- 0.9 s without new words counts as a pause too, for calls with music or noise.
- An answer stays for 25 s, the longer one for 75 s.
- Every question is sent twice at the same moment, and the first reply is used. Five connections are kept open.
- The longer answer is written as soon as the short one is shown.
- Without a connection the panel says so and asks again every 2 s, up to 8 times.

## The length of a call

- The person plans 30, 45 or 60 minutes, or no end. Five minutes before the end and at the end there is one short line, only while nothing else is on the panel, and not later than a minute after its moment.
- Nothing ends a call but the person. If its app has been closed for 3 minutes, or nobody has spoken for 30 minutes past the planned end (60 without one), it counts as over: the notes are saved and the PC may sleep. When somebody speaks again, it's the same call.
- `data/calls/<day and time>/` has `call.json`, written every 30 s during the call, and `notes.json`, written at the end, when Cue is closed and when Windows shuts down.
- For ten minutes after it ended, however that was, a call can go on. A call under two minutes, or one in which nothing was said, leaves nothing.

## Staying private

- `private()` in `window.rs` sets `WDA_EXCLUDEFROMCAPTURE` and reads it back before each time a window is shown. If Windows didn't apply it, the window stays hidden.
- `copied()` hides the panel while two displays show the same picture, because a copy for a projector isn't a capture. Checked five times a second.
- The window is exactly as big as the panel, so nothing has to be clicked through.
- **Which screen:** the main one, one that was picked, or "Follow me", the one with the window in front for a second. Follow me goes only to screens that were there when it was picked, because one plugged in later may be a projector. Nothing moves while something is being read. When the panel goes to another screen with a new answer, it stays hidden until the page has drawn that answer, so the old one is never seen there.
- The panel has the no-activate style during a call. It is lifted only on the setup screens, which need typing.
- The file picker is hidden from capture through a hook, before it can be seen.
- The icon next to the clock is drawn by Windows and is visible in a whole-screen share.

## Threads

One thread runs setup and the call. Sound, the file picker and the loading of the speech model have their own, and requests run on Tokio. They talk through channels: `Act` for setup, `Event` for the call. `Shared` in `main.rs` holds what the menu needs.
