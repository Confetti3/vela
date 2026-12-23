#!/bin/sh
# Builds Vela.app for Apple and Intel Macs and puts it in a disk image in
# target/packages. Needs Xcode's command line tools, cmake, and Rust with
# rustup target add aarch64-apple-darwin x86_64-apple-darwin
#
# Set SIGN_AS to a "Developer ID Application" certificate to sign it for other
# people's Macs. Without one it is signed for nobody, and macOS asks them to
# allow Vela in System Settings the first time.
set -eu
cd "$(dirname "$0")/.."
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
target=${CARGO_TARGET_DIR:-target}
work=$target/mac out=$target/packages app=$target/mac/disk/Vela.app
export MACOSX_DEPLOYMENT_TARGET=11.0
mkdir -p "$work" "$out"
# Without this the program names the folders of whoever built it.
export RUSTFLAGS="--remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=cargo --remap-path-prefix=$PWD=vela"
for chip in aarch64 x86_64; do
    cargo build --release --locked --target "$chip-apple-darwin"
done
[ -f "$work/libprojectM-4.dylib" ] || ARCHS="arm64;x86_64" sh packaging/milkdrop.sh "$work/milk" "$work/libprojectM-4.dylib"

rm -rf "$work/disk"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
lipo -create -output "$app/Contents/MacOS/vela" "$target"/*-apple-darwin/release/vela
cp "$work/libprojectM-4.dylib" "$app/Contents/MacOS/"
cp assets/icon/vela.icns LICENSE docs/libraries.txt vendor/projectM-LICENSE.txt vendor/projectM-NOTICES.txt "$app/Contents/Resources/"
sed "s/VERSION/$version/" packaging/Info.plist > "$app/Contents/Info.plist"
sign() { codesign --force --options runtime --sign "${SIGN_AS:--}" "$@"; }
sign "$app/Contents/MacOS/libprojectM-4.dylib"
sign --entitlements packaging/mac.entitlements "$app"
codesign --verify --deep --strict "$app"

ln -s /Applications "$work/disk/Applications"
hdiutil create -volname Vela -srcfolder "$work/disk" -format UDZO -ov "$out/Vela-mac.dmg"
ls -l "$out"
