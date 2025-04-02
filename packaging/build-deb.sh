#!/bin/sh
set -eu
umask 022
cd "$(dirname "$0")/.."
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml)
arch=$(dpkg --print-architecture)
cargo build --release --locked --bins
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
chmod 755 "$stage"
mkdir -p "$stage/DEBIAN" dist
install -Ds target/release/cronix "$stage/usr/bin/cronix"
install -Ds target/release/cronix-run "$stage/usr/lib/cronix/cronix-run"
install -Dm644 ui/icons/cronix.png "$stage/usr/share/icons/hicolor/128x128/apps/cronix.png"
install -Dm644 packaging/cronix.desktop "$stage/usr/share/applications/cronix.desktop"
install -Dm644 README.md "$stage/usr/share/doc/cronix/README.md"
cat > "$stage/DEBIAN/control" <<CTRL
Package: cronix
Version: $version
Architecture: $arch
Maintainer: Cronix Developers <cronix@localhost>
Depends: cron, libc6 (>= 2.39), libfontconfig1, libgcc-s1, libxkbcommon-x11-0, libx11-xcb1, libx11-6, libxcursor1, libxi6, libxrandr2, libxinerama1, libxrender1, libwayland-client0, fonts-dejavu-core
Recommends: zenity
Description: Local desktop scheduler for user cron jobs
 Schedule commands and executable scripts and inspect their run history.
 Run cronix --remove-schedules --yes as each user before uninstalling.
CTRL
output="dist/cronix_${version}_${arch}.deb"
dpkg-deb --root-owner-group --build "$stage" "$output.new"
mv "$output.new" "$output"
