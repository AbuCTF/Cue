#!/bin/sh
# Makes target/Cue-<version>.zip for a GitHub release: Cue.exe, the loader, the speech model and every license. Needs scripts/release.sh before it.
# Never anything from data/. Stops if Cue.exe is older than the version, has the test switches in it, wasn't built from this code, isn't byte for byte
# the one that passed checks/capture.sh --open, or if a license is missing. Notes may have been committed since the build, code may not.
cd "$(dirname "$0")/.." || exit 1
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
out=target/pack/Cue
stop() { echo "NOT PACKED: $1"; exit 1; }
built=$(powershell.exe -NoProfile -Command "(Get-Item Cue.exe).VersionInfo.FileVersion" | tr -d '\r')
[ "$built" = "$version" ] || stop "Cue.exe is ${built:-missing}, but this is $version. Run scripts/release.sh first"
grep -a -q CUE_SHOWN Cue.exe && stop "the test switches are in Cue.exe"
code=$(sed -n 's/^code="\(.*\)"$/\1/p' scripts/release.sh)
[ -n "$code" ] || stop "release.sh doesn't say what belongs to the code"
[ -z "$(git status --porcelain -- $code licences LICENSE docs/release.md)" ] || stop "not everything is committed"
same() { [ -n "$1" ] && git diff --quiet "$1" HEAD -- $code; } # the code of that commit and of this one
same "$(sed -n 1p target/release-commit 2>/dev/null)" || stop "Cue.exe wasn't built from this code"
same "$(sed -n 1p target/check-build/commit 2>/dev/null)" || stop "the checks haven't had a build of this code. See scripts/release.sh"
this=$(sha256sum Cue.exe | cut -c1-64) made=$(sed -n 2p target/release-commit) checked=$(sed -n 1p target/checked 2>/dev/null)
echo "Cue.exe to pack:              $this"; echo "Cue.exe from release.sh:      ${made:-none}"; echo "Cue.exe that passed the check: ${checked:-none}"
[ "$this" = "$made" ] || stop "this isn't the Cue.exe that release.sh built"
[ "$this" = "$checked" ] || stop "this Cue.exe hasn't passed the screen-share check, checks/capture.sh --open"
for f in sherpa-onnx-c-api.dll onnxruntime.dll; do scripts/look-inside.sh "models/speech/$f" || stop "$f must not be handed on"; done
rm -rf target/pack && mkdir -p $out/models/speech $out/licences || exit 1
cp Cue.exe WebView2Loader.dll $out/ && cp LICENSE $out/ && sed "1s/(version)/$version/; /^sha256 of the zip/d" docs/release.md > "$out/Read me first.md" && cp licences/* $out/licences/ && cp ui/fonts/OFL*.txt $out/licences/ || exit 1
cp .tools/rustup/toolchains/stable-x86_64-pc-windows-gnu/share/doc/rust/COPYRIGHT-library.html $out/licences/rust-standard-library.html || stop "the license of Rust's standard library is missing"
cp .tools/mingw/x86_64-w64-mingw32/share/mingw32/COPYING.MinGW-w64-runtime.txt $out/licences/mingw-w64-runtime.txt || stop "the license of the mingw runtime is missing"
cp .tools/mingw/x86_64-w64-mingw32/share/mingw32/COPYING.winpthreads.txt $out/licences/mingw-w64-winpthreads.txt || stop "the license of winpthreads is missing"
grep -q "^# Cue $version" "$out/Read me first.md" || stop "docs/release.md has no place for the version"
for f in rust-packages-more.txt sherpa-onnx-parts.txt NOTICE.txt NVIDIA-Open-Model-License.txt onnxruntime-MIT.txt onnxruntime-ThirdPartyNotices.txt sherpa-onnx-Apache-2.0.txt WebView2-SDK.txt; do [ -s "$out/licences/$f" ] || stop "licences/$f is missing"; done
ls $out/licences/OFL*.txt > /dev/null || stop "the license of the typeface is missing"
for f in encoder.int8.onnx decoder.int8.onnx joiner.int8.onnx tokens.txt onnxruntime.dll sherpa-onnx-c-api.dll; do ln "models/speech/$f" $out/models/speech/ || exit 1; done
root=$(pwd -W)
RUSTUP_HOME="$root/.tools/rustup" CARGO_HOME="$root/.tools/cargo" .tools/cargo/bin/cargo.exe metadata --format-version 1 --locked --offline --filter-platform x86_64-pc-windows-gnu > target/pack/meta.json || exit 1
bun -e '
const fs = require("fs"), path = require("path"), m = JSON.parse(fs.readFileSync("target/pack/meta.json", "utf8")), used = new Set(m.resolve.nodes.map((n) => n.id));
const texts = new Map(), list = [], more = fs.readFileSync("licences/rust-packages-more.txt", "utf8").match(/^==== .*/gm).flatMap((l) => l.slice(5).split(", ")), none = [];
for (const p of m.packages) {
  if (!used.has(p.id) || p.name === "cue") continue;
  list.push(`${p.name} ${p.version}: ${p.license ?? "see its page"}${p.repository ? ", " + p.repository : ""}`);
  const dir = path.dirname(p.manifest_path), before = [...texts.values()].flat().length;
  for (const f of fs.readdirSync(dir).filter((f) => /^(licen[cs]e|copying|notice|unlicense)/i.test(f) && fs.statSync(path.join(dir, f)).isFile())) {
    const t = fs.readFileSync(path.join(dir, f), "utf8").trim(); texts.set(t, [...(texts.get(t) ?? []), p.name]);
  }
  if ([...texts.values()].flat().length === before && !more.includes(p.name)) none.push(p.name);
}
if (none.length) { console.log("NOT PACKED: no license text for " + none.join(", ") + ". Add it to licences/rust-packages-more.txt"); process.exit(1); }
fs.writeFileSync("target/pack/Cue/licences/rust-packages.txt", list.sort().join("\n") + "\n" + [...texts].map(([t, who]) => `\n\n==== ${who.join(", ")}\n\n${t}`).join("") + "\n");
console.log(list.length, "packages,", texts.size, "license texts");' || exit 1
rm -f "target/Cue-$version.zip"
(cd target/pack && /c/Windows/System32/tar.exe -a -cf "../Cue-$version.zip" Cue) || exit 1
/c/Windows/System32/tar.exe -tf "target/Cue-$version.zip" | grep -v '/$'
ls -la "target/Cue-$version.zip"; sha256sum "target/Cue-$version.zip" | cut -c1-64; rm -rf target/pack
