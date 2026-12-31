# FPGA Linux image builder

Build Debian 13 SD images for the Terasic DE0-Nano-SoC, DE10-Nano, and DE25-Nano, and the
Adapteva Parallella Zynq-7010 and Zynq-7020, and Linux-capable LiteX RV64
softcores. The executable embeds the Linux
build scripts, Docker recipe, and default Terasic gateware. Run it from any
directory with no FPGA boards checkout.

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

## Getting started

```sh
cargo install --locked --path .
fpga-builder image.fpga-config
```

Prebuilt TUI binaries are available from
[GitHub Releases](https://github.com/boondocklabs/fpga-linux/releases) for Linux
and macOS on x86-64 and ARM64. Download a `.tar.gz` and its matching
`.tar.gz.sha256`, then run `shasum -a 256 -c <archive>.tar.gz.sha256` in the
download directory. Extract the verified archive and run `./fpga-builder`
inside the extracted directory. Each archive includes embedded board assets,
license notices, and a `BUILD.txt` identifying the source commit and target.
Linux binaries require glibc 2.39 or newer. macOS image builds require Docker
Desktop.

For unreleased builds, see
[Build TUI binaries](https://github.com/boondocklabs/fpga-linux/actions/workflows/tui.yml).
Those workflow artifacts expire after 30 days.

Tab to Build or Save profile and press Enter. Press Enter on the SSH field to choose a public key. On a Terasic target, press Enter on Gateware to choose the bundled default
or browse for a local bundle. Use Right to open a directory and Enter to
select it. Parallella
uses the runtime FPGA loader.

For the ARM64 Agilex 5 target, see the [DE25-Nano board guide](boards/de25-nano/README.md)
for the required QSPI HPS firmware and boot flow.

For Linux-capable LiteX RV64 softcores, select **LiteX RISC-V (RV64)** and
provide the [LiteX boot bundle](boards/litex-riscv64/README.md) for your gateware.

The [Rust image builder](src/builder/) reads the selected
profile and board TOML. It configures the kernel, stages Debian and the
selected gateware, and assembles the SD image using the standard Linux
filesystem tools. The same builder runs on native Linux, in a Linux
guest under QEMU, or in Docker Desktop on macOS. On Linux and in a QEMU
guest, install the [build dependencies and ARM emulation](image-builder/README.md#updates-and-rebuilding).
On macOS, start Docker Desktop. The launcher reuses an existing Docker
builder image when its inputs match and creates a fresh container for each
profile. The Docker volume retains downloaded sources and build artifacts.
Internet access is used to download the toolchain, kernel sources and Debian
packages. The build cache is separate from the image output.

## Kernel packages and APT repository

The [kernel workflow](.github/workflows/kernels.yml) builds on pushes to
`main`, pull requests, and manual dispatch. It checks kernel.org daily for
a newer upstream **6.18 LTS** release, without changing Debian userspace
or switching kernel series. It groups matching board kernel
definitions, then builds Linux image and header packages for Cyclone V SoC,
Agilex 5 DE25-Nano, Parallella, and LiteX RV64. Each run adds a `+ciRUN.ATTEMPT` Debian revision.
Pull requests upload build artifacts. Successful `main` builds sign and deploy
the complete package set to GitHub Pages.

The scheduled run pins the upstream version and tarball SHA-256, then builds
all kernel families, including the matching Terasic LiteX DDR module.
The DE25-Nano vendor kernel keeps its own version and checksum pins; the
scheduled upstream updater leaves those pins unchanged.
It advances `main` only after the builds and repository signing succeed,
then deploys the tested packages. A failed check leaves the old pin in place.
Use manual dispatch's `check` mode to preview a candidate without building,
writing to `main`, or publishing.

Enable **Settings → Pages → GitHub Actions** and configure the repository
secret `APT_GPG_PRIVATE_KEY` with an ASCII-armored, passphrase-free OpenPGP
signing private key, as in `debian-tegra`. Keep this key stable so installed
clients continue to trust new publications. The workflow exports its public
key and fingerprint alongside the repository. Signing credentials are used
only after all kernel builds succeed.

On the board, install the repository key and source:

```sh
curl -fsSL https://boondocklabs.github.io/fpga-linux/archive-keyring.gpg |
  sudo tee /usr/share/keyrings/fpga-linux.gpg >/dev/null
echo "deb [signed-by=/usr/share/keyrings/fpga-linux.gpg] https://boondocklabs.github.io/fpga-linux trixie main" |
  sudo tee /etc/apt/sources.list.d/fpga-linux.list
sudo apt update
```

The signing key fingerprint is `5638D1435A05AA4AE804FAADC2A64B6412E1EF9F`.
The [public key](apt/archive-keyring.gpg) is also tracked in this repository.
Verify the downloaded key against this fingerprint before trusting it.
Find the current versioned package with `apt-cache search '^linux-image-6\.18\.'`.
Choose the `-de10-nano-rust` suffix for DE0-Nano-SoC and DE10-Nano,
`-parallella-rust-fpga` for Parallella, `-de25-nano-rust` for DE25-Nano
(arm64), or `-litex-riscv64` for LiteX RV64.
Install the corresponding `linux-headers-` package when compiling modules. Existing SD image boot hooks
update Terasic and Parallella boot files. LiteX boot bundles need regeneration
after an update.

Pages serves the latest complete successful publication. Package artifacts
are retained in Actions for 30 days. Exact kernel source archives, board
settings, generated kernel configuration, and the builder source revision
are published under `sources/` with checksums, alongside the matching
out-of-tree modules. APT does not install those loose modules automatically.
Shared source archives are stored once under `sources/upstream/`; each
kernel family's `SOURCES.sha256` identifies its corresponding archives.

To build just the kernel locally in the prepared Linux build environment:

```sh
fpga-sd-builder --kernel-only parallella-z7020 /path/to/kernel-output
```

`FPGA_BUILD_JOBS` controls compiler parallelism. `FPGA_KERNEL_REVISION`
overrides the Debian revision for kernel-only builds.

To build from an existing profile:

```sh
fpga-sd-builder image.fpga-config "$HOME/fpga-image-output"
```

Use `--base DIR` to override the embedded scripts for development. See the
[image builder guide](image-builder/README.md) for flashing and boot details.

## Write an SD card on macOS

Tab to **Write SD Card** and choose a built `.img` or `.img.zst`. Select
the card, check its device path and capacity, then press **W** to confirm
the overwrite. macOS may prompt for your administrator password. The TUI
shows progress while writing and while reading back the image to verify
its SHA-256. Compressed images use temporary space for the full raw image.

## Board definitions

Each target has a `boards/<board-id>/board.toml` definition. Keep the
board's kernel configuration fragments, U-Boot command or environment
files, and default gateware in that directory. Paths in `[build]` are
relative to the embedded bundle root. The executable embeds the board
directories and generates the shell settings from the TOML at compile time.

To add a board that uses an existing boot flow, copy a board directory,
set its ID to the new directory name, and update its build settings and
assets. Gateware source may live alongside the prebuilt files. Choose `socfpga-extlinux` for an SD card SPL/U-Boot or `qspi-uenv`
for onboard U-Boot with FAT boot files, or `agilex5-qspi` for an Agilex 5
QSPI SPL loading an SD-resident U-Boot FIT and ARM64 Linux. Give boards with different kernel
configurations distinct kernel package and cache settings. A new boot flow
requires an implementation in the shared builder.

## Profiles

Use **Save profile** to browse to a directory, then press Tab to edit the
filename and Enter to save. Save appends `.fpga-config` when needed.
**Load profile** shows directories and `.fpga-config` files. To load an older
profile through the picker, rename it with the new extension. A custom gateware directory is a build
selection and is not stored in the profile.

Profiles contain password hashes and may contain SSH public keys. Generated
profiles, images, logs, and build caches are excluded from Git. Keep those
files private when sharing build output.

## Licensing

Original builder and TUI code uses [BSD-2-Clause](LICENSE). Bundled components
retain their licenses. See [third-party notices and binary provenance](THIRD_PARTY.md).
