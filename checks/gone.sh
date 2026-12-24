#!/bin/sh
# The call's app closes during a call and comes back. Off every monitor, at 1% volume, hearing only a player made for this in target/player. About 90 seconds.
cd "$(dirname "$0")/.." || exit 1
tasklist.exe //FI "IMAGENAME eq cue.exe" //NH | grep -qi "^cue.exe" && { echo "NOT RUN: another cue.exe is open"; exit 1; }
mkdir -p target/player && bun build --compile checks/player.ts --outfile target/player/cue-player.exe > /dev/null || exit 1
bun checks/quiet.ts target/quiet1.wav checks/clips/03-runway.wav || exit 1
rm -f target/go-1 target/go-2 target/gone.log
CUE_ASIDE=-9000 CUE_DATA=2 CUE_START=1 CUE_QUIT=100 CUE_GAIN=100 LIMIT=115 WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS="--remote-debugging-port=9377 --remote-debugging-address=127.0.0.1" \
  scripts/run.sh --app "$(cygpath -w "$PWD/target/player/cue-player.exe")" > target/gone.log 2>&1 & app=$!
timeout 105 bun checks/gone.ts; result=$?
wait $app
[ $result = 0 ] || grep -v '"files"' target/gone.log | cut -c1-200 | tail -15
exit $result
