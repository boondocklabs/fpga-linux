#!/bin/bash
set -euo pipefail
umask 022
mkdir -p /work/build
exec 9>/work/build/.image-build.lock
flock -n 9 || { echo 'Another Docker image build is using this checkout.' >&2; exit 1; }

# Keep Linux ownership, links and case sensitivity in a Docker volume.
# Refresh scripts on every run while retaining the Linux build caches.
rsync -a --delete --no-owner --no-group \
    --exclude='/build/' --exclude='/downloads/' --exclude='/src/' \
    --exclude='/logs/' --exclude='/output*/' --exclude='/*.profile' --exclude='/*.fpga-config' \
    /checkout/ /work/
base=/work
source "$base/image-profile.sh"
load_image_profile /image.profile
artifacts=$board_kernel_output
if [[ -s "/checkout/$artifacts/SHA256SUMS" && ! -s "/work/$artifacts/SHA256SUMS" ]]; then
    mkdir -p "/work/$artifacts"
    rsync -a "/checkout/$artifacts/" "/work/$artifacts/"
fi

arch=${board_debian_arch:-armhf}
case "$arch" in
    armhf) emulator=qemu-arm ;;
    arm64) emulator=qemu-aarch64 ;;
    riscv64) emulator=qemu-riscv64 ;;
    *) echo "Unsupported userspace architecture: $arch" >&2; exit 1 ;;
esac
if ! arch-test "$arch" >/dev/null; then
    if ! mountpoint -q /proc/sys/fs/binfmt_misc; then
        mount -t binfmt_misc binfmt_misc /proc/sys/fs/binfmt_misc
    fi
    if [[ -r /usr/lib/binfmt.d/$emulator.conf ]]; then
        cat "/usr/lib/binfmt.d/$emulator.conf" > /proc/sys/fs/binfmt_misc/register
    else
        update-binfmts --enable "$emulator"
    fi
fi
if ! arch-test "$arch" >/dev/null; then
    echo "Unable to register $arch userspace emulation in the Docker VM." >&2
    exit 1
fi
export FPGA_BUILD_UI=1 FPGA_BUILD_LOCK_HELD=1
export PATH="/usr/sbin:/sbin:$PATH"
exec fpga-sd-builder /work /result /image.profile
