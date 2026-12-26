# Cue

private meeting HUD for windows.

someone in the call asks a question, and a short answer from your own documents appears under your camera, a little over a second later.
it listens by itself, says where the answer is from, and says so when it finds nothing there.
no account, no bot in the call, no tracking.

![Cue: the files before a call, an answer during it, the longer answer and the menu](docs/demo.png)

The panel and the menu are the real app, the window behind them is drawn. Larkfield is an invented company.

### Architecture

![How Cue works: files become checked facts before the call, and questions become checked answers during it](docs/architecture.png)

### Install

There is no release yet. When there is one: take the zip from [Releases](../../releases), unpack it and open `Cue.exe`.
It isn't signed, so Windows may warn you.

runs on Windows 11, in English. Windows 10 from version 2004 may work, but nobody has tried it.

or build it, with Rust 1.100 and Visual Studio's C++ build tools:

```bash
git clone https://github.com/AbuCTF/Cue.git
cd Cue
cargo test
cargo build --release
```

To run it, put `WebView2Loader.dll` and the folder `models/` with the speech model next to the program. `sherpa-onnx-c-api.dll` and
`onnxruntime.dll` come from `sherpa-onnx-v1.13.8-win-x64-shared-MT-Release-no-tts.tar.bz2` of
[sherpa-onnx](https://github.com/k2-fsa/sherpa-onnx/releases/tag/v1.13.8). Take the one with `no-tts`: the others contain espeak-ng, which is under the GPL.

### Quick start

1. Paste a [DeepInfra](https://deepinfra.com) key. Windows encrypts it, and it stays on your PC.
2. Add the files for this meeting. If two of them disagree on a number, Cue asks you which one is right.
3. Press **Start listening**.

Tell the others when their words are transcribed. In many places you have to.

### Features

| Feature | Description |
|---------|-------------|
| **Only your files** | PDF, Word, PowerPoint, Excel, CSV, text and Markdown. Every answer names its source |
| **Numbers are copied, not written** | The model only points at a number. The app puts in what the document says |
| **Honest gaps** | If the files don't say it, neither does Cue |
| **Likely questions** | Before the call, Cue tries what the other side will probably ask and shows where it has no answer. You add a sentence, and it has one |
| **More on request** | One key for the longer answer, one for "where was I" |
| **Small and see-through** | One line as wide as its words. The mouse passes through it. Three sizes, four strengths |
| **On the right screen** | One screen of your choice, or the one you work on. During a call it never goes to a projector by itself |
| **As long as the call takes** | Plan 30, 45 or 60 minutes and Cue says when they are nearly over. It never cuts a call off, and it can go on after a crash |
| **Notes after the call** | What they asked, what Cue showed, and what is left to check. Made on your PC |
| **Out of the screen share** | Shown only after Windows confirms that it is excluded from capture. Microsoft gives no guarantee for this, so try it in your own setup first |
| **One app or everything** | Listen only to the program with the call, so that music and alerts stay out. Needs Windows 11 |

### Keys

| Keys | |
|------|---|
| `Ctrl Alt Enter` | Answer now, and again for more |
| `Ctrl Alt Backspace` | Where was I |
| `Ctrl Alt G` | Copy the answer. It stays out of the clipboard history |
| `Ctrl Alt Down` `Up` | Fainter, stronger |
| `Ctrl Alt Left` `Right` | Beside the call's sharing bar, and back |
| `Ctrl Alt Esc` | Turn Cue off, or on again |

### What leaves your PC

| What | Where it goes |
|------|---------------|
| The text of the files you add | To DeepInfra, to find the facts in them |
| What the other side says, as text, with those facts | To DeepInfra, to find the answer |
| Who the call is with, if you type it under Likely questions | To DeepInfra, with the facts, to find the questions |
| The sound of the call | Nowhere. It becomes text on your PC and isn't saved |
| The notes after a call | Nowhere. They stay in Cue's folder until you delete them under Past calls |

### Modules

| Folder | What is in it |
|--------|---------------|
| `src/` | The app, in Rust |
| `ui/` | The panel and the menu |
| `prompts/` | What the model is told |
| `checks/` | Tests of the real app, recorded questions and written ones |
| `samples/` | Documents of the invented company |

See [How Cue works](docs/ARCHITECTURE.md) for the whole way from a question to the panel.

### License

`MIT`

The typeface is Source Serif 4, under the SIL Open Font License. The speech model has its own license from NVIDIA.
The libraries and their licenses are in [licences](licences).
