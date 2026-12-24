#!/bin/sh
# Three spoken questions while the PC is busy. Off every monitor, at 1% volume, hearing only the player. Every one should be answered.
# The load and the recording start once Cue is listening and its speech model is loaded, because a busy PC can take long for both.
cd "$(dirname "$0")/.." || exit 1
bun checks/quiet.ts target/quiet3.wav checks/clips/03-runway.wav checks/clips/07-outage.wav checks/clips/16-none.wav || exit 1
rm -f target/go target/player.txt target/busy.log

# Seconds. Cue may try for 30 to open its windows, and then loads the model (4 to 18 measured, more on a busy PC).
ready=70 # from the start of the app until it must be listening and loaded
# CUE_QUIT counts from when the windows are made, LIMIT from the start of the app. Both leave room after a slow start
# for the 30 s recording and its last answer: 70 + 30 + 10 is under 115, and 115 after 30 s of opening is under 155.
quit=115 limit=155

powershell.exe -NoProfile -ExecutionPolicy Bypass -File checks/play.ps1 "$(pwd -W)/target/quiet3.wav" "$(pwd -W)/target/player.txt" "$(pwd -W)/target/go" $((ready + 10)) & player=$!
for i in $(seq 50); do [ -s target/player.txt ] && break; sleep 0.2; done
[ -s target/player.txt ] || { echo "NOT RUN: the player didn't start"; kill $player 2>/dev/null; exit 1; }
CUE_HEARD=1 CUE_QUIT=$quit CUE_GAIN=100 CUE_START=1 CUE_ASIDE=-9000 LIMIT=$limit scripts/run.sh --app "$(tr -d '\r\n ' < target/player.txt)" > target/busy.log 2>&1 & app=$!

there() { grep -q "sound: listening" target/busy.log 2>/dev/null && grep -qE "^ *[0-9.]+ +ready" target/busy.log; }
end=$(($(date +%s) + ready))
until there; do
	if [ "$(date +%s)" -ge $end ] || ! kill -0 $app 2>/dev/null; then
		echo "NOT RUN: Cue never got to listening with its model loaded (waited up to $ready s). Nothing was played."
		# ALRM, so that timeout hard-kills Cue. A plain kill is passed on to it, and then the next Cue can't open for a while.
		kill -ALRM $app 2>/dev/null; kill $player 2>/dev/null; wait
		cut -c1-200 target/busy.log
		exit 1
	fi
	sleep 0.2
done
for i in 1 2 3 4 5 6 7 8 9 10 11 12; do timeout 40 sh -c 'while :; do :; done' & done
touch target/go; wait
cut -c1-200 target/busy.log
