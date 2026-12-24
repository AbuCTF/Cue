#!/bin/sh
# A question is played while the speech model is still loading, and Pause is pressed before Cue has worked through it. After that nothing of it may be heard.
# Then Pause is pressed when Cue has understood the question and waits for the answer, which may not come up any more.
# Then the whole question while Cue is off. Then the same without either, as proof that the question would have been heard. Off every monitor, at 1% volume, hearing only the player. About three minutes. checks/pause.sh pause answer runs only these parts.
cd "$(dirname "$0")/.." || exit 1
tasklist.exe //FI "IMAGENAME eq cue.exe" //NH | grep -qi "^cue.exe" && { echo "NOT RUN: another cue.exe is open"; exit 1; }
bun checks/quiet.ts target/quiet1.wav checks/clips/03-runway.wav || exit 1
failed=0
for part in ${@:-pause answer off control}; do
  rm -f target/go target/player.txt target/pause.log
  powershell.exe -NoProfile -ExecutionPolicy Bypass -File checks/play.ps1 "$(pwd -W)/target/quiet1.wav" "$(pwd -W)/target/player.txt" "$(pwd -W)/target/go" 60 & player=$!
  for i in $(seq 50); do [ -s target/player.txt ] && break; sleep 0.2; done
  [ -s target/player.txt ] || { echo "NOT RUN: the player didn't start"; kill $player 2>/dev/null; exit 1; }
  CUE_ASIDE=-9000 CUE_DATA=2 CUE_START=1 CUE_HEARD=1 CUE_QUIT=60 CUE_GAIN=100 LIMIT=75 WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS="--remote-debugging-port=9377 --remote-debugging-address=127.0.0.1" \
    scripts/run.sh --app "$(tr -d '\r\n ' < target/player.txt)" > target/pause.log 2>&1 & app=$!
  echo "== $part"; timeout 70 bun checks/pause.ts $part || { failed=1; grep -v '"files"' target/pause.log | cut -c1-200 | tail -12; }
  [ -e target/go ] || kill $player 2>/dev/null
  wait $app $player
done
[ $failed = 0 ] && echo "RESULT: PASS" || { echo "RESULT: FAILED"; exit 1; }
