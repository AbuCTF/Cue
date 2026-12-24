#!/bin/sh
# Makes target/Cue-<version>.zip for a GitHub release: Cue.exe, the loader, the speech model and every license. Needs scripts/release.sh before it.
# Never anything from data/.
cd "$(dirname "$0")/.." || exit 1
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
out=target/pack/Cue
rm -rf target/pack && mkdir -p $out/models/speech $out/licences || exit 1
cp Cue.exe WebView2Loader.dll $out/ && cp README.md LICENSE $out/ && cp licences/* $out/licences/ && cp ui/fonts/OFL*.txt $out/licences/ || exit 1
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
