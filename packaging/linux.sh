#!/bin/sh
# Builds Vela for Linux: an AppImage for any system and a .deb for Debian and
# Ubuntu, both in target/packages. Use an old Ubuntu (22.04), because programs
# do not run on systems older than the one that built them. Needs Rust, cmake,
# python3, pkg-config, libasound2-dev, libssl-dev, libgl-dev and file.
set -eu
cd "$(dirname "$0")/.."
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
target=${CARGO_TARGET_DIR:-target}
work=$target/linux out=$target/packages
mkdir -p "$work" "$out"
cargo build --release --locked
[ -f "$work/libprojectM-4.so" ] || sh packaging/milkdrop.sh "$work/milk" "$work/libprojectM-4.so"

# The same files for both, under the folder named.
fill() {
    rm -rf "$1"
    install -Dm755 "$target/release/vela" "$1/usr/lib/vela/vela"
    install -Dm644 "$work/libprojectM-4.so" "$1/usr/lib/vela/libprojectM-4.so"
    install -Dm644 packaging/vela.desktop "$1/usr/share/applications/vela.desktop"
    install -Dm644 assets/icon/vela.png "$1/usr/share/icons/hicolor/256x256/apps/vela.png"
    install -Dm644 LICENSE "$1/usr/share/doc/vela/copyright"
    install -m644 docs/libraries.txt vendor/projectM-LICENSE.txt vendor/projectM-NOTICES.txt "$1/usr/share/doc/vela/"
    mkdir -p "$1/usr/bin"
    ln -s ../lib/vela/vela "$1/usr/bin/vela"
}

fill "$work/deb"
mkdir "$work/deb/DEBIAN"
cat > "$work/deb/DEBIAN/control" <<END
Package: vela
Version: $version
Architecture: amd64
Maintainer: Confetti3 <72887014+Confetti3@users.noreply.github.com>
Installed-Size: $(du -sk "$work/deb/usr" | cut -f1)
Depends: libc6 (>= 2.35), libasound2t64 | libasound2, libssl3t64 | libssl3, libgl1, libegl1, libxkbcommon0, libxkbcommon-x11-0, libxcursor1, libxi6, libxrandr2, libwayland-client0, libwayland-egl1
Recommends: yt-dlp, xdg-utils, xdg-desktop-portal, fonts-dejavu-core
Suggests: fonts-noto-cjk
Section: sound
Priority: optional
Homepage: https://velakelpie.com
Description: Music player for your own files and YouTube
 Vela plays the music in your folders and songs from YouTube, with playlists,
 lyrics, MilkDrop visuals and a pixel-art sea.
END
dpkg-deb --root-owner-group --build "$work/deb" "$out/Vela-linux.deb"

fill "$work/AppDir"
ln -s usr/bin/vela "$work/AppDir/AppRun"
cp packaging/vela.desktop assets/icon/vela.png "$work/AppDir/"
tool=$work/appimagetool
if [ ! -f "$tool" ]; then
    curl -fsSL -o "$tool" https://github.com/AppImage/appimagetool/releases/download/continuous/appimagetool-x86_64.AppImage
    chmod +x "$tool"
fi
ARCH=x86_64 "$tool" --appimage-extract-and-run --no-appstream "$work/AppDir" "$out/Vela-linux.AppImage"
ls -l "$out"
