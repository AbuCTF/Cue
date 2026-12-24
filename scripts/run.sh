#!/bin/sh
# For testing. Uses the sample company in data/samples, never the real data. Runs the built app with the DeepInfra key from WSL, for example: scripts/run.sh wav question.wav
# The key goes from the file into this one process. It is never printed or saved. LIMIT is in seconds.
# CUE_EXE runs another copy of Cue, only from inside target/ and with WebView2Loader.dll next to it, for example: CUE_EXE=target/answers/cue.exe
cd "$(dirname "$0")/.." || exit 1
exe=$(realpath -e -- "${CUE_EXE:-target/debug/cue.exe}") || exit 1
case $exe in "$(pwd -P)"/target/*.exe) ;; *) echo "CUE_EXE has to be a program inside target/" >&2; exit 1 ;; esac
DEEPINFRA_API_KEY=$(MSYS_NO_PATHCONV=1 wsl.exe -- sh -c 'cat ~/.secrets/deepinfra.env' | tr -d '\r' | sed -n 's/^\(export \)\{0,1\}[A-Za-z_]*=//p' | tail -1 | tr -d "\"'")
[ -n "$DEEPINFRA_API_KEY" ] || { echo "No key found" >&2; exit 1; }
export DEEPINFRA_API_KEY CUE_DATA="${CUE_DATA:-2}"
# KILL, because the usual signal from Git Bash leaves Cue's browser process half dead for about 50 seconds, and until then Cue can't open again (0x800700AA).
exec timeout -s KILL "${LIMIT:-60}" "$exe" "$@"
