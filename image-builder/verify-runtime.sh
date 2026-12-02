#!/bin/bash
set -euo pipefail
base=${2:-$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)}
root=$1
board=${3:-de0-nano-soc}
source "$base/rust-image-config.sh"
module="/usr/lib/modules/$kernel_release/extra/dtbocfg.ko"
cmp "$base/fpga-load" "$root/usr/local/sbin/fpga-load"
cmp "$base/$board_kernel_output/dtbocfg.ko" "$root$module"
test "$(cat "$root/etc/modules-load.d/dtbocfg.conf")" = dtbocfg
chroot "$root" modinfo -F vermagic "$module" | grep -F "$kernel_release "
chroot "$root" modprobe --show-depends -S "$kernel_release" dtbocfg
chroot "$root" /usr/local/sbin/fpga-load --help > /dev/null
tree="$root/boot/firmware/socfpga_cyclone5_de10_nano.dtb"
for node in /soc/fpga_bridge@ff400000 /soc/fpga_bridge@ff500000 /soc/fpga-bridge@ff600000; do
    test "$(fdtget "$tree" "$node" status)" = okay
    test "$(fdtget -t x "$tree" "$node" bridge-enable)" = 0
done
test "$(fdtget "$tree" /soc/fpga-bridge@ffc25080 status)" = disabled
chroot "$root" dpkg-query -W de10-fpga-loader
echo 'PASS: packaged loader, kernel-matched module, dependency resolution, ARM CLI, bridge defaults'
