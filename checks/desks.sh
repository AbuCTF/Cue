#!/bin/bash
# What follow.sh does not try: scaled screens (120, 144, 192), a narrow portrait screen, and harder cases with a projector. Made-up screens, off every monitor. Five minutes; DESKS=sizes leaves out the projector.
cd "$(dirname "$0")/.." || exit 1
mkdir -p data/test && cp data/samples/facts.json data/samples/both.json data/test/ && rm -f data/test/screen data/test/size || exit 1 # what it chooses is saved there
mkdir -p target/ask; [ -s target/ask/cue-question.exe ] || cp "$(command -v bun)" target/ask/cue-question.exe || exit 1
export CUE_DATA=1 CUE_ASIDE=-9000 CUE_START=1 CUE_GAIN=100 CUE_QUIT=420 LIMIT=440 WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS="--remote-debugging-port=9377 --remote-debugging-address=127.0.0.1"
rm -f target/desks.pid; before=$(powershell.exe -NoProfile -Command 'Get-Process cue -ErrorAction SilentlyContinue | % Id' | tr -d '\r')
[ -z "$before" ] || { echo "NOT RUN: another cue.exe is open ($before)"; exit 1; }
scripts/run.sh --app "$(cygpath -w "$PWD/target/ask/cue-question.exe")" > target/desks.log 2>&1 & app=$!
for i in $(seq 100); do p=$(powershell.exe -NoProfile -Command 'Get-Process cue -ErrorAction SilentlyContinue | % Id' | tr -d '\r'); [ -n "$p" ] && break; sleep 0.2; done
echo "$p" > target/desks.pid
timeout 400 bun checks/desks.ts target/desks.log target/desks.pid; wait $app; echo "Cue ended with code $?"
grep -v '"state"' target/desks.log | cut -c1-200
rm -f data/test/screen data/test/size
