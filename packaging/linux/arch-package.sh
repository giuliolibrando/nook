#!/usr/bin/env bash
# Makes the Arch package from the .deb: arch-package.sh Nook_1.2.3_amd64.deb OUTPUT_DIR
# Needs makepkg, pacman-conf, fakeroot and bsdtar, and cannot run as root.
set -euo pipefail

deb=$(realpath "$1")
mkdir -p "$2"
out=$(realpath "$2")
here=$(dirname "$(realpath "$0")")
version=$(dpkg-deb --field "$deb" Version)
# Arch does not allow a hyphen: 1.2.0-beta.1 becomes 1.2.0beta.1, which is older than 1.2.0.
version=${version//-/}

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
sum=$(sha256sum "$deb" | cut -d ' ' -f 1)
sed "s/@VERSION@/$version/; s/@SOURCE@/nook.deb/; s/@SHA256@/$sum/" "$here/PKGBUILD" >"$work/PKGBUILD"
cp "$deb" "$work/nook.deb"
cd "$work"
# The dependencies are packages of Arch, which this system may not have.
CARCH=x86_64 PKGDEST="$out" PKGEXT=.pkg.tar.zst makepkg --nodeps
