#!/bin/sh
# The screen-share check on this PC's real screens, one part for each time it is started, each under ten minutes. Run it again and again until it says that all parts have a result.
# It shows a pale box with a line under it. Tell the person at the PC first. A part starts only if nobody has touched the PC for 15 minutes, and ends at the first key or mouse move.
#   checks/share.sh          the next part that has no result yet
#   checks/share.sh notes    this part, also if it has one
#   checks/share.sh dry      everything off every monitor, without capturing: whether script and sizes work. Needs the turn. With names (notes second move), only those
#   checks/share.sh new      forgets the results, for another build
# CUE_EXE: the check build to be looked at (default target/check-build/cue.exe). Results: target/share/<part>.txt
cd "$(dirname "$0")/.." || exit 1
export CUE_EXE="${CUE_EXE:-target/check-build/cue.exe}"
parts="answer menu picker notice notes second move"
mkdir -p target/share
case $1 in
  dry) shift; exec timeout 560 sh checks/capture.sh --trial "$@" ;;
  new) rm -f target/share/*.txt; echo "forgotten"; exit 0 ;;
esac
next=$1
[ -n "$next" ] || for p in $parts; do grep -q "^RESULT " "target/share/$p.txt" 2>/dev/null || { next=$p; break; }; done
[ -n "$next" ] || { grep -h "^RESULT " target/share/*.txt; echo "All parts have a result."; exit 0; }
case " $parts " in *" $next "*) ;; *) echo "parts: $parts"; exit 1 ;; esac
idle=$(powershell.exe -NoProfile -ExecutionPolicy Bypass -File scripts/idle.ps1 | tr -d '\r')
[ "$idle" -ge 900 ] || { echo "NOT RUN $next: somebody was at the PC $idle s ago"; exit 1; }
[ "$next" = answer ] && flag= || flag=--$next
echo "part: $next, exe $(sha256sum "$CUE_EXE" | cut -c1-16)"
timeout 570 sh checks/capture.sh --when-idle $flag > "target/share/$next.txt" 2>&1
code=$?
grep "^RESULT \|NOT RUN\|Someone came back" "target/share/$next.txt"
[ $code != 124 ] || echo "NOT RUN $next: cut after ten minutes"
left=; for p in $parts; do grep -q "^RESULT " "target/share/$p.txt" 2>/dev/null || left="$left $p"; done
echo "still without a result:${left:- nothing}"
