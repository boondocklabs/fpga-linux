# Debian 13 SD image builder

This builder creates headless Debian 13 (trixie) SD images for the
Terasic DE0-Nano-SoC and DE10-Nano, and the Adapteva Parallella with Zynq-7010 or Zynq-7020.
The DE25-Nano Agilex 5 target uses ARM64; see its embedded
[board guide](https://github.com/boondocklabs/fpga-linux/blob/main/boards/de25-nano/README.md) for the QSPI firmware prerequisite.
The Rust builder runs on Debian, including inside a QEMU guest. macOS uses
Docker Desktop to launch the same builder.
Use an SD card of at least 8 GB.

## Contents

- Debian 13 userspace with trixie updates and security repositories.
- Linux 6.18 LTS with the `-de10-nano-rust` suffix, with ARMv7 Rust support,
  the Rust sample module, and the SoCFPGA FPGA manager, bridges, device-tree
  overlays, UIO and GPIO support.
- U-Boot 2025.01 built with the selected board’s native defconfig, SPL, and HPS handoff.
- With board-specific LiteX gateware, the 100 MHz, 256-bit FPGA-to-SDRAM read/write engine, its Linux
  device tree, and the kernel-matched Rust DDR driver.
- Ethernet DHCP on `eth0`, SSH, Python 3, GPIO/I2C tools, and serial console.

On DE10-Nano and on DE0-Nano-SoC builds with the LiteX bundle, U-Boot loads the 256-bit RBF and applies the SDRAM port configuration
from on-chip RAM. Linux enables all four read and four write FIFOs and both HPS-to-FPGA
bridges using the LiteX device tree. If the RBF cannot be loaded or applied,
U-Boot uses the HPS-only profile with its isolated bridge configuration.
See fpga-runtime.md for runtime FPGA loading.

## Adapteva Parallella

Select **Adapteva Parallella (Zynq 7010)** or **Adapteva Parallella (Zynq 7020)**
in the configurator. The corresponding profile IDs are `parallella-z7010`
and `parallella-z7020`. Each produces a `<profile-id>-debian13-armhf.img.zst`.
Both use Linux 6.18 LTS with the `-parallella-rust-fpga` suffix with the Rust sample module,
Zynq FPGA Manager, and the upstream Parallella device tree.

The FAT partition contains `uEnv.txt`, `uImage`, `uInitrd`, and
`devicetree.dtb` for the board's existing QSPI U-Boot. The UART is
`ttyPS0` at 115200 baud. [Parallella QSPI boot flow](https://github.com/parallella/parallella-flash)

Once Linux boots, use a full bitstream built for the board's exact Zynq part.
Generate a PCAP binary from the Vivado `.bit` file on the build host.

```sh
printf 'design: { parallella.bit }\n' > parallella.bif
bootgen -w -image parallella.bif -arch zynq -process_bitstream bin
```

Stop PL users and DMA before loading. Copy the resulting `parallella.bit.bin`
to the board and run:

```sh
sudo parallella-fpga-load parallella.bit.bin
sudo parallella-fpga-load --status
```

Use `--overlay design.dtbo` to bind matching Linux peripherals. The overlay
must have one fragment with `target-path = "/fpga-region"`. The loader sets
the firmware name and manages the overlay in configfs.

## Configure an image

Run the Ratatui configurator from the source directory with a current stable Rust
toolchain and OpenSSL. Use OpenSSH's `ssh-keygen` when adding a public key.
On Debian, install the build dependencies listed below. On macOS, start
Docker Desktop and ensure `docker info` succeeds. If OpenSSL is missing,
install it with `brew install openssl@3 pkg-config`.

```sh
cargo run --locked -- image.fpga-config
```

Use Tab to move between fields. Press Enter on Board to open the list, then
use the arrow keys and Enter to select a target. Use the Build and Save profile buttons below the settings. Press Enter on Hostname or Username to edit it in a popup. Press Enter on Password to set and
confirm it. On Root password, press Space to enable and set a separate password
for local root login. SSH root login remains disabled. Press Ctrl+K or Enter on the SSH field to open the file picker in
`~/.ssh`. Use the arrow keys to browse directories and Enter to select a
`.pub` file. Press Esc to return to the form. Press F2 on the SSH field to type a path or paste an OpenSSH public key. With a key, SSH uses public-key authentication. With the field
empty, SSH accepts the configured password. The password also works at the
local console. The configured user has passwordless sudo.

The profile is mode `0600` and stores salted password hashes. Build saves it and starts the build. The progress screen shows completed build stages,
download and compression percentages when available, and a live log.
The completed SD image and `build.log` are saved in the output directory.

On Debian the TUI configures the image inside a user namespace. On macOS
it launches a native-architecture Debian container on either Apple Silicon
or Intel and streams its logs to the TUI. The container runs with elevated
privileges inside Docker Desktop's Linux VM to mount the staged rootfs and
register ARM emulation. The embedded bundle is mounted read-only, build caches
live in a Docker volume, and verified outputs are copied back to macOS.
Neither path requires host sudo or loop devices.
Build output defaults to a new timestamped directory under the current directory. To choose
a different destination, pass an absolute path to a new directory:

```sh
cargo run --locked -- \
    --output "$HOME/fpga-image-output" image.fpga-config
```

A build without a profile uses the existing `fuzz` account and
`authorized_keys` setup. The image filenames retain their existing names.

You can also start a build from an existing profile without the TUI:

```sh
cargo run --locked --bin fpga-sd-builder -- image.fpga-config "$HOME/fpga-image-output"
```

## Image and disk layout

The output directory contains the raw `.img`, compressed `.img.zst`, SHA-256
files, kernel Debian packages, `kernel.config`, package list, source hashes,
and verification log. The image is exactly 4 GiB.

| MBR partition | Start sector | Size | Use |
| --- | ---: | ---: | --- |
| 1 (FAT32, active) | 16384 | 256 MiB | Kernel, initramfs, DTB, extlinux.conf |
| 2 (Linux/ext4) | 540672 | 3832 MiB | Debian root filesystem |
| 3 (type 0xa2) | 2048 | 4 MiB | Four preloader copies and U-Boot |

The MBR disk ID is `d3100001`. U-Boot's SPL loads the main U-Boot image at
absolute sector `0xa00`, which is partition 3 plus its 256 KiB SPL area.
The 256-bit profile on either board uses `/extlinux/f2s.conf`. The
HPS-only profile on either board uses `/extlinux/extlinux.conf`. Run `bash build-uboot.sh` to build
the bootloader by itself. Its environment is
compiled in, so stale saved environments on reused cards cannot override it.
`saveenv` is unavailable in this configuration.

## Board-specific LiteX assets

Both Terasic targets include the default 100 MHz, 256-bit LiteX read/write
bundle. The builder checks the SHA-256 digests of the embedded RBF and
overlay. It builds the bundled driver from source against the same kernel
and verifies its module release. To use alternate Terasic gateware, press Enter on Gateware and select
**Browse local bundle…**. Use Right to open a directory and Enter to select
it. For a headless build, pass `--gateware DIR`. The bundle must contain:

- `litex_hps-compressed.rbf`
- `litex-hps.dtbo`
- `litex_ddr.ko`

Use a bundle for the exact board with the same 256-bit read/write bridge
and device-tree ABI. The kernel module must match the image kernel.
Parallella images include the Linux runtime FPGA loader for user-supplied
PCAP bitstreams.

## Write an SD card

Verify the compressed image first, from the output directory:

```sh
sha256sum -c de10-nano-debian13-armhf.img.zst.sha256
zstd -d -k de10-nano-debian13-armhf.img.zst
```

On Linux, identify the SD card with `lsblk`, unmount its partitions, and write
the **whole card** (replace `/dev/sdX` with the correct card device):

```sh
sudo dd if=de10-nano-debian13-armhf.img of=/dev/sdX bs=4M status=progress conv=fsync
```

On macOS, use `shasum -a 256 -c` instead of `sha256sum -c`. Identify the card
with `diskutil list`, then replace `N` with the card's disk number:

```sh
diskutil unmountDisk /dev/diskN
sudo dd if=de10-nano-debian13-armhf.img of=/dev/rdiskN bs=4m
sync
diskutil eject /dev/diskN
```

Writing the image replaces the selected card's contents. Set the board for
microSD boot, insert the card, connect Ethernet, and power it on.

## Connect

Connect from the same LAN with `ssh USER@HOSTNAME.local`, using the values
from your image profile. You can also use the board's DHCP address. SSH host
keys and the machine ID are generated on first boot. The USB UART console
runs at `115200 8N1`, without flow control.

The legacy build uses `ssh fuzz@de10-nano.local` with the key from
`authorized_keys`. It provides passwordless sudo and a locked login
password. Set a password with `sudo passwd fuzz` if you need serial login.

On first boot, `expand-rootfs.service` grows the root partition and its ext4
filesystem into the remaining SD card space. If expansion fails, it retries
on the next boot. Check the result with `journalctl -u expand-rootfs.service`
and `df -h /`.

## Updates and rebuilding

Normal `sudo apt update && sudo apt upgrade` updates Debian userspace. The
custom kernel and U-Boot require explicit rebuilds for security fixes.
`de10-update-boot` exports an installed kernel/initramfs and adapted DTB to
`/boot/firmware`; the initramfs post-update hook calls it when that partition
is mounted. Keep all three boot files from the same kernel build together.

Host dependencies on Debian amd64:

```sh
sudo apt-get install gcc-arm-linux-gnueabihf gcc-aarch64-linux-gnu libc6-dev-arm64-cross mmdebstrap arch-test uidmap mtools qemu-user-static qemu-user-binfmt \
  u-boot-tools device-tree-compiler dosfstools e2fsprogs fdisk bison flex bc \
  libssl-dev libgnutls28-dev libelf-dev libc6-dev-armhf-cross python3-dev python3-setuptools \
  python3-pyelftools python3-packaging swig zstd rsync cpio dpkg-dev debhelper \
  clang-19 llvm-19 lld-19 bindgen kmod openssl openssh-client curl git \
  util-linux make gcc g++ pkg-config xz-utils
```

The host needs unprivileged user namespaces, subordinate UID and GID
ranges for your user in `/etc/subuid` and `/etc/subgid`, and ARM binfmt
registration. These are one-time host prerequisites. The image build
itself uses no sudo. The rootless filesystem cache lives in
`build/rootfs-rootless` and uses the host's subordinate IDs.

Run the TUI from the `fpga-linux` directory. The command-line builder also accepts
`fpga-sd-builder /path/to/image.fpga-config /absolute/output/path`. The build uses the verified
kernel packages and matching FPGA module in `output-rust/` when present.
A source build needs Rust with the matching `rust-src` component. Set
`RUSTC` to the compiler path if the host does not use the configured rustup
toolchain. The Linux 6.12 tree supplies the starting SoCFPGA configuration
when building from scratch. Downloads and extracted sources are kept under
`downloads/` and `src/`.

Move previous outputs aside before rebuilding the image. The build
reconfigures a rootfs prepared for a different kernel release. Remove
`build/rootfs-rootless-configured` to refresh an existing rootfs for the same release.

The build uses ARM emulation to configure and check Debian userspace, and
checks the partition table, filesystem integrity, bootloader payload, kernel
configuration and boot files. A physical DE0-Nano-SoC boot test verifies the flashed image.
