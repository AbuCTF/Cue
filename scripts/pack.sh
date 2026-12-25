#!/bin/sh
# Makes target/Cue-<version>.zip for a GitHub release: Cue.exe, the loader, the speech model and every license. Needs scripts/release.sh before it.
# Never anything from data/. Stops if Cue.exe is older than the version, has the test switches in it, wasn't built from this commit, or if a license is missing.
cd "$(dirname "$0")/.." || exit 1
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
out=target/pack/Cue
stop() { echo "NOT PACKED: $1"; exit 1; }
built=$(powershell.exe -NoProfile -Command "(Get-Item Cue.exe).VersionInfo.FileVersion" | tr -d '\r')
[ "$built" = "$version" ] || stop "Cue.exe is ${built:-missing}, but this is $version. Run scripts/release.sh first"
grep -a -q CUE_SHOWN Cue.exe && stop "the test switches are in Cue.exe"
[ "$(cat target/release-commit 2>/dev/null)" = "$(git rev-parse HEAD)" ] || stop "Cue.exe wasn't built from this commit"
[ "$(cat target/check-build/commit 2>/dev/null)" = "$(git rev-parse HEAD)" ] || stop "the screen-share check hasn't had a build of this commit. See scripts/release.sh"
for f in sherpa-onnx-c-api.dll onnxruntime.dll; do scripts/look-inside.sh "models/speech/$f" || stop "$f must not be handed on"; done
rm -rf target/pack && mkdir -p $out/models/speech $out/licences || exit 1
cp Cue.exe WebView2Loader.dll $out/ && cp LICENSE $out/ && cp docs/release.md "$out/Read me first.md" && cp licences/* $out/licences/ && cp ui/fonts/OFL*.txt $out/licences/ || exit 1
cp .tools/rustup/toolchains/stable-x86_64-pc-windows-gnu/share/doc/rust/COPYRIGHT-library.html $out/licences/rust-standard-library.html || stop "the license of Rust's standard library is missing"
cp .tools/mingw/x86_64-w64-mingw32/share/mingw32/COPYING.MinGW-w64-runtime.txt $out/licences/mingw-w64-runtime.txt || stop "the license of the mingw runtime is missing"
for f in sherpa-onnx-parts.txt NOTICE.txt NVIDIA-Open-Model-License.txt onnxruntime-MIT.txt onnxruntime-ThirdPartyNotices.txt sherpa-onnx-Apache-2.0.txt WebView2-SDK.txt; do [ -s "$out/licences/$f" ] || stop "licences/$f is missing"; done
ls $out/licences/OFL*.txt > /dev/null || stop "the license of the typeface is missing"
for f in encoder.int8.onnx decoder.int8.onnx joiner.int8.onnx tokens.txt onnxruntime.dll sherpa-onnx-c-api.dll; do ln "models/speech/$f" $out/models/speech/ || exit 1; done
root=$(pwd -W)
RUSTUP_HOME="$root/.tools/rustup" CARGO_HOME="$root/.tools/cargo" .tools/cargo/bin/cargo.exe metadata --format-version 1 --locked --offline --filter-platform x86_64-pc-windows-gnu > target/pack/meta.json || exit 1
bun -e '
const fs = require("fs"), path = require("path"), m = JSON.parse(fs.readFileSync("target/pack/meta.json", "utf8")), used = new Set(m.resolve.nodes.map((n) => n.id));
const texts = new Map(), list = [];
for (const p of m.packages) {
  if (!used.has(p.id) || p.name === "cue") continue;
  list.push(`${p.name} ${p.version}: ${p.license ?? "see its page"}${p.repository ? ", " + p.repository : ""}`);
  const dir = path.dirname(p.manifest_path);
  for (const f of fs.readdirSync(dir).filter((f) => /^(licen[cs]e|copying|notice|unlicense)/i.test(f) && fs.statSync(path.join(dir, f)).isFile())) {
    const t = fs.readFileSync(path.join(dir, f), "utf8").trim(); texts.set(t, [...(texts.get(t) ?? []), p.name]);
  }
}
fs.writeFileSync("target/pack/Cue/licences/rust-packages.txt", list.sort().join("\n") + "\n" + [...texts].map(([t, who]) => `\n\n==== ${who.join(", ")}\n\n${t}`).join("") + "\n");
console.log(list.length, "packages,", texts.size, "license texts");' || exit 1
rm -f "target/Cue-$version.zip"
(cd target/pack && /c/Windows/System32/tar.exe -a -cf "../Cue-$version.zip" Cue) || exit 1
/c/Windows/System32/tar.exe -tf "target/Cue-$version.zip" | grep -v '/$'
ls -la "target/Cue-$version.zip"; sha256sum "target/Cue-$version.zip" | cut -c1-64; rm -rf target/pack
