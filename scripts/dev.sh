#!/bin/sh
# Runs cargo with the tools in .tools, for example: scripts/dev.sh test
cd "$(dirname "$0")/.." || exit 1
root=$(pwd -W)
export RUSTUP_HOME="$root/.tools/rustup" CARGO_HOME="$root/.tools/cargo"
export PATH="$(pwd)/.tools/cargo/bin:$(pwd)/.tools/mingw/bin:$PATH"
exec cargo "$@"
