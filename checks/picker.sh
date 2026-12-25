#!/bin/sh
# Windows' file picker in the real app: Windows confirms that it is hidden, and it goes at once when a display is duplicated, also if it is open already.
# It runs on a desktop of its own that is on no monitor (apart.py), because Windows puts the picker on a monitor whatever Cue wants. Without a key and without sound. One minute.
#   checks/picker.sh         a build with the test switches: target/debug/cue.exe, or CUE_EXE
#   checks/picker.sh real    Cue.exe itself, in a folder of its own: its start without a key, the files and the picker. It has no switches, so nothing is duplicated there
cd "$(dirname "$0")/.." || exit 1
tasklist.exe //FI "IMAGENAME eq cue.exe" //NH | grep -qi "^cue.exe" && { echo "NOT RUN: another cue.exe is open"; exit 1; }
exe=${CUE_EXE:-target/debug/cue.exe}; python=$(ls .tools/uv/python/*/python.exe | head -1)
[ "$1" = real ] && exe=${CUE_EXE:-Cue.exe}
[ -s "$exe" ] && [ -s "$(dirname "$exe")/WebView2Loader.dll" ] && [ -s data/samples/facts.json ] || { echo "NOT RUN: $exe, its loader or data/samples is missing"; exit 1; }
sha256sum "$exe"; unset DEEPINFRA_API_KEY CUE_SHOWN
rm -rf target/picker && mkdir -p target/picker/models/speech target/picker/data && ln models/speech/* target/picker/models/speech/ && cp "$exe" target/picker/cue.exe && cp "$(dirname "$exe")/WebView2Loader.dll" target/picker/ && cp data/samples/facts.json data/samples/both.json target/picker/data/ || exit 1
timeout -s KILL 150 "$python" checks/apart.py bun checks/picker.ts "$1"; code=$?
sleep 1; rm -rf target/picker; [ $code = 0 ] && echo "RESULT: PASS" || { echo "RESULT: FAILED"; exit 1; }
