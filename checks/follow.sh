#!/bin/bash
# "Show on" and Follow me, in the real app: with screens that are only pretended, off every monitor. Three minutes. Hears only a player made for this, at 1% volume.
cd "$(dirname "$0")/.." || exit 1
mkdir -p data/test && cp data/samples/facts.json data/samples/both.json data/test/ && rm -f data/test/screen data/test/size || exit 1 # what it chooses is saved there
mkdir -p target/ask; [ -s target/ask/cue-question.exe ] || cp "$(command -v bun)" target/ask/cue-question.exe || exit 1
export CUE_DATA=1 CUE_ASIDE=-9000 CUE_START=1 CUE_GAIN=100 CUE_QUIT=165 LIMIT=175 WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS="--remote-debugging-port=9377 --remote-debugging-address=127.0.0.1"
rm -f target/follow.pid; before=$(powershell.exe -NoProfile -Command 'Get-Process cue -ErrorAction SilentlyContinue | % Id' | tr -d '\r')
[ -z "$before" ] || { echo "NOT RUN: another cue.exe is open ($before)"; exit 1; }
scripts/run.sh --app "$(cygpath -w "$PWD/target/ask/cue-question.exe")" > target/follow.log 2>&1 & app=$!
for i in $(seq 100); do p=$(powershell.exe -NoProfile -Command 'Get-Process cue -ErrorAction SilentlyContinue | % Id' | tr -d '\r'); [ -n "$p" ] && break; sleep 0.2; done
echo "$p" > target/follow.pid
timeout 160 bun checks/follow.ts target/follow.log target/follow.pid; wait $app; echo "Cue ended with code $?"
grep -v '"state"' target/follow.log | cut -c1-200
rm -f data/test/screen data/test/size
