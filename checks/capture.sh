#!/bin/sh
# The screen-share check, capture.py, with the Python and packages in .tools/uv. Example: checks/capture.sh --when-idle
cd "$(dirname "$0")/.." || exit 1
DEEPINFRA_API_KEY=$(MSYS_NO_PATHCONV=1 wsl.exe -- sh -c 'cat ~/.secrets/deepinfra.env' | tr -d '\r' | sed -n 's/^\(export \)\{0,1\}[A-Za-z_]*=//p' | tail -1 | tr -d "\"'")
exe=${CUE_EXE:-target/debug/cue.exe}
case " $* " in *" --open "*) # the control has to be the same code as the Cue.exe that is looked at
  exe=target/check-build/cue.exe; [ -s target/release-commit ] && [ "$(head -1 target/release-commit)" = "$(head -1 target/check-build/commit 2>/dev/null)" ] || { echo "NOT RUN: Cue.exe and target/check-build aren't from the same commit. See scripts/release.sh"; exit 1; } ;;
esac
mkdir -p target/check && cp "$exe" target/check/cue.exe && cp "$(dirname "$exe")/WebView2Loader.dll" target/check/ || exit 1 # a copy, so building can go on meanwhile
sha256sum target/check/cue.exe
root=$(pwd -W)
bun checks/quiet.ts target/quiet.wav checks/clips/03-runway.wav checks/clips/07-outage.wav || exit 1
export CUE_DATA=2 DEEPINFRA_API_KEY PYTHONUTF8=1 UV_OFFLINE=1 UV_PYTHON_PREFERENCE=only-managed UV_PYTHON_INSTALL_DIR="$root/.tools/uv/python" UV_CACHE_DIR="$root/.tools/uv/cache"
exec uv run --no-project --python 3.12 --with numpy --with pillow --with windows-capture --with dxcam python -u checks/capture.py "$@"
