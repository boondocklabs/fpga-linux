#!/bin/bash
# Build the native DE0-Nano-SoC bootloader without assembling an SD image.
set -euo pipefail
base=${1:-$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)}
out=${2:-"$base/build/u-boot"}
board=${3:-de0-nano-soc}
source "$base/rust-image-config.sh"
defconfig=$board_uboot_defconfig
target=$board_uboot_target
version=$board_uboot_version
test "$board_boot_flow" = socfpga-extlinux
mkdir -p "$base"/{downloads,src,build}
cd "$base"
source "$base/build-progress.sh"
source "$base/f2s-assets.sh"
if [[ ! -f downloads/u-boot-v$version.tar.gz ]]; then
    build_download "U-Boot source" -fL --connect-timeout 15 --max-time 300 --retry 3 \
        https://codeload.github.com/u-boot/u-boot/tar.gz/refs/tags/v$version \
        -o downloads/u-boot-v$version.tar.gz.partial
    mv downloads/u-boot-v$version.tar.gz.partial downloads/u-boot-v$version.tar.gz
fi
build_activity "Prepare U-Boot source"
if [[ ! -d src/u-boot-$version ]]; then
    tar -xf downloads/u-boot-v$version.tar.gz -C src
fi
uboot="$base/src/u-boot-$version"
# Keep the downloaded source pristine.
work="$base/build/u-boot-f2s-source"
if [[ ! -f "$work/Makefile" ]]; then
    cp -a --reflink=auto "$uboot" "$work"
fi
source_file=arch/arm/mach-socfpga/misc_gen5.c
cp "$base/f2s-boot.c" "$work/arch/arm/mach-socfpga/"
{
    cat "$uboot/$source_file"
    printf '\n#include "f2s-boot.c"\n'
} > "$work/$source_file"
uboot="$work"
bootcmd=$(cat "$base/$board_boot_command")
if f2s_enabled "$base" "$board"; then
    bootcmd="$(cat "$base/$board_gateware_boot_command"); $bootcmd"
fi
make_args=(-C "$uboot" O="$out" ARCH=arm CROSS_COMPILE=arm-linux-gnueabihf-)
make "${make_args[@]}" "$defconfig"
"$uboot/scripts/config" --file "$out/.config" \
    --enable USE_BOOTCOMMAND \
    --set-str BOOTCOMMAND "$bootcmd" \
    --disable ENV_IS_IN_MMC --enable ENV_IS_NOWHERE \
    --enable SYS_MMCSD_RAW_MODE_U_BOOT_USE_SECTOR \
    --disable SYS_MMCSD_RAW_MODE_U_BOOT_USE_PARTITION \
    --disable SYS_MMCSD_RAW_MODE_U_BOOT_USE_PARTITION_TYPE \
    --set-val SYS_MMCSD_RAW_MODE_U_BOOT_SECTOR 0xa00
# SPL reads an absolute sector. Partition 3 starts at sector 2048.
make "${make_args[@]}" olddefconfig
grep -Fxq "CONFIG_TARGET_SOCFPGA_${target}=y" "$out/.config"
grep -Fxq 'CONFIG_SYS_MMCSD_RAW_MODE_U_BOOT_SECTOR=0xa00' "$out/.config"
grep -Fxq 'CONFIG_ENV_IS_NOWHERE=y' "$out/.config"
build_activity "Compile U-Boot for $board"
make "${make_args[@]}" -j16
