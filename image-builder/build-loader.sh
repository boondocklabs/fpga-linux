#!/bin/bash
set -euo pipefail
base=${1:-$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)}
cd "$base"
board=${2:-de0-nano-soc}
source "$base/rust-image-config.sh"
version=$kernel_release
commit=06207c67bac6978a997b37d6e8843504d6f70a4b
archive="$base/downloads/dtbocfg-$commit.tar"
module="$base/$board_kernel_output/dtbocfg.ko"
package=$board_loader_package
package_version=$board_loader_version
description="Runtime FPGA loader for $board"
readelf -p .modinfo "$module" | grep -F "vermagic=$version " >/dev/null
stage=$(mktemp -d "$base/build/loader-package.XXXXXX")
trap 'rm -rf "$stage"' EXIT
install -Dm644 "$module" "$stage/usr/lib/modules/$version/extra/dtbocfg.ko"
install -Dm755 fpga-load "$stage/usr/local/sbin/fpga-load"
if [[ $board_boot_flow == qspi-uenv ]]; then
    ln -s fpga-load "$stage/usr/local/sbin/parallella-fpga-load"
    install -Dm644 README.md "$stage/usr/share/doc/$package/README.md"
else
    install -Dm644 fpga-runtime.md "$stage/usr/share/doc/$package/README.md"
    install -Dm644 examples/fpga-peripherals.dts "$stage/usr/share/doc/$package/examples/fpga-peripherals.dts"
fi
tar -xOf "$archive" dtbocfg.c > "$stage/usr/share/doc/$package/upstream-source.c"
install -Dm644 dtbocfg-fixes.patch "$stage/usr/share/doc/$package/dtbocfg-fixes.patch"
mkdir -p "$stage/etc/modules-load.d" "$stage/DEBIAN"
echo dtbocfg > "$stage/etc/modules-load.d/dtbocfg.conf"
cat > "$stage/DEBIAN/control" <<EOF
Package: $package
Version: $package_version
Architecture: armhf
Maintainer: FPGA image builder <builder@localhost>
Depends: linux-image-$version (= $kernel_package_version), python3, device-tree-compiler, kmod, mount
Description: $description
 Pinned dtbocfg interface and CLI for full FPGA reconfiguration.
EOF
cat > "$stage/DEBIAN/postinst" <<EOF
#!/bin/sh
set -e
depmod -a $version
EOF
chmod 755 "$stage/DEBIAN/postinst"
printf 'Upstream dtbocfg commit: %s\nLocal fixes: dtbocfg-fixes.patch\n' "$commit" > "$stage/usr/share/doc/$package/origin"
find "$stage" -type d -exec chmod 755 {} +
dpkg-deb --root-owner-group --build "$stage" "$loader_deb"
