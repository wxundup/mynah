#!/bin/bash
# Builds Mynah and fills dist/Mynah. The big files are hard links, so they take no extra space on this drive.
set -e
cd "$(dirname "$0")/.."
cargo build --release
mkdir -p dist/Mynah/models dist/Mynah/runtime
cp target/release/mynah.exe target/release/mynah-cli.exe README.md THIRD-PARTY.md dist/Mynah/
mkdir -p dist/Mynah/licenses && cp assets/*OFL.txt assets/*MIT.txt dist/Mynah/licenses/ && cp vendor/tensorrt/LICENSE dist/Mynah/licenses/TensorRT-headers.txt
for d in models runtime; do for f in $d/*; do ln -f "$f" "dist/Mynah/$f"; done; done
du -sh dist/Mynah
