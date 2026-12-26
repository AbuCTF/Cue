#!/bin/bash
# The panel on this PC's own screens, for real, about two minutes: place, size, and going from one to the other. Shows Cue, so the person at this PC has to have said yes to it first.
# "dry" does the same off every monitor. Starts only if nobody has touched the PC for 15 minutes, and stops at once if somebody does. Hears only a player made for this, at 1% volume.
cd "$(dirname "$0")/.." || exit 1
aside=0; [ "$1" = dry ] && aside=-9000
idle=$(powershell.exe -NoProfile -ExecutionPolicy Bypass -File scripts/idle.ps1 | tr -d '\r'); [ $aside != 0 ] || [ "$idle" -ge 900 ] || { echo "NOT RUN: somebody was at the PC $idle s ago"; exit 1; }
mkdir -p data/test target/ask && cp data/samples/facts.json data/samples/both.json data/test/ && rm -f data/test/screen data/test/size || exit 1
[ -s target/ask/cue-question.exe ] || cp "$(command -v bun)" target/ask/cue-question.exe || exit 1
# Also as 0, CUE_ASIDE keeps Cue from the keyboard and from the clipboard.
export CUE_DATA=1 CUE_ASIDE=$aside CUE_START=1 CUE_GAIN=100 CUE_QUIT=140 LIMIT=150 WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS="--remote-debugging-port=9377 --remote-debugging-address=127.0.0.1"
rm -f target/desk.pid; before=$(powershell.exe -NoProfile -Command 'Get-Process cue -ErrorAction SilentlyContinue | % Id' | tr -d '\r')
[ -z "$before" ] || { echo "NOT RUN: another cue.exe is open ($before)"; exit 1; }
scripts/run.sh --app "$(cygpath -w "$PWD/target/ask/cue-question.exe")" > target/desk.log 2>&1 & app=$!
for i in $(seq 100); do p=$(powershell.exe -NoProfile -Command 'Get-Process cue -ErrorAction SilentlyContinue | % Id' | tr -d '\r'); [ -n "$p" ] && break; sleep 0.2; done
echo "$p" > target/desk.pid
timeout 135 bun checks/desk.ts target/desk.log target/desk.pid; result=$?; [ $result = 0 ] || kill $app 2>/dev/null; wait $app; echo "Cue ended with code $?"
rm -f data/test/screen data/test/size; grep -v '"state"' target/desk.log | cut -c1-200; exit $result
