#!/bin/sh
# An hour with Cue, by itself. See hour.ts.
#   checks/hour.sh target/.../cue.exe [minutes]    60 minutes without one. It holds the turn all that time, and yields to a waiting meeting.
# Off every monitor, at 1% volume, Cue hears only the player, data/test with the sample company. Results in target/hour/.
cd "$(dirname "$0")/.." || exit 1
exe=${1:?"which cue.exe, inside target/"} minutes=${2:-60} who=${CUE_WHO:-Cue-Tester-1}
case $exe in target/*) ;; *) echo "the cue.exe has to be inside target/"; exit 1 ;; esac
free=$(powershell.exe -NoProfile -Command "[int]((Get-CimInstance Win32_OperatingSystem).FreePhysicalMemory/1024)" | tr -d '\r')
[ "${free:-0}" -ge 2048 ] || { echo "NOT RUN: ${free:-?} MB free, 2048 MB are needed"; exit 1; }
scripts/turn.sh take "$who" "the $minutes minute run" | grep -q "still taken" && { echo "NOT RUN: the turn is taken"; exit 1; }
trap 'scripts/turn.sh give "$who" > /dev/null' EXIT
tasklist.exe //FI "IMAGENAME eq cue.exe" //NH | grep -qi "^cue.exe" && { echo "NOT RUN: another cue.exe is open"; exit 1; }
rm -rf target/hour && mkdir -p target/hour data/test || exit 1
cp "$exe" "$(dirname "$exe")/WebView2Loader.dll" target/hour/ || exit 1
[ -f data/samples/facts.json ] || { echo "NOT RUN: data/samples/facts.json is missing"; exit 1; }
rm -f data/test/uncompared && cp data/samples/facts.json data/samples/both.json data/test/ || exit 1
DEEPINFRA_API_KEY=$(MSYS_NO_PATHCONV=1 wsl.exe -- sh -c 'cat ~/.secrets/deepinfra.env' | tr -d '\r' | sed -n 's/^\(export \)\{0,1\}[A-Za-z_]*=//p' | tail -1 | tr -d "\"'")
[ -n "$DEEPINFRA_API_KEY" ] || { echo "No key found" >&2; exit 1; }
export DEEPINFRA_API_KEY
timeout --foreground -s KILL $((minutes * 60 + 480)) bun checks/hour.ts "$minutes"
