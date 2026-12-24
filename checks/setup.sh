#!/bin/sh
# Checks the setup screens of the real app, off every monitor. Uses data/test, never the real data. Hears nothing: it points Cue at this script's own shell.
cd "$(dirname "$0")/.." || exit 1
mkdir -p target data/test
rm -f data/test/facts.json data/test/both.json data/test/uncompared # left by an earlier check, or the first screen would not be empty
export CUE_ASIDE=-9000 CUE_DATA=1 WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS="--remote-debugging-port=9377 --remote-debugging-address=127.0.0.1"
quiet=$(cat /proc/$$/winpid)
CUE_QUIT=11 env -u DEEPINFRA_API_KEY timeout -s KILL 20 "${CUE_EXE:-target/debug/cue.exe}" --app "$quiet" > target/setup-key.log 2>&1 &
timeout 11 bun checks/setup.ts key; wait
CUE_QUIT=70 LIMIT=75 scripts/run.sh --app "$quiet" > target/setup-files.log 2>&1 &
timeout 68 bun checks/setup.ts files; tail -3 target/setup-files.log | cut -c1-300
