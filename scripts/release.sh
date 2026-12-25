#!/bin/sh
# Builds Cue.exe, the one to double-click, next to its models and data. About seven minutes. Only from a committed state.
#   release.sh check   the same code with the test switches let through, into target/check-build, for the screen-share check:
#                      CUE_EXE=target/check-build/cue.exe checks/capture.sh --when-idle --all
#   release.sh         the real one. JOBS=2 if memory is tight. The commit and the sha256 of Cue.exe go into target/release-commit,
#                      for checks/capture.sh --open, which looks at exactly this file, and for pack.sh
cd "$(dirname "$0")/.." || exit 1
code="src ui prompts icons capabilities build.rs tauri.conf.json Cargo.toml Cargo.lock"
[ -z "$(git status --porcelain -- $code)" ] || { echo "Not everything is committed:"; git status --short -- $code; exit 1; }
[ "$1" = check ] || [ -z "$1" ] || { echo "release.sh, or release.sh check"; exit 1; }
scripts/dev.sh build --release --locked -j "${JOBS:-4}" ${1:+--features check} || exit 1
built=target/release/cue.exe
if [ "$1" = check ]; then
  grep -a -q CUE_SHOWN $built || { echo "The test switches aren't in it"; exit 1; }
  mkdir -p target/check-build && cp $built target/release/WebView2Loader.dll target/check-build/ && git rev-parse HEAD > target/check-build/commit && ls -la target/check-build/cue.exe
else
  grep -a -q CUE_SHOWN $built && { echo "The test switches are still in it, so it isn't for anyone"; exit 1; }
  cp target/release/WebView2Loader.dll . && cp $built Cue.exe && { git rev-parse HEAD; sha256sum Cue.exe | cut -c1-64; } > target/release-commit && ls -la Cue.exe && cat target/release-commit
fi
