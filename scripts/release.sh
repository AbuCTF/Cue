#!/bin/sh
# Builds Cue.exe, the one to double-click, next to its models and data.
cd "$(dirname "$0")/.." || exit 1
scripts/dev.sh build --release || exit 1
cp target/release/WebView2Loader.dll . && cp target/release/cue.exe Cue.exe && ls -la Cue.exe
