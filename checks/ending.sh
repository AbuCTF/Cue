#!/bin/bash
# Windows shuts down in the middle of a call: what is saved, and that the call can go on after it. Only the message that Windows would send goes to Cue, nothing else on this PC notices.
# Needs a check build with CUE_CLOCK: here a second counts as half a minute. Off every monitor, at 1% volume, hearing only a player made for this. One minute.
# It saves calls in data/test and removes only the ones it made. Two real requests, one for each question.
cd "$(dirname "$0")/.." || exit 1
before=$(powershell.exe -NoProfile -Command 'Get-Process cue -ErrorAction SilentlyContinue | % Id' | tr -d '\r')
[ -z "$before" ] || { echo "NOT RUN: another cue.exe is open ($before)"; exit 1; }
mkdir -p data/test/calls target/ask && cp data/samples/facts.json data/samples/both.json data/test/ && rm -f data/test/screen data/test/size || exit 1
[ -s target/ask/cue-question.exe ] || cp "$(command -v bun)" target/ask/cue-question.exe || exit 1
export BASH_EXE=$(cygpath -w "$(command -v bash)")
export CUE_DATA=1 CUE_ASIDE=-9000 CUE_GAIN=100 CUE_CLOCK=30 LIMIT=260 CUE_QUIT=250 WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS="--remote-debugging-port=9377 --remote-debugging-address=127.0.0.1"
timeout 200 bun checks/ending.ts
