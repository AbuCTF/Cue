#!/bin/sh
# Picking the app to listen to, before and during a call, and moving the panel beside a sharing bar. Off every monitor, at 1% volume, hearing only a player made for this in target/player. Two minutes.
# Never prints the names of the apps on this PC.
cd "$(dirname "$0")/.." || exit 1
tasklist.exe //FI "IMAGENAME eq cue.exe" //NH | grep -qi "^cue.exe" && { echo "NOT RUN: another cue.exe is open"; exit 1; }
mkdir -p target/player && bun build --compile checks/player.ts --outfile target/player/cue-player.exe > /dev/null || exit 1
bun checks/quiet.ts target/quiet1.wav checks/clips/03-runway.wav && bun checks/quiet.ts target/quiet2.wav checks/clips/07-outage.wav || exit 1 # two questions, because the same one again is another matter
rm -f target/go-1 target/go-2 target/apps.log
CUE_ASIDE=-9000 CUE_DATA=2 CUE_QUIT=150 CUE_GAIN=100 LIMIT=160 WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS="--remote-debugging-port=9377 --remote-debugging-address=127.0.0.1" \
  scripts/run.sh --app "$(cygpath -w "$PWD/target/player/cue-player.exe")" > target/apps.log 2>&1 & app=$!
timeout 150 bun checks/apps.ts; result=$?
wait $app
[ $result = 0 ] || grep -v '"files"' target/apps.log | cut -c1-200 | tail -15
exit $result
