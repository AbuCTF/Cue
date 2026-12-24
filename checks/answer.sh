#!/bin/sh
# Pictures of an answer, "You were on" and the longer answer in the real app, and whether anything jumps while the panel changes its size.
# Off every monitor, at 1% volume, hearing only the player, with data/samples. The question is played once Cue is listening.
cd "$(dirname "$0")/.." || exit 1
bun checks/quiet.ts target/quiet1.wav checks/clips/03-runway.wav || exit 1
rm -f target/go target/player.txt target/answer.log
powershell.exe -NoProfile -ExecutionPolicy Bypass -File checks/play.ps1 "$(pwd -W)/target/quiet1.wav" "$(pwd -W)/target/player.txt" "$(pwd -W)/target/go" 110 & player=$!
for i in $(seq 50); do [ -s target/player.txt ] && break; sleep 0.2; done
[ -s target/player.txt ] || { echo "NOT RUN: the player didn't start"; kill $player 2>/dev/null; exit 1; }
export WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS="--remote-debugging-port=9377 --remote-debugging-address=127.0.0.1"
CUE_QUIT=200 CUE_GAIN=100 CUE_START=1 CUE_ASIDE=-9000 LIMIT=235 scripts/run.sh --app "$(tr -d '\r\n ' < target/player.txt)" > target/answer.log 2>&1 & app=$!
timeout 210 bun checks/answer.ts; result=$?
# ALRM, so that timeout hard-kills Cue if it didn't quit by itself. Only what was started here is stopped.
sleep 2; kill -0 $app 2>/dev/null && { echo "still running after Quit"; kill -ALRM $app 2>/dev/null; }
[ -e target/go ] || kill $player 2>/dev/null
wait; [ $result = 0 ] || cut -c1-200 target/answer.log
exit $result
