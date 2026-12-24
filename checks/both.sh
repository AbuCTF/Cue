#!/bin/sh
# Checks "Both are right" in the real app, off every monitor, with checks/setup.ts. Uses data/test, never the real data. Hears nothing: it points Cue at this script's own shell.
#   1. the button keeps both facts, and Start works   2. after a restart and a new comparison the question stays away
#   3. without the note that both are right it comes back, so it was the note that kept it away and not the model
cd "$(dirname "$0")/.." || exit 1
mkdir -p target data/test
export CUE_ASIDE=-9000 CUE_DATA=1 LIMIT=75 WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS="--remote-debugging-port=9377 --remote-debugging-address=127.0.0.1"
quiet=$(cat /proc/$$/winpid) failed=0
part() { # its name, and when Cue closes by itself
  CUE_QUIT=$2 scripts/run.sh --app "$quiet" > "target/both-$1.log" 2>&1 &
  echo "== $1"; timeout $(($2 - 2)) bun checks/setup.ts "$1" || { failed=1; echo "FAILED: $1"; tail -3 "target/both-$1.log" | cut -c1-300; }; wait
}
trap 'rm -f data/test/both.json data/test/uncompared' EXIT # or checks/setup.sh wouldn't be asked any more
rm -f data/test/both.json data/test/uncompared data/test/facts.json
part both 70
if [ $failed = 0 ]; then
  : > data/test/uncompared; part again 45
  rm -f data/test/both.json; : > data/test/uncompared; part asks 45
fi
[ $failed = 0 ] && echo "RESULT: PASS" || { echo "RESULT: FAILED"; exit 1; }
