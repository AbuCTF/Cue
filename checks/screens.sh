#!/bin/bash
# Runs screens.ts against the real app, off every monitor. Hears nothing: it points Cue at this script's own shell.
cd "$(dirname "$0")/.." || exit 1
export CUE_ASIDE=-9000 CUE_START=1 CUE_QUIT=100 LIMIT=110 WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS="--remote-debugging-port=9377 --remote-debugging-address=127.0.0.1"
rm -f target/screens.pid; before=$(powershell.exe -NoProfile -Command 'Get-Process cue -ErrorAction SilentlyContinue | % Id' | tr -d '\r')
[ -z "$before" ] || { echo "NOT RUN: another cue.exe is open ($before)"; exit 1; }
scripts/run.sh --app "$(cat /proc/$$/winpid)" > target/screens.log 2>&1 & app=$!
for i in $(seq 100); do p=$(powershell.exe -NoProfile -Command 'Get-Process cue -ErrorAction SilentlyContinue | % Id' | tr -d '\r'); [ -n "$p" ] && break; sleep 0.2; done
echo "$p" > target/screens.pid
timeout 95 bun checks/screens.ts target/screens.log target/screens.pid; wait $app; echo "Cue ended with code $?"
grep -v '"state"' target/screens.log | cut -c1-200
