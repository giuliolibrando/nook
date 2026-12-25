#!/usr/bin/env bash
# Writes the two files of the AUR package: make.sh VERSION Nook_VERSION_amd64.deb OUTPUT_DIR
set -euo pipefail

version=$1
deb=$2
out=$3
if [[ ! "$version" =~ ^[0-9]+(\.[0-9]+)*$ ]]; then
  echo "Not a stable version: $version" >&2
  exit 1
fi
here=$(cd "$(dirname "$0")" && pwd)
sum=$(sha256sum "$deb" | cut -d ' ' -f 1)
file="https://github.com/giuliolibrando/nook/releases/download/v$version/Nook_${version}_amd64.deb"
sed "s|@VERSION@|$version|; s|@SOURCE@|$file|; s|@SHA256@|$sum|" "$here/../PKGBUILD" >"$out/PKGBUILD"

# What `makepkg --printsrcinfo` prints, which wants the tools of Arch.
(
  # shellcheck disable=SC1091
  source "$out/PKGBUILD"
  # shellcheck disable=SC2154
  {
    printf 'pkgbase = %s\n' "$pkgname"
    printf '\t%s\n' "pkgdesc = $pkgdesc" "pkgver = $pkgver" "pkgrel = $pkgrel" "url = $url"
    printf '\tarch = %s\n' "${arch[@]}"
    printf '\tlicense = %s\n' "${license[@]}"
    printf '\tdepends = %s\n' "${depends[@]}"
    printf '\tconflicts = %s\n' "${conflicts[@]}"
    printf '\toptions = %s\n' "${options[@]}"
    printf '\tsource = %s\n' "${source[@]}"
    printf '\tsha256sums = %s\n' "${sha256sums[@]}"
    printf '\npkgname = %s\n' "$pkgname"
  }
) >"$out/.SRCINFO"
