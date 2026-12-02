#!/bin/bash
set -euo pipefail
cd "$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
src="$PWD/src/linux-source-6.12"
out="$PWD/build/qemu-linux"
mkdir -p "$out"
cp build/linux/.config "$out/.config"
for opt in ARCH_VIRT ARM_AMBA SERIAL_AMBA_PL011 SERIAL_AMBA_PL011_CONSOLE ARM_PSCI_FW ARM_PSCI; do
    "$src/scripts/config" --file "$out/.config" --enable "$opt"
done
make -C "$src" O="$out" ARCH=arm CROSS_COMPILE=arm-linux-gnueabihf- olddefconfig
make -C "$src" O="$out" ARCH=arm CROSS_COMPILE=arm-linux-gnueabihf- -j24 zImage
sudo -n chroot build/rootfs /bin/sh -c 'cd /tmp && apt-get download busybox-static'
mkdir -p build/test-busybox
sudo -n mv build/rootfs/tmp/busybox-static_*_armhf.deb build/test-busybox/
sudo -n chown "$(id -u):$(id -g)" build/test-busybox/*.deb
dpkg-deb -x build/test-busybox/*.deb build/qemu-initramfs
