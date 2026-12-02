#!/bin/bash
set -euo pipefail
base=${1:-$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)}
root=${FPGA_ROOTFS:-"$base/build/rootfs"}
test -f "${FPGA_ROOTFS_STAMP:-"$base/build/rootfs-configured"}"
cleanup() { rm -f "$root/etc/ssh/ssh_host_"*; }
trap cleanup EXIT
mkdir -p "$root/run/sshd"
chroot "$root" ssh-keygen -A
chroot "$root" /usr/sbin/sshd -t
chroot "$root" /usr/sbin/sshd -T | awk '/^(pubkeyauthentication|passwordauthentication|permitrootlogin|kbdinteractiveauthentication) /'
chroot "$root" /usr/sbin/visudo -cf /etc/sudoers
test "$(stat -c %a "$root/usr/bin/sudo")" = 4755
chroot "$root" openssl version
chroot "$root" dpkg --audit
cleanup
trap - EXIT
echo 'PASS: SSH configuration, temporary host key generation, sudo policy/mode, package state'
