# Cue

**Meeting HUD.** Someone in the call asks a question, and a short answer from your own documents appears right under your camera.

![A thin white line at the top of a window: "Runway is 21 months at current burn", and next to it the source, "deck"](docs/panel.png)

Asked: “If you didn’t raise another penny, when would the lights go off?” The panel is the real app. The window behind it is drawn, and Larkfield is an invented company.

- **It listens by itself.** The other side asks, and the answer is there about a second later. You press nothing.
- **It answers only from your files.** PDF, Word, PowerPoint, Excel, CSV, text and Markdown, always with the source. If something isn't in there, it says so.
- **Numbers are copied, not written.** The model only points at a number. The app puts in what the document says.
- **You can look at what it knows.** Press a file to see its facts, and search them for a word or a number.
- **It finds contradictions before the call.** If two files disagree, it asks you which one is right.
- **The sound stays on your PC.** Speech becomes text locally. Only text goes to the model.
- **It stays out of a screen share.** The panel is excluded from capture and is shown only after Windows confirms that. Microsoft gives no guarantee for this, so try it in your own setup first.

Early version, Windows only, in English.

## Use it

1. Download the zip from [Releases](../../releases), unpack it and open `Cue.exe`. It isn't signed, so Windows may warn you.
2. Paste a [DeepInfra](https://deepinfra.com) key. It is stored encrypted, on your PC.
3. Add a file or two. "Listen to" is everything the PC plays, or one app, such as the one with the call.
4. Press Start listening.

| Keys | |
| --- | --- |
| Ctrl Alt Enter | Answer now, and again for more |
| Ctrl Alt Backspace | Where was I |
| Ctrl Alt G | Copy the answer. It stays out of the clipboard history |
| Ctrl Alt Down, Up | Fainter, stronger |
| Ctrl Alt Left, Right | Move it beside the sharing bar of the call, and back |
| Ctrl Alt Esc | Turn Cue off, or on again |

Tell the others when their words are transcribed. In many places you have to.

## How it works

```
sound of the PC -> Nemotron, on the PC -> text -> DeepSeek V4.1 Flash, on DeepInfra -> checks -> panel
```

Both models are open-weight. The app is Rust and Tauri. More in [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).

| Folder | What is in it |
| --- | --- |
| `src/` | The app |
| `ui/` | The panel and the menu |
| `prompts/` | What the model is told |
| `checks/` | Tests of the real app, 20 recorded questions and sets of written ones |
| `samples/` | Documents of an invented company, for testing |

## Build it

Rust 1.100 and Visual Studio's C++ build tools:

```
rustup default stable-x86_64-pc-windows-msvc
cargo test
cargo build --release
```

To run it, put `WebView2Loader.dll` and the folder `models/` from a release next to the program.

Without a release: `sherpa-onnx-c-api.dll` and `onnxruntime.dll` are in `sherpa-onnx-v1.13.8-win-x64-shared-MT-Release-no-tts.tar.bz2` from the [sherpa-onnx releases](https://github.com/k2-fsa/sherpa-onnx/releases/tag/v1.13.8). Take the one with `no-tts`: the others contain espeak-ng, which is under the GPL.

## License

MIT. The typeface is Source Serif 4, under the SIL Open Font License. The speech model has its own license from NVIDIA.
