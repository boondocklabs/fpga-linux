# FPGA Linux image builder

Build and configure Debian 13 SD cards for FPGA boards from a terminal
interface. Choose a board, set up your account and SSH access, build an
image, and write it to an SD card. The tool includes the board definitions,
image builder, and bundled DE0-Nano-SoC/DE10-Nano gateware.

## Target support

All targets use Debian 13 and a custom kernel with Rust support enabled.

| Target | Profile ID | Debian architecture | Boot firmware | FPGA support | Validation |
| --- | --- | --- | --- | --- | --- |
| Terasic DE0-Nano-SoC | [`de0-nano-soc`](boards/de0-nano-soc/board.toml) | `armhf` (ARMv7) | Built SD SPL and U-Boot | Bundled 100 MHz LiteX, 256-bit FPGA-to-SDRAM read/write, runtime loader | Boot and FPGA/DDR tested |
| Terasic DE10-Nano | [`de10-nano`](boards/de10-nano/board.toml) | `armhf` (ARMv7) | Built SD SPL and U-Boot | Bundled 100 MHz LiteX, 256-bit FPGA-to-SDRAM read/write, runtime loader | Boot and FPGA/DDR tested |
| Terasic DE25-Nano | [`de25-nano`](boards/de25-nano/README.md) | `arm64` (AArch64) | Matching QSPI HPS SPL required; builds Trusted Firmware and SD U-Boot FIT | Vendor HPS design required; FPGA manager enabled | Kernel/firmware builds tested; hardware boot pending |
| Adapteva Parallella Zynq-7010 | [`parallella-z7010`](boards/parallella-z7010/board.toml) | `armhf` (ARMv7) | Existing QSPI U-Boot | Zynq FPGA manager and runtime loader | Boot, Linux FPGA loading, and eLink tested |
| Adapteva Parallella Zynq-7020 | [`parallella-z7020`](boards/parallella-z7020/board.toml) | `armhf` (ARMv7) | Existing QSPI U-Boot | Zynq FPGA manager and runtime loader | Shared Zynq image flow; separate 7020 hardware verification pending |
| LiteX RISC-V softcore | [`litex-riscv64`](boards/litex-riscv64/README.md) | `riscv64` (RV64) | LiteX BIOS and supplied OpenSBI/DTB boot bundle; native SD required | User-supplied Linux-capable RV64/MMU gateware | Generic target; SD hardware boot validation pending |

The DE25-Nano uses a separately pinned vendor kernel. Other targets follow
the scheduled upstream 6.18 LTS updates. See the linked board definitions
and guides for configuration and boot prerequisites.

## Download and run

Download the archive for your operating system and CPU from
[GitHub Releases](https://github.com/boondocklabs/fpga-linux/releases), along
with its matching `.tar.gz.sha256` file. Verify it in the download directory:

```sh
shasum -a 256 -c <archive>.tar.gz.sha256
```

Extract the archive, open the extracted directory, and launch the TUI:

```sh
./fpga-builder
```

- **macOS:** Start Docker Desktop before building images. Intel and Apple
  Silicon binaries are available.
- **Linux:** Binaries require glibc 2.39 or newer. Install the
  [image build dependencies and target emulation](image-builder/README.md#updates-and-rebuilding)
  before building an image. The builder also runs in a Linux guest under QEMU.
- **Both:** The TUI needs `openssl` for password hashing and `ssh-keygen` for
  SSH public keys. An internet connection is required to download sources
  and Debian packages. Use an SD card of at least 8 GB.

On macOS, install OpenSSL 3 with Homebrew if needed and put it on your PATH:

```sh
brew install openssl@3
export PATH="$(brew --prefix openssl@3)/bin:$PATH"
```

To install both command-line tools from source, use a current stable Rust
toolchain:

```sh
git clone https://github.com/boondocklabs/fpga-linux.git
cd fpga-linux
cargo install --locked --path .
fpga-builder
```

## Configure and build an image

1. Press **Enter** on **Board** to choose a target.
2. Set the hostname, username, and password. The username defaults to your
   current local user. Optionally enable a separate root password.
3. Press **Enter** on the SSH key field to select a `.pub` file from
   `~/.ssh`. With a key configured, SSH uses key authentication; otherwise
   it accepts the account password. Local console login uses the password.
4. Choose gateware when applicable. DE0-Nano-SoC and DE10-Nano include a
   default LiteX bundle and can use a local bundle directory. LiteX RV64
   requires a [boot bundle for your SoC](boards/litex-riscv64/README.md).
   Check the [DE25-Nano prerequisites](boards/de25-nano/README.md) before
   building for Agilex 5.
5. Tab to **Build** and press **Enter**. The progress screen shows build
   stages, download progress, and logs. The output directory contains the
   `.img.zst` image, checksums, and `build.log`.

Use **Save profile** to choose a location and filename for a `.fpga-config`
file, and **Load profile** to open one. Profiles contain password hashes
and may include an SSH public key; keep them private. A custom gateware
selection must be chosen again when loading a profile.

Build from a saved profile without opening the configuration form:

```sh
./fpga-builder --build --output "$HOME/fpga-image-output" image.fpga-config
```

Choose a new output directory for each build. Downloaded sources and build
artifacts are cached for reuse. On macOS, subsequent builds reuse the Docker
builder image when its inputs match.

The standalone image builder installed from source accepts the same profile:

```sh
fpga-sd-builder image.fpga-config "$HOME/fpga-image-output"
```

## Write the SD card

On macOS, select **Write SD Card** in the TUI. Choose a built `.img` or
`.img.zst`, select the detected card, and check its device path and capacity.
Press **W** to confirm the overwrite. macOS may request your administrator
password. The TUI shows write progress and reads the image back to verify
its SHA-256. Compressed images need temporary space for the raw image.

For Linux or manual flashing, follow the
[SD card writing instructions](image-builder/README.md#write-an-sd-card).
Writing an image replaces the card's contents.

## First boot and SSH

Insert the card, connect Ethernet, and power on the board using the boot
setup listed in the target table. From a computer on the same LAN, connect
with the username and hostname you chose:

```sh
ssh USER@HOSTNAME.local
```

You can also use the board's DHCP address. SSH host keys and the machine ID
are generated on first boot. The configured user has passwordless `sudo`;
SSH root login is disabled. The serial console uses 115200 baud, 8N1,
without flow control.

The root filesystem expands to fill the card on first boot. Check its size
with `df -h /`; check expansion logs with
`journalctl -u expand-rootfs.service`.

## Kernel updates

Prebuilt custom kernels are available through the signed APT repository.
On the board, add the repository key and package source:

```sh
sudo apt update
sudo apt install curl ca-certificates
curl -fsSL https://boondocklabs.github.io/fpga-linux/archive-keyring.gpg |
  sudo tee /usr/share/keyrings/fpga-linux.gpg >/dev/null
echo "deb [signed-by=/usr/share/keyrings/fpga-linux.gpg] https://boondocklabs.github.io/fpga-linux trixie main" |
  sudo tee /etc/apt/sources.list.d/fpga-linux.list
sudo apt update
```

The public key fingerprint is
`5638D1435A05AA4AE804FAADC2A64B6412E1EF9F`.
The [public key](apt/archive-keyring.gpg) is also available in this repository.
Verify the downloaded key against this fingerprint before trusting it.

Find available kernels with `apt-cache search '^linux-image-6\.18\.'` and
install the package with the suffix for your board:

- `-de10-nano-rust` for DE0-Nano-SoC and DE10-Nano.
- `-parallella-rust-fpga` for either Parallella variant.
- `-de25-nano-rust` for DE25-Nano.
- `-litex-riscv64` for LiteX RV64.

Install the corresponding `linux-headers-` package if you compile modules.
Image boot hooks refresh Terasic and Parallella boot files after kernel
updates. LiteX boot bundles need regeneration. The separate `dtbocfg` and
LiteX DDR modules must match the running kernel; APT does not install those
loose modules automatically.

## More information

- [Image builder and runtime FPGA loading guide](image-builder/README.md)
- [DE25-Nano boot requirements](boards/de25-nano/README.md)
- [LiteX RV64 boot bundles](boards/litex-riscv64/README.md)
- [Maintainer guide](docs/MAINTAINING.md) for adding boards and managing builds

## License

Original builder and TUI code uses [BSD-2-Clause](LICENSE). Bundled
components retain their licenses; see the
[third-party notices and binary provenance](THIRD_PARTY.md).
