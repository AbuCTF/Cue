#!/bin/sh
# Is every window of Cue, and of the browser part, hidden from capture at every moment? Asks Windows nearly without a pause. What a share really shows, only capture.sh knows.
#   hidden.sh              first with privacy off, which it has to find, then 20 starts. Two minutes. Off every monitor, without a key, a call or sound
#   hidden.sh menu place   beside checks/menu.sh, then beside checks/place.sh: the changes during a call
cd "$(dirname "$0")/.." || exit 1
export CUE_EXE="${CUE_EXE:-target/debug/cue.exe}"; stop=target/hidden-stop; log=target/hidden.log; failed=0
tasklist.exe //FI "IMAGENAME eq cue.exe" //NH | grep -qi "^cue.exe" && { echo "NOT RUN: another cue.exe is open"; exit 1; }
film() { rm -f $stop; timeout 600 bun checks/hidden.ts 590 $stop > $log 2>&1 & f=$!; }
end() { : > $stop; wait $f; rm -f $stop; }
starts() { for i in $(seq "$1"); do env -u DEEPINFRA_API_KEY CUE_ASIDE=-9000 CUE_DATA=2 CUE_QUIT=2 timeout -s KILL 30 "$CUE_EXE" > /dev/null 2>&1; done; }
if [ $# = 0 ]; then
  export CUE_SHOWN=1; film; starts 1; end; unset CUE_SHOWN
  grep -q "NOT HIDDEN 0" $log && { echo "FAIL  with privacy off it finds nothing, so it proves nothing"; exit 1; }; echo "ok    with privacy off it finds the open windows"
  film; starts 20; end; cut -c1-400 $log; grep -q "^FILM: 20 times Cue with a window, of 20 starts.*NOT HIDDEN 0" $log || failed=1
fi
for c in "$@"; do echo "== beside $c"; film; sh "checks/$c.sh" | tail -1 || failed=1; end; cut -c1-400 $log; grep -q "^FILM: [1-9].*NOT HIDDEN 0" $log || failed=1; done
[ $failed = 0 ] && echo "RESULT: PASS" || { echo "RESULT: FAILED"; exit 1; }
