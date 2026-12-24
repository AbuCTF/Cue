#!/bin/sh
# A slow start: "Cue is opening", then the panel, or after three minutes "Cue couldn't open". And a second start meanwhile. Off every monitor, without a key, a call or sound. CUE_LATE isn't used, so this is the real three minutes.
# notice.sh <seconds that opening takes> ...   Without any: 20, 70 and 200. Six minutes for all three.
cd "$(dirname "$0")/.." || exit 1
tasklist.exe //FI "IMAGENAME eq cue.exe" //NH | grep -qi "^cue.exe" && { echo "NOT RUN: another cue.exe is open"; exit 1; }
failed=0
for s in ${@:-20 70 200}; do timeout 260 bun checks/notice.ts $s || failed=1; done
[ $failed = 0 ] && echo "RESULT: PASS" || { echo "RESULT: FAILED"; exit 1; }
