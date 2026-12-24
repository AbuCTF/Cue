#!/bin/sh
# Starts Cue a second time, again and again, while the first one is in every state that matters. Off every monitor, at 1% volume, hearing only the player, with data/samples.
cd "$(dirname "$0")/.." || exit 1
tasklist.exe //FI "IMAGENAME eq cue.exe" //NH | grep -qi "^cue.exe" && { echo "NOT RUN: another cue.exe is open"; exit 1; }
bun checks/quiet.ts target/quiet1.wav checks/clips/03-runway.wav || exit 1
rm -f target/go target/player.txt target/second.log
powershell.exe -NoProfile -ExecutionPolicy Bypass -File checks/play.ps1 "$(pwd -W)/target/quiet1.wav" "$(pwd -W)/target/player.txt" "$(pwd -W)/target/go" 110 & player=$!
for i in $(seq 50); do [ -s target/player.txt ] && break; sleep 0.2; done
[ -s target/player.txt ] || { echo "NOT RUN: the player didn't start"; kill $player 2>/dev/null; exit 1; }
export CUE_ASIDE=-9000 CUE_DATA=2 CUE_START=1 WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS="--remote-debugging-port=9377 --remote-debugging-address=127.0.0.1"
CUE_QUIT=165 CUE_GAIN=100 LIMIT=180 scripts/run.sh --app "$(tr -d '\r\n ' < target/player.txt)" > target/second.log 2>&1 & app=$!
timeout 170 bun checks/second.ts "$(tr -d '\r\n ' < target/player.txt)"; result=$?
[ -e target/go ] || kill $player 2>/dev/null
wait $app; echo "the first Cue ended with code $?"
[ $result = 0 ] || cut -c1-200 target/second.log
exit $result
