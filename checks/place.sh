#!/bin/sh
# Moves the panel beside a sharing bar and back, and films its window: it may never be seen in a wrong place. Off every monitor, at 1% volume, hearing only a player made for this in target/player. One minute.
# CUE_SCALE=1.25 or 1.5 does it as if the display were scaled, without touching its settings.
cd "$(dirname "$0")/.." || exit 1
tasklist.exe //FI "IMAGENAME eq cue.exe" //NH | grep -qi "^cue.exe" && { echo "NOT RUN: another cue.exe is open"; exit 1; }
mkdir -p target/player && bun build --compile checks/player.ts --outfile target/player/cue-player.exe > /dev/null || exit 1
bun checks/quiet.ts target/quiet1.wav checks/clips/03-runway.wav || exit 1
rm -f target/go-1 target/go-2 target/place.log
CUE_START=1 CUE_ASIDE=-9000 CUE_DATA=2 CUE_QUIT=150 CUE_GAIN=100 LIMIT=160 WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS="--remote-debugging-port=9377 --remote-debugging-address=127.0.0.1${CUE_SCALE:+ --force-device-scale-factor=$CUE_SCALE}" \
  scripts/run.sh --app "$(cygpath -w "$PWD/target/player/cue-player.exe")" > target/place.log 2>&1 & app=$!
timeout 150 bun checks/place.ts; result=$?
wait $app
[ $result = 0 ] || grep -v '"files"' target/place.log | cut -c1-200 | tail -15
exit $result
