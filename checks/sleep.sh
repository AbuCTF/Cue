#!/bin/sh
# The PC is never put to sleep. Cue gets the message that Windows sends after sleep, and once every thread of it stands still for 12 seconds, as in sleep. Then the monitors are "another one" for a while, as when they wake up one by one.
# Off every monitor, at 1% volume, hearing only the player. About a minute and a half.
cd "$(dirname "$0")/.." || exit 1
tasklist.exe //FI "IMAGENAME eq cue.exe" //NH | grep -qi "^cue.exe" && { echo "NOT RUN: another cue.exe is open"; exit 1; }
bun checks/quiet.ts target/quiet1.wav checks/clips/03-runway.wav || exit 1
rm -f target/go target/player.txt target/sleep.log
powershell.exe -NoProfile -ExecutionPolicy Bypass -File checks/play.ps1 "$(pwd -W)/target/quiet1.wav" "$(pwd -W)/target/player.txt" "$(pwd -W)/target/go" 80 & player=$!
for i in $(seq 50); do [ -s target/player.txt ] && break; sleep 0.2; done
[ -s target/player.txt ] || { echo "NOT RUN: the player didn't start"; kill $player 2>/dev/null; exit 1; }
CUE_ASIDE=-9000 CUE_DATA=2 CUE_START=1 CUE_QUIT=110 CUE_GAIN=100 LIMIT=120 WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS="--remote-debugging-port=9377 --remote-debugging-address=127.0.0.1" \
  scripts/run.sh --app "$(tr -d '\r\n ' < target/player.txt)" > target/sleep.log 2>&1 & app=$!
timeout 110 bun checks/sleep.ts; failed=$?
[ -e target/go ] || kill $player 2>/dev/null
wait $app $player
[ $failed = 0 ] && echo "RESULT: PASS" || { grep -v '"files"' target/sleep.log | cut -c1-200 | tail -20; echo "RESULT: FAILED"; exit 1; }
