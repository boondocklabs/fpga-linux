#!/bin/bash
set -euo pipefail
checkout=$(cd -- "$(dirname -- "$0")/.." && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
export GNUPGHOME="$work/gnupg"
mkdir -m 700 "$GNUPGHOME"
gpg --batch --passphrase '' --quick-gen-key 'FPGA repository test <test@example.invalid>' ed25519 sign 1d
export APT_SIGNING_KEY
APT_SIGNING_KEY=$(gpg --batch --list-secret-keys --with-colons | awk -F: '$1=="fpr" {print $10; exit}')
for arch in armhf arm64 riscv64; do
 family="$work/artifacts/kernel-$arch"
 mkdir -p "$family/sources" "$work/package/DEBIAN"
 printf 'Package: linux-image-test-%s\nVersion: 1.0\nArchitecture: %s\nMaintainer: Test <test@example.invalid>\nDescription: Repository test fixture\n' "$arch" "$arch" > "$work/package/DEBIAN/control"
 dpkg-deb --root-owner-group --build "$work/package" "$family/test_$arch.deb"
 echo fixture > "$family/sources/fixture-source"
 for file in board.toml kernel.config source-commit; do echo fixture > "$family/$file"; done
 (cd "$family" && sha256sum *.deb > PACKAGES.sha256)
done
bash "$checkout/scripts/make-apt-repo.sh" "$work/artifacts" "$work/pages"
gpgv --keyring "$work/pages/archive-keyring.gpg" "$work/pages/dists/trixie/InRelease"
mkdir -p "$work/state/lists/partial" "$work/cache/archives/partial"
echo "deb [arch=armhf,arm64,riscv64 signed-by=$work/pages/archive-keyring.gpg] file:$work/pages trixie main" > "$work/sources.list"
chmod -R a+rX "$work"
apt-get -o APT::Sandbox::User=root -o Dir::Etc::sourcelist="$work/sources.list" -o Dir::Etc::sourceparts=- -o Dir::State="$work/state" -o Dir::Cache="$work/cache" update
(cd "$work/pages" && sha256sum -c SHA256SUMS)
for manifest in "$work/pages/sources/"*/SOURCES.sha256; do
 (cd "$work/pages" && sha256sum -c "$manifest")
done
test "$(find "$work/pages/sources/upstream" -type f | wc -l)" -eq 1
echo 'PASS: signed multiarch repository, APT update, and source checksums'
