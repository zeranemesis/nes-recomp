#!/bin/bash
# Builds what can be given to someone: dist/nes-recomp.zip. Run it with Git Bash.
set -e
cd "$(dirname "$0")"
rm -rf dist; mkdir -p dist/nes-recomp/moteur
# No DLL to install, and no path of this PC in the programs.
export CARGO_ENCODED_RUSTFLAGS="$(printf '%s\x1f%s\x1f%s' '-Ctarget-feature=+crt-static' "--remap-path-prefix=$(cygpath -w "$PWD")=nes-recomp" "--remap-path-prefix=$(cygpath -w ~)=~")"
for t in x86_64 i686; do cargo build --offline --release --bin nes-recomp --target-dir target/livraison --target $t-pc-windows-msvc; done
cp target/livraison/x86_64-pc-windows-msvc/release/nes-recomp.exe dist/nes-recomp/
cp target/livraison/i686-pc-windows-msvc/release/nes-recomp.exe dist/nes-recomp/nes-recomp-32bits.exe
cp LISEZ-MOI.txt LICENSE LICENCES-TIERS.txt dist/nes-recomp/
cp -r Cargo.toml Cargo.lock src examples dist/nes-recomp/moteur/
for f in dist/nes-recomp/*.exe; do
  if grep -qaiE "$(id -un)|VCRUNTIME140" "$f"; then echo "ECHEC: $f contient un nom de session ou demande une DLL"; exit 1; fi
done
(cd dist && /c/Windows/System32/tar.exe -a -cf nes-recomp.zip nes-recomp)
ls -l dist/nes-recomp dist/nes-recomp.zip
