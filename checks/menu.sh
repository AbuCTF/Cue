#!/bin/sh
# Checks the menu, pause, off and on, and going back to setup in the real app, off every monitor. Hears nothing: it points Cue at this script's own shell.
cd "$(dirname "$0")/.." || exit 1
mkdir -p target
export CUE_ASIDE=-9000 WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS="--remote-debugging-port=9377 --remote-debugging-address=127.0.0.1"
CUE_QUIT=170 LIMIT=175 scripts/run.sh --app "$(cat /proc/$$/winpid)" > target/menu.log 2>&1 & app=$!
timeout 165 bun checks/menu.ts; code=$?; sleep 1.5; kill -0 $app 2>/dev/null && echo "still running after Quit"; wait
grep -vE '"state"' target/menu.log | cut -c1-200
exit $code # also when Cue never opened
