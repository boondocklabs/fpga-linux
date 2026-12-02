#!/bin/bash
set -euo pipefail
base=${1:-$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)}
root=${FPGA_ROOTFS:-"$base/build/rootfs"}
board=${2:-de0-nano-soc}
source "$base/rust-image-config.sh"
bash "$base/verify-runtime.sh" "$root" "$base" "$board"
temporary=$(mktemp -d "$root/tmp/fpga-runtime-test.XXXXXX")
trap 'rm -rf "$temporary"' EXIT
inside="/tmp/$(basename "$temporary")"
echo 'offline-test-only-not-a-valid-hardware-bitstream' > "$temporary/input.rbf"
chroot "$root" /usr/local/sbin/fpga-load --dry-run "$inside/input.rbf"
chroot "$root" dtc -@ -I dts -O dtb -o "$inside/peripherals.dtbo" "/usr/share/doc/$board_loader_package/examples/fpga-peripherals.dts"
chroot "$root" /usr/local/sbin/fpga-load --dry-run --overlay "$inside/peripherals.dtbo" "$inside/input.rbf"
echo 'PASS: default and peripheral-overlay dry-run paths execute under ARM emulation'
