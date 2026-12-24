#!/bin/sh
# The line "Cue couldn't open", for when a call to Windows hangs. Off every monitor, without a key, a call or sound. About 75 seconds.
# Two at once, on two test folders: one with the privacy setting off, to look at the text, and one with it on.
cd "$(dirname "$0")/.." || exit 1
tasklist.exe //FI "IMAGENAME eq cue.exe" //NH | grep -qi "^cue.exe" && { echo "NOT RUN: another cue.exe is open"; exit 1; }
PRIVATE=1 timeout 95 bun checks/notice.ts > target/notice-hidden.log 2>&1 & other=$!
timeout 95 bun checks/notice.ts; a=$?
wait $other; b=$?
echo "with the privacy setting on:"; cat target/notice-hidden.log
[ $a = 0 ] && [ $b = 0 ] && echo "RESULT: PASS" || { echo "RESULT: FAILED"; exit 1; }
