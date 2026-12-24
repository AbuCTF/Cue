#!/bin/sh
# The mouse passes through the panel in every state of a call, and only the setup screens can be clicked. Then copying. Asks Windows who would get a click, and never moves the mouse.
# Off every monitor, at 1% volume, hearing only the player. Nothing goes on the real clipboard. About a minute.
cd "$(dirname "$0")/.." || exit 1
tasklist.exe //FI "IMAGENAME eq cue.exe" //NH | grep -qi "^cue.exe" && { echo "NOT RUN: another cue.exe is open"; exit 1; }
bun checks/quiet.ts target/quiet1.wav checks/clips/03-runway.wav || exit 1
rm -f target/go target/player.txt target/mouse.log
powershell.exe -NoProfile -ExecutionPolicy Bypass -File checks/play.ps1 "$(pwd -W)/target/quiet1.wav" "$(pwd -W)/target/player.txt" "$(pwd -W)/target/go" 60 & player=$!
for i in $(seq 50); do [ -s target/player.txt ] && break; sleep 0.2; done
[ -s target/player.txt ] || { echo "NOT RUN: the player didn't start"; kill $player 2>/dev/null; exit 1; }
CUE_ASIDE=-9000 CUE_DATA=2 CUE_QUIT=100 CUE_GAIN=100 LIMIT=110 WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS="--remote-debugging-port=9377 --remote-debugging-address=127.0.0.1" \
  scripts/run.sh --app "$(tr -d '\r\n ' < target/player.txt)" > target/mouse.log 2>&1 & app=$!
timeout 100 bun checks/mouse.ts; failed=$?
[ -e target/go ] || kill $player 2>/dev/null
wait $app $player
[ $failed = 0 ] && echo "RESULT: PASS" || { grep -v '"files"' target/mouse.log | cut -c1-200 | tail -20; echo "RESULT: FAILED"; exit 1; }
