#!/bin/bash
set -euo pipefail
base=${1:-$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)}
source "$base/f2s-assets.sh"
profile=${3:-}
source "$base/image-profile.sh"
load_image_profile "$profile"
source "$base/rust-image-config.sh"
output=${2:-"$base/output"}
image_name=$(image_basename "$board")
image="$output/$image_name"
mnt=${4:?Pass the staged root filesystem}
fat=${5:?Pass the FAT partition image}
ext=${6:?Pass the ext4 partition image}
f2s=0
if f2s_enabled "$base" "$board"; then f2s=1; fi
python3 - "$image" "$base" "$board" "$f2s" "$board_boot_flow" "${board_boot_command:-}" "${board_gateware_boot_command:-}" <<'PY'
import json, pathlib, struct, subprocess, sys, zlib
image = pathlib.Path(sys.argv[1])
assert image.stat().st_size == 4 * 1024**3
table = json.loads(subprocess.check_output(['sfdisk', '--json', str(image)]))['partitiontable']
assert table['label'] == 'dos' and table['id'] == '0xd3100001'
partitions = [(16384, 524288, 'c'), (540672, 7847936, '83')]
if sys.argv[5] == 'socfpga-extlinux':
    partitions.append((2048, 8192, 'a2'))
assert [(p['start'], p['size'], p['type']) for p in table['partitions']] == partitions
if sys.argv[5] in ('qspi-uenv', 'litex-bios', 'agilex5-qspi'):
    print('PASS: FAT and ext4 MBR layout')
    sys.exit(0)
with image.open('rb') as f:
    f.seek(2048 * 512)
    spls = [f.read(65536) for _ in range(4)]
    assert all(spl == spls[0] for spl in spls)
    assert struct.unpack_from('<I', spls[0], 0x40)[0] == 0x31305341
    f.seek(0xa00 * 512)
    header = bytearray(f.read(64))
    magic, hcrc, stamp, size, load, entry, dcrc = struct.unpack_from('>7I', header)
    assert magic == 0x27051956, hex(magic)
    header[4:8] = b'\0' * 4
    assert zlib.crc32(header) == hcrc
    payload = f.read(size)
    assert zlib.crc32(payload) == dcrc
    base = pathlib.Path(sys.argv[2])
    board = sys.argv[3]
    commands = [sys.argv[6]]
    if sys.argv[4] == '1':
        commands.insert(0, sys.argv[7])
        assert b'F2S: applied %s-bit port 0 configuration' in payload
    assert ('bootcmd=' + '; '.join((base / name).read_text().strip() for name in commands)).encode() + bytes(1) in payload
    assert ('for ' + board).encode() in header[32:64]
print('PASS: MBR layout, four valid SPL signatures, U-Boot header and payload CRCs')
PY
# Read the boot files back from the actual SD image. Check that both
# assembled partitions match the filesystems checked by fsck.
cmp -n "$(stat -c %s "$fat")" -i "0:$((16384 * 512))" "$fat" "$image"
cmp -n "$(stat -c %s "$ext")" -i "0:$((540672 * 512))" "$ext" "$image"
mcopy -s -i "$image@@$((16384 * 512))" '::*' "$mnt/boot/firmware/"
for path in /etc/hostname /etc/shadow /etc/passwd; do
    debugfs -R "cat $path" "$ext" 2>/dev/null | cmp - "$mnt$path"
done
sudo_inode=$(debugfs -R 'stat /usr/bin/sudo' "$ext" 2>/dev/null)
grep -Eq 'Mode:[[:space:]]+04755' <<< "$sudo_inode"
grep -Eq 'User:[[:space:]]+0[[:space:]]+Group:[[:space:]]+0' <<< "$sudo_inode"
echo 'PASS: FAT and ext4 partition data, account files, and setuid root ownership'
[[ "$(cat "$mnt/etc/debian_version")" == 13.* ]]
test "$(cat "$mnt/etc/hostname")" = "$image_hostname"
test "$(cat "$mnt/etc/fpga-board")" = "$board"
grep -Fxq "127.0.1.1 $image_hostname" "$mnt/etc/hosts"
while IFS=: read -r name hash _; do
    if [[ $name == "$image_user" ]]; then
        test "$hash" = "$image_password_hash"
        found_user=1
        break
    fi
done < "$mnt/etc/shadow"
root_hash=$(awk -F: '$1 == "root" {print $2}' "$mnt/etc/shadow")
if [[ -n $image_root_hash ]]; then
    test "$root_hash" = "$image_root_hash"
else
    [[ $root_hash == '!'* || $root_hash == '*'* ]]
fi
grep -Fxq 'PermitRootLogin no' "$mnt/etc/ssh/sshd_config.d/10-image.conf"
test "${found_user:-0}" = 1
grep -Fxq "PasswordAuthentication $ssh_password" "$mnt/etc/ssh/sshd_config.d/10-image.conf"
test ! -s "$mnt/etc/machine-id"
test -z "$(find "$mnt/etc/ssh" -maxdepth 1 -name 'ssh_host_*' -print -quit)"
keys="$mnt/home/$image_user/.ssh/authorized_keys"
if [[ -z $profile ]]; then
    cmp "$base/authorized_keys" "$keys"
elif [[ -n $image_key ]]; then
    printf '%s
' "$image_key" | cmp - "$keys"
else
    test ! -e "$keys"
fi
console=$board_serial_console
grep -qx 'CONFIG_SAMPLE_RUST_MINIMAL=m' "$mnt/boot/config-$kernel_release"
if [[ $board_boot_flow == agilex5-qspi ]]; then
    boot="$mnt/boot/firmware"
    test "$(chroot "$mnt" dpkg --print-architecture)" = arm64
    for config in $board_kernel_required; do
        grep -qx "CONFIG_$config=y" "$mnt/boot/config-$kernel_release"
    done
    chroot "$mnt" modinfo -k "$kernel_release" -F vermagic rust_minimal | grep -F "$kernel_release "
    cmp "$mnt/boot/vmlinuz-$kernel_release" "$boot/Image"
    python3 - "$boot/Image" <<'PY'
import sys
with open(sys.argv[1], 'rb') as stream:
    header = stream.read(64)
assert header[56:60] == b'ARM\x64', 'U-Boot booti needs an uncompressed ARM64 Image'
PY
    cmp "$mnt/boot/initrd.img-$kernel_release" "$boot/initrd.img"
    dtb=$(find "$mnt/usr/lib/linux-image-$kernel_release" -name "$board_dtb_source" -print -quit)
    test -n "$dtb"
    cmp "$dtb" "$boot/$board_dtb_source"
    test "$(fdtget "$boot/$board_dtb_source" / model)" = "$board_dt_model"
    fdtget "$boot/$board_dtb_source" / compatible | grep -Fwq "$board_dt_compatible"
    cmp "$base/build/$board_uboot_build/u-boot.itb" "$boot/u-boot.itb"
    chroot "$mnt" mkimage -l /boot/firmware/u-boot.itb
    grep -Fxq '  LINUX /Image' "$boot/extlinux/extlinux.conf"
    grep -Fxq "  FDT /$board_dtb_source" "$boot/extlinux/extlinux.conf"
    grep -Fq 'root=PARTUUID=d3100001-02' "$boot/extlinux/extlinux.conf"
    test ! -e "$mnt/usr/local/sbin/fpga-load"
    echo 'PASS: Agilex 5 ARM64 kernel, Rust module, U-Boot FIT, DTB, and extlinux boot files'
elif [[ $board_boot_flow == litex-bios ]]; then
    boot="$mnt/boot/firmware"
    test "$(chroot "$mnt" dpkg --print-architecture)" = riscv64
    for config in $board_kernel_required; do
        grep -qx "CONFIG_$config=y" "$mnt/boot/config-$kernel_release"
    done
    chroot "$mnt" modinfo -k "$kernel_release" -F vermagic rust_minimal | grep -F "$kernel_release "
    cmp "$mnt/boot/vmlinuz-$kernel_release" "$boot/Image"
    cmp "${FPGA_GATEWARE_DIR:?}/fw_jump.bin" "$boot/fw_jump.bin"
    fdtget "$boot/soc.dtb" /chosen bootargs | grep -Fq 'root=PARTUUID=d3100001-02'
    python3 - "$boot/boot.json" <<'PY'
import json, sys
with open(sys.argv[1]) as stream:
    manifest = json.load(stream)
assert manifest["addr"] == manifest["fw_jump.bin"]
assert manifest["r2"] == manifest["soc.dtb"]
assert int(manifest["Image"], 16) % 0x200000 == 0
PY
    echo 'PASS: LiteX BIOS boot files and Debian riscv64'
elif [[ $board_boot_flow == qspi-uenv ]]; then
    grep -Fxq "allow-hotplug end0" "$mnt/etc/network/interfaces"
    grep -Fxq "iface end0 inet dhcp" "$mnt/etc/network/interfaces"
    for config in RUST ARCH_ZYNQ SERIAL_XILINX_PS_UART_CONSOLE MMC_SDHCI_OF_ARASAN MACB EXT4_FS \
        FPGA FPGA_MGR_ZYNQ_FPGA FPGA_BRIDGE FPGA_REGION OF_OVERLAY OF_FPGA_REGION CONFIGFS_FS; do
        grep -qx "CONFIG_$config=y" "$mnt/boot/config-$kernel_release"
    done
    chroot "$mnt" modinfo -k "$kernel_release" -F vermagic rust_minimal | grep -F "$kernel_release "
    chroot "$mnt" modinfo -k "$kernel_release" -F vermagic dtbocfg | grep -F "$kernel_release "
    cmp "$base/fpga-load" "$mnt/usr/local/sbin/fpga-load"
    test "$(readlink "$mnt/usr/local/sbin/parallella-fpga-load")" = fpga-load
    boot="$mnt/boot/firmware"
    fdtget -t x "$boot/devicetree.dtb" /fpga-region fpga-mgr
    test "$(fdtget "$boot/devicetree.dtb" / model)" = "$board_dt_model"
    cmp "$base/$board_boot_env" "$boot/uEnv.txt"
    fdtget "$boot/devicetree.dtb" / compatible | grep -Fwq "$board_dt_compatible"
    chroot "$mnt" mkimage -l /boot/firmware/uImage
    chroot "$mnt" mkimage -l /boot/firmware/uInitrd
    tail -c +65 "$boot/uImage" | cmp - "$mnt/boot/vmlinuz-$kernel_release"
    tail -c +65 "$boot/uInitrd" | cmp - "$mnt/boot/initrd.img-$kernel_release"
    dtb=$(find "$mnt/usr/lib/linux-image-$kernel_release" -name "$board_dtb_source" -print -quit)
    test -n "$dtb"
    cmp "$dtb" "$boot/devicetree.dtb"
else
    for config in ARCH_INTEL_SOCFPGA FPGA FPGA_MGR_SOCFPGA FPGA_BRIDGE SOCFPGA_FPGA_BRIDGE \
        OF_OVERLAY OF_FPGA_REGION EXT4_FS DWMAC_SOCFPGA MMC_DW SERIAL_8250_DW \
        CGROUPS SECCOMP DEVTMPFS FHANDLE RUST; do
        grep -qx "CONFIG_$config=y" "$mnt/boot/config-$kernel_release"
    done
    chroot "$mnt" modinfo -k "$kernel_release" -F vermagic rust_minimal | grep -F "$kernel_release "
    cmp "$mnt/boot/vmlinuz-$kernel_release" "$mnt/boot/firmware/zImage"
    cmp "$mnt/boot/initrd.img-$kernel_release" "$mnt/boot/firmware/initrd.img"
    test "$(fdtget "$mnt/boot/firmware/socfpga_cyclone5_de10_nano.dtb" / model)" = "$board_dt_base_model"
    fdtget "$mnt/boot/firmware/socfpga_cyclone5_de10_nano.dtb" /__symbols__ fpgamgr0
    grep -q 'root=PARTUUID=d3100001-02' "$mnt/boot/firmware/extlinux/extlinux.conf"
    boot="$mnt/boot/firmware"
    if f2s_enabled "$base" "$board"; then
        tree="$boot/socfpga_f2s256.dtb"
        cmp "$boot/litex_f2s256rw.rbf" "$f2s_rbf"
        grep -Fxq '  FDT /socfpga_f2s256.dtb' "$boot/extlinux/f2s.conf"
        grep -Fq 'uio_pdrv_genirq.of_id=generic-uio' "$boot/extlinux/f2s.conf"
        test "$(fdtget "$tree" / model)" = "$board_dt_model"
        test "$(fdtget "$tree" / compatible)" = "$board_dt_compatible"
        for label in fpga_bridge0 fpga_bridge1 fpga_bridge2 fpga_bridge3; do
            node=$(fdtget "$tree" /__symbols__ "$label")
            expected=1
            [[ "$label" != fpga_bridge2 ]] || expected=0
            test "$(fdtget "$tree" "$node" status)" = okay
            test "$(fdtget -t x "$tree" "$node" bridge-enable)" = "$expected"
        done
        test "$(fdtget "$tree" /soc/base_fpga_region/ddr-reader@ff202000 compatible)" = litex,ddr-reader-v1
        chroot "$mnt" modprobe --show-depends -S "$kernel_release" litex_ddr
        test "$(cat "$mnt/etc/modules-load.d/litex_ddr.conf")" = litex_ddr
        echo 'PASS: default 256-bit read/write RBF, LiteX device tree, and DDR module'
    else
        test ! -e "$boot/litex_f2s256rw.rbf"
        test ! -e "$boot/extlinux/f2s.conf"
    fi
fi
chroot "$mnt" dpkg --audit
chroot "$mnt" python3 -c 'import platform, sys; print("PASS: Target userspace executes:", platform.machine(), "Python", sys.version.split()[0])'
chroot "$mnt" /usr/sbin/visudo -cf /etc/sudoers
grep -Fxq "$image_user ALL=(ALL:ALL) NOPASSWD: ALL" "$mnt/etc/sudoers.d/90-fpga-admin"
test "$(stat -c '%a %u %g' "$mnt/etc/sudoers.d/90-fpga-admin")" = '440 0 0'
grep -Fxq 'retry 10;' "$mnt/etc/dhcp/dhclient.conf"
test -x "$mnt/usr/sbin/avahi-daemon"
systemctl --root="$mnt" is-enabled --quiet avahi-daemon.service
systemctl --root="$mnt" is-enabled --quiet expand-rootfs.service
test -x "$mnt/usr/local/sbin/expand-rootfs"
test ! -e "$mnt/var/lib/fpga-image/rootfs-expanded"
grep -Fxq 'ExecStartPre=/usr/bin/ssh-keygen -A' "$mnt/etc/systemd/system/ssh.service.d/host-keys.conf"
systemd-analyze --root="$mnt" --man=no verify ssh.service "serial-getty@$console.service" avahi-daemon.service expand-rootfs.service
if [[ $board_boot_flow == socfpga-extlinux ]]; then
    bash "$base/verify-runtime.sh" "$mnt" "$base" "$board"
fi
echo 'PASS: Debian version, key access, fresh machine identity, kernel features, DTB, boot files, service units'
cd "$output"
sha256sum -c "$image_name.sha256"
sha256sum -c "$image_name.zst.sha256"
zstd -t "$image_name.zst"
echo 'PASS: raw/compressed image checksums and compressed stream'
