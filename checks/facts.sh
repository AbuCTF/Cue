#!/bin/sh
# The facts of a file, in the real app, off every monitor: 400 made-up ones. No call and no sound. The key is made up too, so nothing but a refused request leaves the PC.
cd "$(dirname "$0")/.." || exit 1
tasklist.exe //FI "IMAGENAME eq cue.exe" //NH | grep -qi "^cue.exe" && { echo "NOT RUN: another cue.exe is open"; exit 1; }
mkdir -p target data/test; made="data/test/facts.json data/test/both.json data/test/uncompared data/test/missing.json"
trap 'rm -f $made' EXIT; rm -f $made
bun -e 'const f = Array.from({ length: 400 }, (_, i) => ({ id: `r${i}`, says: `Region ${i + 1} had ${(1000 + i * 37).toLocaleString("en-US")} customers at the end of 2025, a made-up number.`, quote: `r${i}`, file: "regions.pdf", place: `page ${1 + (i >> 3)}` })); f.push({ id: "one", says: "The Crème plan costs $185,000 a year.", quote: "one", file: "small.md", place: "" }); await Bun.write("data/test/facts.json", JSON.stringify(f)); await Bun.write("data/test/both.json", "[]")'
CUE_ASIDE=-9000 CUE_DATA=1 CUE_QUIT=40 DEEPINFRA_API_KEY=made-up WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS="--remote-debugging-port=9377 --remote-debugging-address=127.0.0.1" timeout -s KILL 60 "${CUE_EXE:-target/debug/cue.exe}" --app "$(cat /proc/$$/winpid)" > target/facts.log 2>&1 &
timeout 45 bun checks/facts.ts; result=$?; wait
grep -c '"state":"facts"' target/facts.log | sed 's/^/times in the log: /'; grep -qi "region 1\|Crème" target/facts.log && { echo "FAIL  what is in a file is in the log"; result=1; }
exit $result
