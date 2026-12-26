#!/bin/bash
# Cue is ended hard in the middle of a call, as in a crash, and started again at once: how long until it is there, and what it offers. Five times.
# Off every monitor, hearing only this script's own shell. Ends only the cue.exe that it started itself, by its number. Three minutes.
cd "$(dirname "$0")/.." || exit 1
tasklist.exe //FI "IMAGENAME eq cue.exe" //NH | grep -qi "^cue.exe" && { echo "NOT RUN: another cue.exe is open"; exit 1; }
rm -rf data/test/calls data/test/screen data/test/size; mkdir -p data/test && cp data/samples/facts.json data/samples/both.json data/test/ || exit 1
export CUE_DATA=1 CUE_ASIDE=-9000 LIMIT=100
now() { date +%s.%N; }
mine() { powershell.exe -NoProfile -Command 'Get-Process cue -ErrorAction SilentlyContinue | % Id' | tr -d '\r'; }
wait_for() { for i in $(seq 900); do grep -q "$1" target/again.log && return 0; sleep 0.1; done; return 1; }
asked() { powershell.exe -NoProfile -ExecutionPolicy Bypass -File checks/asleep.ps1 | tr -d "\r"; }
bad=0; before=$(asked); echo "before: this PC is asked to stay awake: $before (0 nothing, 1 the PC, 2 the screen, 3 both)"
CUE_START=1 scripts/run.sh --app "$(cat /proc/$$/winpid)" > target/again.log 2>&1 &
for n in 1 2 3 4 5; do
  wait_for " ready" || { echo "FAIL $n: no call within 90 s"; bad=1; break; }
  sleep 3; p=$(mine); [ "$(echo "$p" | wc -w)" = 1 ] || { echo "FAIL $n: which one is it? $p"; bad=1; break; }
  during=$(asked)
  powershell.exe -NoProfile -Command "Stop-Process -Id $p -Force"; from=$(now); wait 2>/dev/null
  # Once is enough, and it takes a second: Windows has to end the request of a program that is gone.
  if [ $n = 1 ]; then
    after=$(asked); echo "1: asked to stay awake during the call: $during, right after the hard end: $after"
    [ "$before" = 3 ] && echo "LOOK: another program asks for both, so this proves nothing about Cue"
    [ "$during" = 3 ] && [ "$after" = "$before" ] || { echo "FAIL 1: expected 3 and then $before"; bad=1; }
  fi
  : > target/again.log
  # The last one only looks at what is offered.
  if [ $n = 5 ]; then unset CUE_START; else export CUE_START=1; fi
  CUE_QUIT=60 scripts/run.sh --app "$(cat /proc/$$/winpid)" > target/again.log 2>&1 &
  wait_for '"state":"files"\|trying again\|can.t open'; wait_for '"state":"files"' && t=$(echo "$(now) - $from" | bc 2>/dev/null || perl -e "printf '%.1f', $(now) - $from") || { echo "FAIL $n: no panel within 90 s"; bad=1; break; }
  tries=$(grep -c "trying again" target/again.log); offer=$(grep '"state":"files"' target/again.log | head -1 | grep -o '"open":{[^}]*}')
  echo "$n: files screen ${t%?????????} s after the end, $tries tries refused, offers: ${offer:-nothing}"; [ "$tries" = 0 ] || grep "trying again" target/again.log | head -1 | cut -c1-160
done
p=$(mine); [ "$(echo "$p" | wc -w)" = 1 ] && powershell.exe -NoProfile -Command "Stop-Process -Id $p -Force"; wait 2>/dev/null
echo "calls left: $(ls data/test/calls 2>/dev/null | wc -l)"; [ $bad = 0 ] && echo "RESULT: all five came back" || { echo "RESULT: FAILED"; exit 1; }
