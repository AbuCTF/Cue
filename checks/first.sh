#!/bin/sh
# A first start as on a strange PC, in folders of its own under target/first, off every monitor: a path with a space, an umlaut and Chinese characters, no right to write,
# the speech model missing or cut off, only Cue.exe and its loader, only Cue.exe, WebView2 missing. Without a key and without sound. Two minutes. Needs models/speech.
cd "$(dirname "$0")/.." || exit 1
tasklist.exe //FI "IMAGENAME eq cue.exe" //NH | grep -qi "^cue.exe" && { echo "NOT RUN: another cue.exe is open"; exit 1; }
exe=${CUE_EXE:-target/debug/cue.exe} all=target/first failed=0
rights() { MSYS_NO_PATHCONV=1 icacls.exe "$(cygpath -w "$all/no-writing")" "$@" > /dev/null; } # only this folder
clean() { [ -d $all/no-writing ] && rights /remove:d "*S-1-1-0"; rm -rf "$all"; }
trap clean EXIT; clean
make() { mkdir -p "$all/$1/models/speech" && cp "$exe" "$all/$1/cue.exe" && cp "$(dirname "$exe")/WebView2Loader.dll" "$all/$1/" && ln models/speech/* "$all/$1/models/speech/" || exit 1; }
look() { bun checks/first.ts "$all/$1/cue.exe" "$2" || failed=1; }
make "Größe 会议 a b"; make no-writing; make no-model; make cut-off; make no-webview; mkdir -p $all/empty
make no-folder; rm "$all"/no-folder/models/speech/*; # the empty folder has to stay: without it a test build takes the project's own models/ and data/
 rm "$all/no-model/models/speech/tokens.txt"; rm "$all/cut-off/models/speech/tokens.txt"; head -c 4000 models/speech/tokens.txt > "$all/cut-off/models/speech/tokens.txt"
rights /deny "*S-1-1-0:(WD,AD)" || { echo "NOT RUN: the folder stays writable"; exit 1; }
look "Größe 会议 a b" ""
look no-writing "Cue can’t save in its folder. Move the whole folder to Downloads"
look no-model "Cue’s other files are missing. Unpack the whole zip first"
look no-folder "Cue’s other files are missing. Unpack the whole zip first"
look cut-off "The speech model is damaged. Unpack the zip again"
WEBVIEW2_BROWSER_EXECUTABLE_FOLDER="$(cygpath -w "$PWD/$all/empty")" look no-webview "Cue needs WebView2 from Microsoft. Install it, then start Cue again"
# Cue.exe all alone isn't started: Windows would put its own message on the screen before Cue's first line runs. So this only reads what it needs, and Windows' words for it.
if .tools/mingw/bin/llvm-objdump.exe -p "$exe" | grep -q "DLL Name: WebView2Loader.dll"; then echo "note  only Cue.exe: Windows says \"$(bun checks/first.ts words)\""; else echo "note  only Cue.exe: it starts without the loader, and says what no-folder says"; fi
# What it hears must be the same from the strange folder. The key is made up, so no question is answered.
hear() { printf '[{"id":"a","says":"Runway is 21 months.","quote":"a","file":"deck.md","place":""}]' > "$1/facts.json"; (cd "$2" && CUE_HEARD=1 DEEPINFRA_API_KEY=made-up timeout -s KILL 60 ./cue.exe wav "$(cygpath -w "$OLDPWD/checks/clips/03-runway.wav")" 2>&1) | grep -a "heard:" | tail -1 | sed 's/^ *//'; }
make plain; mkdir -p "$all/plain/data" "$all/Größe 会议 a b/data"; one=$(hear "$all/plain/data" "$all/plain"); two=$(hear "$all/Größe 会议 a b/data" "$all/Größe 会议 a b")
[ -n "$one" ] && [ "$one" = "$two" ] && echo "ok    it hears the same there: $two" || { echo "FAIL  it hears '$one' in a plain folder and '$two' in the strange one"; failed=1; }
[ $failed = 0 ] && echo "RESULT: PASS" || { echo "RESULT: FAILED"; exit 1; }
