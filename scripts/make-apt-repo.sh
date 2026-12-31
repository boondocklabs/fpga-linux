#!/usr/bin/env bash
set -euo pipefail
if [[ $# != 2 ]]; then
    echo "Usage: $0 ARTIFACT_DIRECTORY REPOSITORY_DIRECTORY" >&2
    exit 2
fi
artifacts=$(realpath "$1")
repo=$(realpath -m "$2")
: "${APT_SIGNING_KEY:?Set APT_SIGNING_KEY to the imported signing key fingerprint}"
test ! -e "$repo" || { echo "Repository output must be a new directory" >&2; exit 1; }
mkdir -p "$repo/pool/main" "$repo/sources/upstream"
for manifest in "$artifacts"/*/PACKAGES.sha256; do
    (cd "$(dirname "$manifest")" && sha256sum --check PACKAGES.sha256)
done
for package in "$artifacts"/*/*.deb; do
    arch=$(dpkg-deb --field "$package" Architecture)
    case "$arch" in armhf|arm64|riscv64) ;; *) echo "Unexpected architecture $arch" >&2; exit 1 ;; esac
    name=$(basename "$package")
    if [[ -f "$repo/pool/main/$name" ]]; then
        cmp "$package" "$repo/pool/main/$name"
    else
        cp "$package" "$repo/pool/main/$name"
    fi
done
for artifact in "$artifacts"/*; do
    test -d "$artifact" || continue
    family=$(basename "$artifact")
    mkdir "$repo/sources/$family"
    # Several board families use the same large kernel archive. Store one copy
    # so adding ARM64 stays within the Pages site size limit.
    for source in "$artifact/sources/"*; do
        name=$(basename "$source")
        destination="$repo/sources/upstream/$name"
        if [[ -f "$destination" ]]; then
            cmp "$source" "$destination"
        else
            cp "$source" "$destination"
        fi
        (cd "$repo" && sha256sum "sources/upstream/$name")
    done > "$repo/sources/$family/SOURCES.sha256"
    cp "$artifact"/{board.toml,kernel.config,source-commit} "$repo/sources/$family/"
    for module in dtbocfg litex_ddr; do
        if [[ -f "$artifact/$module.ko" ]]; then
            cp "$artifact/$module.ko" "$repo/sources/$family/"
        fi
    done
done
cd "$repo"
for arch in armhf arm64 riscv64; do
    index="dists/trixie/main/binary-$arch"
    mkdir -p "$index/by-hash/SHA256"
    dpkg-scanpackages --arch "$arch" --multiversion pool/main /dev/null > "$index/Packages"
    test -s "$index/Packages"
    gzip -n -9 -c "$index/Packages" > "$index/Packages.gz"
    for file in "$index"/Packages{,.gz}; do
        cp "$file" "$index/by-hash/SHA256/$(sha256sum "$file" | cut -d' ' -f1)"
    done
done
apt-ftparchive \
    -o APT::FTPArchive::Release::Origin=fpga-linux \
    -o APT::FTPArchive::Release::Label=fpga-linux \
    -o APT::FTPArchive::Release::Suite=trixie \
    -o APT::FTPArchive::Release::Codename=trixie \
    -o APT::FTPArchive::Release::Architectures="armhf arm64 riscv64" \
    -o APT::FTPArchive::Release::Components=main \
    -o APT::FTPArchive::Release::Acquire-By-Hash=yes \
    release dists/trixie > dists/trixie/Release
gpg --batch --yes --local-user "$APT_SIGNING_KEY" --armor \
    --detach-sign --output dists/trixie/Release.gpg dists/trixie/Release
gpg --batch --yes --local-user "$APT_SIGNING_KEY" \
    --clearsign --output dists/trixie/InRelease dists/trixie/Release
gpg --batch --export "$APT_SIGNING_KEY" > archive-keyring.gpg
gpg --batch --with-colons --fingerprint "$APT_SIGNING_KEY" |
    awk -F: '$1 == "fpr" {print $10; exit}' > signing-key-fingerprint.txt
find pool sources -type f -print0 | sort -z | xargs -0 sha256sum > SHA256SUMS
touch .nojekyll
cat > index.html <<'EOF'
<!doctype html>
<html lang="en"><meta charset="utf-8"><title>FPGA Linux APT repository</title>
<h1>FPGA Linux APT repository</h1>
<p>Custom Debian 13 kernels for Cyclone V SoC, Agilex 5 DE25-Nano, Parallella, and LiteX RV64.</p>
<p><a href="archive-keyring.gpg">Signing key</a> ·
<a href="signing-key-fingerprint.txt">Key fingerprint</a> ·
<a href="SHA256SUMS">Checksums and source files</a> ·
<a href="https://github.com/boondocklabs/fpga-linux">Installation instructions and source</a></p>
</html>
EOF
