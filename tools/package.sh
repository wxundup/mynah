#!/bin/bash
# Builds Mynah and fills dist/Mynah. Without a runtime folder, Mynah fetches those files itself. The big files are hard links, so they take no extra space on this drive.
set -e
cd "$(dirname "$0")/.."
# Windows' C++ library goes into the program, because not every PC has it. Without the rest, the program would contain
# this PC's folder names, and with them the Windows user name.
home=$(cygpath -w ~); here=$(cygpath -w "$PWD"); s=$'\x1f'
export CARGO_ENCODED_RUSTFLAGS="-Ctarget-feature=+crt-static$s-Clink-arg=/PDBALTPATH:%_PDB%$s--remap-path-prefix=$home\\.cargo=cargo$s--remap-path-prefix=$home\\.rustup=rustup$s--remap-path-prefix=$here=mynah"
cargo build --release
! grep -a -q -i -F "$(basename "$home")\\" target/release/mynah.exe || { echo "The program contains this PC's user folder."; exit 1; }
mkdir -p dist/Mynah/models dist/Mynah/runtime dist/Mynah/licenses
# Windows lets a program that is still open be renamed but not overwritten. The new one takes its place at the next start.
for f in mynah mynah-cli; do rm -f dist/Mynah/$f.old 2>/dev/null || true; [ ! -e dist/Mynah/$f.exe ] || mv -f dist/Mynah/$f.exe dist/Mynah/$f.old; done
cp target/release/mynah.exe target/release/mynah-cli.exe README.md THIRD-PARTY.md dist/Mynah/
rm -f dist/Mynah/licenses/*; cp THIRD-PARTY-LICENSES.txt vendor/tensorrt/NVIDIA-LICENSE.txt dist/Mynah/licenses/; cp vendor/tensorrt/LICENSE dist/Mynah/licenses/TensorRT-headers.txt
for d in models runtime; do for f in $d/*; do [ ! -e "$f" ] || ln -f "$f" "dist/Mynah/$f"; done; done
du -sh dist/Mynah
