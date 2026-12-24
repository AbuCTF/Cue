#!/bin/sh
# Loses the connection during a spoken question and brings it back. The answer should still arrive. Off every monitor, at 1% volume.
cd "$(dirname "$0")/.." || exit 1
bun checks/quiet.ts target/quiet1.wav checks/clips/03-runway.wav
bun checks/offline.ts "${1:-21}" & proxy=$!
powershell.exe -NoProfile -ExecutionPolicy Bypass -File checks/play.ps1 "$(pwd -W)/target/quiet1.wav" "$(pwd -W)/target/player.txt" & sleep 1.5
HTTPS_PROXY=http://127.0.0.1:9378 CUE_QUIT=26 CUE_GAIN=100 CUE_START=1 CUE_ASIDE=-9000 LIMIT=30 scripts/run.sh --app "$(tr -d '\r\n ' < target/player.txt)" 2>&1 | cut -c1-200; kill $proxy; wait
