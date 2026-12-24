#!/bin/sh
# A mock meeting: a model plays the other side and speaks, the real Cue listens and answers, and each turn is timed and marked. See meeting.ts.
#   checks/meeting.sh          about four minutes, 12 turns
#   checks/meeting.sh short    about one minute, 4 turns
#   checks/meeting.sh long again   the words of the last long meeting once more (also: short again)
#   checks/meeting.sh --live   for a person: a normal Cue on the screen, the other side heard at normal volume. Answer aloud or just watch.
#   checks/meeting.sh remark <name>...   mark saved meetings again, for example: remark long brackenfold-long
#   checks/meeting.sh --window   the same for "Mock meeting.cmd": a window that stays open until a key is pressed.
# Without --live: off every monitor, at 1% volume, with target/debug/cue.exe. With it: the tested version in target/live.
# Always: Cue hears only the player, with data/test. It takes the turn itself and gives it back.
# CUE_SET=brackenfold or another set in checks/questions, CUE_EXE=target/.../cue.exe, CUE_SPEED, CUE_VOICES and CUE_NOISE: see meeting.ts.
# CUE_LIVE_TEST=1 checks/meeting.sh --live tries the live way quietly and off the screen.
cd "$(dirname "$0")/.." || exit 1
if [ "$1" = remark ]; then # saved meetings marked again, see mark.ts. No turn: nothing of the app runs
  shift
  DEEPINFRA_API_KEY=$(MSYS_NO_PATHCONV=1 wsl.exe -- sh -c 'cat ~/.secrets/deepinfra.env' | tr -d '\r' | sed -n 's/^\(export \)\{0,1\}[A-Za-z_]*=//p' | tail -1 | tr -d "\"'")
  [ -n "$DEEPINFRA_API_KEY" ] || { echo "No key found" >&2; exit 1; }
  export DEEPINFRA_API_KEY
  exec timeout -s KILL 300 bun checks/mark.ts "$@"
fi
if [ "$1" = --window ]; then
  trap : INT # Ctrl C ends the meeting, not this window
  sh checks/meeting.sh --live
  [ $? = 3 ] || { echo; echo "Press any key to close."; }
  read -n 1 -s -r
  exit
fi
live=; [ "$1" = --live ] && live=1
# A Cue that isn't one of ours in target/ is the person's own. It can't run beside the meeting's.
own_cue() {
  powershell.exe -NoProfile -Command "@(Get-Process cue -ErrorAction SilentlyContinue | Where-Object { \$_.Path -notlike '$(cygpath -w "$PWD/target")\\*' }).Count" | tr -d '\r'
}
[ -n "$live" ] && [ "$(own_cue)" != 0 ] && { echo "Please quit Cue first"; exit 3; }
free=$(powershell.exe -NoProfile -Command "[int]((Get-CimInstance Win32_OperatingSystem).FreePhysicalMemory/1024)" | tr -d '\r')
[ "${free:-0}" -ge 2048 ] || { echo "Not enough free memory: ${free:-?} MB, and 2048 MB are needed. Close something and start it again."; exit 1; }
from=target/debug
[ -n "$live" ] && from=target/live
[ -n "$CUE_EXE" ] && from=$(dirname "$CUE_EXE")
case $from in target/*) ;; *) echo "CUE_EXE has to be inside target/"; exit 1 ;; esac
[ -f "$from/cue.exe" ] || { echo "There is no $from/cue.exe yet."; exit 1; }
[ -n "$live" ] && echo "Mock meeting with Cue $(tr -d '\r\n' < "$from/version" 2>/dev/null)"

# CUE_WHO is the name to hold the turn under. A turn that the caller holds already is left with them.
who=${CUE_WHO:-meeting}
mkdir -p target/meeting && rm -f target/meeting/pids target/meeting/held
powershell.exe -NoProfile -ExecutionPolicy Bypass -File checks/after.ps1 -shell "$(cat /proc/$$/winpid)" -who "$who"
# Ends what meeting.ts started, if it was stopped before it could: the two programs it wrote down, and only if they are still those.
tidy() {
  [ -s target/meeting/pids ] && read -r cue player < target/meeting/pids && powershell.exe -NoProfile -Command "Get-CimInstance Win32_Process -Filter 'ProcessId=$cue or ProcessId=$player' | Where-Object { \$_.ExecutablePath -eq '$(cygpath -w "$PWD/target/meeting/cue.exe")' -or \$_.CommandLine -like '*checks?speak.ps1*' } | ForEach-Object { Stop-Process -Id \$_.ProcessId -Force }"
  rm -f target/meeting/pids
  [ -f target/meeting/held ] && scripts/turn.sh give "$who" > /dev/null
  rm -f target/meeting/held
}
trap tidy EXIT
trap 'exit 130' INT TERM HUP
# A person goes first: the next free turn is theirs, and they wait for it, however long one of ours takes.
[ -n "$live" ] && scripts/turn.sh next "$who" > /dev/null
[ -d target/turn ] && [ "$(cut -d: -f1 target/turn/who 2>/dev/null)" != "$who" ] && echo "One of our builds or checks is running. The meeting starts when it has finished."
for try in 1 2 3 4; do
  scripts/turn.sh take "$who" "mock meeting" > target/meeting/turn && break
  [ -n "$live" ] || break
  scripts/turn.sh next "$who" > /dev/null
done
took=$(tail -1 target/meeting/turn)
case $took in
  "still taken"*) echo "Not started: it is still busy. Try again later."; exit 1 ;;
  *"has it already") ;;
  *) echo "$took" > target/meeting/held ;;
esac
if [ -n "$live" ]; then
  [ "$(own_cue)" != 0 ] && { echo "Please quit Cue first"; exit 3; }
  echo "Getting ready..."
fi
tasklist.exe //FI "IMAGENAME eq cue.exe" //NH | grep -qi "^cue.exe" && { echo "NOT RUN: another cue.exe is open"; exit 1; }
# A copy, so that building can go on meanwhile.
cp "$from/cue.exe" "$from/WebView2Loader.dll" target/meeting/ || exit 1
# The key, the way scripts/run.sh reads it: from the file into this one run. It is never printed or saved.
DEEPINFRA_API_KEY=$(MSYS_NO_PATHCONV=1 wsl.exe -- sh -c 'cat ~/.secrets/deepinfra.env' | tr -d '\r' | sed -n 's/^\(export \)\{0,1\}[A-Za-z_]*=//p' | tail -1 | tr -d "\"'")
[ -n "$DEEPINFRA_API_KEY" ] || { echo "No key found. Start it again." >&2; exit 1; }
export DEEPINFRA_API_KEY
# The facts are read afresh each time, because setup.sh and both.sh clear data/test.
mkdir -p data/test && rm -f data/test/facts.json data/test/both.json data/test/uncompared
# A set with "files" in its meeting.json brings its own documents. With "pick" too, they disagree somewhere, and resolve.ts answers that.
script=checks/questions/${CUE_SET:-larkfield}.meeting.json
docs=$([ -f "$script" ] && bun -e 'console.log((JSON.parse(require("fs").readFileSync(process.argv[1],"utf8")).files??[]).join(" "))' "$script")
[ -n "$docs" ] || case ${CUE_SET:-larkfield} in larkfield) docs="samples/larkfield/deck.md samples/larkfield/security-and-support.md" ;; *) docs=checks/questions/$CUE_SET.md; [ -f "$docs" ] || { echo "no such set"; exit 1; } ;; esac
read_from=$(date +%s)
CUE_DATA=1 timeout -s KILL 300 target/meeting/cue.exe facts $docs > target/meeting/facts.log 2>&1 || { cat target/meeting/facts.log; exit 1; }
if [ -f "$script" ] && grep -q '"pick"' "$script"; then
  echo "Reading and comparing took $(($(date +%s) - read_from)) s" >> target/meeting/facts.log
  bun checks/resolve.ts "$CUE_SET" >> target/meeting/facts.log 2>&1 || { cat target/meeting/facts.log; exit 1; }
fi
[ -n "$live" ] || cat target/meeting/facts.log
if [ -n "$live" ]; then
  echo "A mock buyer talks through your speakers. Answer aloud or just watch Cue: the next turn comes 8 s after each."
  echo "To end it early: Ctrl C, Quit in Cue's menu, or close this window."
  echo
fi
# --foreground, so that Ctrl C reaches it.
timeout --foreground -s KILL 540 bun checks/meeting.ts "${1:-long}" $2
