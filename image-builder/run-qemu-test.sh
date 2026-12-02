#!/bin/bash
set -euo pipefail
cd "$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
root="$PWD/build/qemu-initramfs"
mkdir -p "$root"/{bin,proc,sys,dev,tmp}
cp "$root/usr/bin/busybox" "$root/bin/busybox"
ln -sf busybox "$root/bin/sh"
cp build/dtbocfg/dtbocfg.ko "$root/"
cat > "$root/valid.dts" <<'DTS'
/dts-v1/;
/plugin/;
/ { fragment@0 { target-path="/"; __overlay__ {
    fpga-loader-test { compatible="test,unbound-overlay"; };
}; }; };
DTS
cat > "$root/dependent.dts" <<'DTS'
/dts-v1/;
/plugin/;
/ { fragment@0 { target-path="/fpga-loader-test"; __overlay__ {
    added-by-dependent = <1>;
}; }; };
DTS
cat > "$root/missing.dts" <<'DTS'
/dts-v1/;
/plugin/;
/ { fragment@0 { target-path="/missing-test-node"; __overlay__ {
    test-node { };
}; }; };
DTS
for name in valid dependent missing; do
    dtc -@ -I dts -O dtb -o "$root/$name.dtbo" "$root/$name.dts"
done
cat > "$root/init" <<'INIT'
#!/bin/sh
/bin/busybox --install -s /bin
mount -t proc proc /proc
mount -t sysfs sysfs /sys
mount -t devtmpfs devtmpfs /dev
fail() { echo "QEMU_TEST_FAIL: $*"; poweroff -f; sleep 3; exit 1; }
insmod /dtbocfg.ko || fail insmod
mount -t configfs configfs /sys/kernel/config || fail mount
base=/sys/kernel/config/device-tree/overlays
mkdir "$base/test" || fail mkdir
if echo 1 > "$base/test/status"; then fail "empty overlay accepted"; fi
test "$(cat "$base/test/status")" = 0 || fail empty-status
echo malformed > "$base/test/dtbo"
if echo 1 > "$base/test/status"; then fail "malformed overlay accepted"; fi
test "$(cat "$base/test/status")" = 0 || fail malformed-status
cat /missing.dtbo > "$base/test/dtbo"
if echo 1 > "$base/test/status"; then fail "missing target accepted"; fi
test "$(cat "$base/test/status")" = 0 || fail missing-status
cat /valid.dtbo > "$base/test/dtbo"
echo 1 > "$base/test/status" || fail apply
test "$(cat "$base/test/status")" = 1 || fail active-status
test -e /sys/firmware/devicetree/base/fpga-loader-test/compatible || fail missing-live-node
cat /missing.dtbo > "$base/test/dtbo"
cmp /valid.dtbo "$base/test/dtbo" || fail "active blob was changed"
mkdir "$base/dependent"
cat /dependent.dtbo > "$base/dependent/dtbo"
echo 1 > "$base/dependent/status" || fail dependent-apply
if echo 0 > "$base/test/status"; then fail "dependent overlay removal accepted"; fi
test "$(cat "$base/test/status")" = 1 || fail lost-overlay-id
echo 0 > "$base/dependent/status" || fail dependent-remove
rmdir "$base/dependent"
echo 0 > "$base/test/status" || fail remove
test ! -e /sys/firmware/devicetree/base/fpga-loader-test || fail leftover-node
rmdir "$base/test"
rmmod dtbocfg || fail rmmod
test ! -e /sys/kernel/config/device-tree || fail leftover-configfs
echo "QEMU_TEST_PASS: empty/malformed/missing-target rejection, apply, active-write rejection, dependency refusal, remove, module unload"
poweroff -f
INIT
chmod 755 "$root/init"
(cd "$root" && find . -print0 | cpio --null --owner=0:0 -o -H newc 2>/dev/null | gzip -1 > ../qemu-test.cpio.gz)
timeout 60 qemu-system-arm -M virt -cpu cortex-a15 -m 256M -nographic \
    -monitor none -nic none -no-reboot \
    -kernel build/qemu-linux/arch/arm/boot/zImage -initrd build/qemu-test.cpio.gz \
    -append 'console=ttyAMA0 rdinit=/init panic=-1' > logs/qemu-runtime.log 2>&1
grep 'QEMU_TEST_PASS:' logs/qemu-runtime.log
if grep -q 'QEMU_TEST_FAIL:' logs/qemu-runtime.log; then exit 1; fi
