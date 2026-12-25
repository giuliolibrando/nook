#!/usr/bin/env bash
# Makes the signed package repositories for apt, dnf and pacman:
#   build-repositories.sh PACKAGES_DIR OUTPUT_DIR BASE_URL
# PACKAGES_DIR has one .deb, one .rpm and one .pkg.tar.zst. The key that signs is the only
# secret key of the GnuPG keyring.
set -euo pipefail

packages=$(realpath "$1")
mkdir -p "$2"
out=$(realpath "$2")
url=${3%/}
key=$(gpg --batch --list-secret-keys --with-colons | awk -F: '$1 == "fpr" { print $10; exit }')
if [ -z "$key" ]; then
  echo "There is no key to sign with" >&2
  exit 1
fi
# The packages carry the key too, and would refuse a repository signed with another one.
known=$(gpg --batch --show-keys --with-colons "$(dirname "$0")/nook.asc" | awk -F: '$1 == "fpr" { print $10; exit }')
if [ "$key" != "$known" ]; then
  echo "The key is not the one of packaging/linux/nook.asc" >&2
  exit 1
fi
sign() { gpg --batch --yes --local-user "$key" "$@"; }

gpg --batch --armor --export "$key" >"$out/nook.asc"

# apt
apt=$out/apt
binary=dists/stable/main/binary-amd64
mkdir -p "$apt/pool/main/n/nook" "$apt/$binary"
cp "$packages"/*.deb "$apt/pool/main/n/nook/"
(
  cd "$apt"
  apt-ftparchive --arch amd64 packages pool >"$binary/Packages"
  gzip --keep --best "$binary/Packages"
  release=$(mktemp)
  apt-ftparchive \
    -o APT::FTPArchive::Release::Origin=Nook \
    -o APT::FTPArchive::Release::Label=Nook \
    -o APT::FTPArchive::Release::Suite=stable \
    -o APT::FTPArchive::Release::Codename=stable \
    -o APT::FTPArchive::Release::Architectures=amd64 \
    -o APT::FTPArchive::Release::Components=main \
    release dists/stable >"$release"
  install -m 644 "$release" dists/stable/Release
  rm "$release"
  sign --clearsign --output dists/stable/InRelease dists/stable/Release
  sign --armor --detach-sign --output dists/stable/Release.gpg dists/stable/Release
)
cat >"$out/nook.sources" <<EOF
Types: deb
URIs: $url/apt
Suites: stable
Components: main
Architectures: amd64
Signed-By: /etc/apt/keyrings/nook.asc
EOF

# dnf
mkdir -p "$out/rpm"
cp "$packages"/*.rpm "$out/rpm/"
rpmsign --define "_gpg_name $key" --addsign "$out"/rpm/*.rpm
createrepo_c --quiet "$out/rpm"
sign --armor --detach-sign --output "$out/rpm/repodata/repomd.xml.asc" "$out/rpm/repodata/repomd.xml"
cat >"$out/nook.repo" <<EOF
[nook]
name=Nook
baseurl=$url/rpm
enabled=1
gpgcheck=1
repo_gpgcheck=1
gpgkey=$url/nook.asc
EOF

# pacman
arch=$out/arch/x86_64
mkdir -p "$arch"
cp "$packages"/*.pkg.tar.zst "$arch/"
for package in "$arch"/*.pkg.tar.zst; do
  sign --detach-sign --output "$package.sig" "$package"
done
repo-add --quiet --sign --key "$key" "$arch/nook.db.tar.gz" "$arch"/*.pkg.tar.zst

cat >"$out/index.html" <<EOF
<!doctype html><meta charset="utf-8"><title>Nook packages</title>
<p>Package repositories of <a href="https://github.com/giuliolibrando/nook#installation">Nook</a>.</p>
EOF
