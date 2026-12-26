#!/bin/bash
# The page with the likely questions, in the real app: find them, fill a gap with a sentence, get that sentence as the answer in a call, and take it away again.
# Off every monitor, at 1% volume, hearing only a player made for this. Some thirty real requests, about 0.1 cent. One to two minutes.
cd "$(dirname "$0")/.." || exit 1
tasklist.exe //FI "IMAGENAME eq cue.exe" //NH | grep -qi "^cue.exe" && { echo "NOT RUN: another cue.exe is open"; exit 1; }
start_over() { mkdir -p data/test target/ask target/pictures && cp data/samples/facts.json data/samples/both.json data/test/ && rm -f data/test/screen data/test/size data/test/uncompared data/test/missing.json; }
start_over || exit 1; trap start_over EXIT
[ -s target/ask/cue-question.exe ] || cp "$(command -v bun)" target/ask/cue-question.exe || exit 1
export CUE_DATA=1 CUE_ASIDE=-9000 CUE_GAIN=100 CUE_QUIT=170 LIMIT=180 WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS="--remote-debugging-port=9377 --remote-debugging-address=127.0.0.1"
scripts/run.sh --app "$(cygpath -w "$PWD/target/ask/cue-question.exe")" > target/likely.log 2>&1 &
timeout 200 bun checks/likely.ts; result=$?; wait
exit $result
