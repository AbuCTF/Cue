#!/bin/sh
# A mock meeting: a model plays the other side and speaks, the real Cue listens and answers, and each turn is timed and marked. See meeting.ts.
#   checks/meeting.sh          about four minutes, 12 turns
#   checks/meeting.sh short    about one minute, 4 turns
#   checks/meeting.sh long again   the words of the last long meeting once more (also: short again)
#   checks/meeting.sh --live   for a person: a normal Cue on the screen, the other side heard at normal volume. Answer aloud or just watch.
# Without --live: off every monitor, at 1% volume. Always: Cue hears only the player, with data/test. It takes the turn itself and gives it back.
# CUE_SET=brackenfold, CUE_EXE=target/.../cue.exe, CUE_SPEED, CUE_VOICES and CUE_NOISE: see meeting.ts.
# CUE_LIVE_TEST=1 checks/meeting.sh --live tries the live way quietly and off the screen.
cd "$(dirname "$0")/.." || exit 1
free=$(powershell.exe -NoProfile -Command "[int]((Get-CimInstance Win32_OperatingSystem).FreePhysicalMemory/1024)" | tr -d '\r')
[ "${free:-0}" -ge 2048 ] || { echo "NOT RUN: only ${free:-?} MB of memory free, 2048 needed"; exit 1; }
# CUE_WHO is the name to hold the turn under. A turn that the caller holds already is left with them.
who=${CUE_WHO:-meeting}
mkdir -p target/meeting && rm -f target/meeting/pids
scripts/turn.sh take "$who" "mock meeting" | tee target/meeting/turn
took=$(tail -1 target/meeting/turn)
case $took in "still taken"*) echo "NOT RUN"; exit 1 ;; esac
# Ends what meeting.ts started, if it was stopped before it could: the two programs it wrote down, and only if they are still those.
tidy() {
  [ -s target/meeting/pids ] && read -r cue player < target/meeting/pids && powershell.exe -NoProfile -Command "Get-CimInstance Win32_Process -Filter 'ProcessId=$cue or ProcessId=$player' | Where-Object { \$_.ExecutablePath -eq '$(cygpath -w "$PWD/target/meeting/cue.exe")' -or \$_.CommandLine -like '*checks?speak.ps1*' } | ForEach-Object { Stop-Process -Id \$_.ProcessId -Force; 'ended ' + \$_.Name }"
  rm -f target/meeting/pids
  case $took in *"has it already") ;; *) scripts/turn.sh give "$who" ;; esac
}
trap tidy EXIT
trap 'exit 130' INT TERM HUP
tasklist.exe //FI "IMAGENAME eq cue.exe" //NH | grep -qi "^cue.exe" && { echo "NOT RUN: another cue.exe is open"; exit 1; }
# A copy, so that building can go on meanwhile.
from=target/debug
[ -n "$CUE_EXE" ] && from=$(dirname "$CUE_EXE")
case $from in target/*) cp "$from/cue.exe" "$from/WebView2Loader.dll" target/meeting/ || exit 1 ;; *) echo "CUE_EXE has to be inside target/"; exit 1 ;; esac
# The key, the way scripts/run.sh reads it: from the file into this one run. It is never printed or saved.
DEEPINFRA_API_KEY=$(MSYS_NO_PATHCONV=1 wsl.exe -- sh -c 'cat ~/.secrets/deepinfra.env' | tr -d '\r' | sed -n 's/^\(export \)\{0,1\}[A-Za-z_]*=//p' | tail -1 | tr -d "\"'")
[ -n "$DEEPINFRA_API_KEY" ] || { echo "No key found" >&2; exit 1; }
export DEEPINFRA_API_KEY
# The facts are read afresh each time, because setup.sh and both.sh clear data/test.
mkdir -p data/test && rm -f data/test/facts.json data/test/both.json data/test/uncompared
case ${CUE_SET:-larkfield} in larkfield) docs="samples/larkfield/deck.md samples/larkfield/security-and-support.md" ;; brackenfold) docs=checks/questions/brackenfold.md ;; *) echo "no such set"; exit 1 ;; esac
CUE_DATA=1 timeout -s KILL 120 target/meeting/cue.exe facts $docs || exit 1
[ "$1" = --live ] && echo "A mock buyer talks through your speakers. Answer aloud or just watch Cue: the next turn comes 8 s after each. Ctrl C ends it."
# --foreground, so that Ctrl C reaches it.
timeout --foreground -s KILL 540 bun checks/meeting.ts "${1:-long}" $2
