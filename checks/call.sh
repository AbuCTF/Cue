#!/bin/bash
# Six spoken questions in a row, with the menu opened again and again in between.
# Off every monitor, at 1% volume, hearing only the player, with a time limit.
cd "$(dirname "$0")/.." || exit 1
stamp() { perl -MTime::HiRes=time -pe 'BEGIN { $| = 1 } printf "%.2f ", time'; }
C=checks/clips; bun checks/quiet.ts target/quiet6.wav $C/03-runway.wav $C/07-outage.wav $C/16-none.wav $C/03-runway.wav $C/07-outage.wav $C/16-none.wav || exit 1
rm -f target/go target/player.txt target/call.log target/call-menu.log
powershell.exe -NoProfile -ExecutionPolicy Bypass -File checks/play.ps1 "$(pwd -W)/target/quiet6.wav" "$(pwd -W)/target/player.txt" "$(pwd -W)/target/go" 80 & player=$!
for i in $(seq 50); do [ -s target/player.txt ] && break; sleep 0.2; done
[ -s target/player.txt ] || { echo "NOT RUN: no player"; exit 1; }
(CUE_HEARD=1 CUE_QUIT=110 CUE_GAIN=100 CUE_START=1 CUE_ASIDE=-9000 LIMIT=150 WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS="--remote-debugging-port=9377 --remote-debugging-address=127.0.0.1" scripts/run.sh --app "$(tr -d '\r\n ' < target/player.txt)" 2>&1 | stamp > target/call.log; echo "Cue ended with code ${PIPESTATUS[0]}" >> target/call.log) & app=$!
for i in $(seq 350); do grep -qE " [0-9.]+ +ready" target/call.log && break; sleep 0.2; done
grep -qE " [0-9.]+ +ready" target/call.log || echo "NOT READY in 70 s"
touch target/go
while kill -0 $player 2>/dev/null; do timeout 15 bun checks/open-menu.ts 9377 2>&1 | stamp >> target/call-menu.log; sleep 1; done
wait; cut -c1-200 target/call.log
echo "menu: opened $(grep -c '"open"' target/call-menu.log), failed $(grep -c '"failed"' target/call-menu.log)"
bun checks/call.ts
