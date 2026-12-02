# FPGA Linux image builder

Build Debian 13 SD images for the Terasic DE0-Nano-SoC and DE10-Nano and the
Adapteva Parallella Zynq-7010 and Zynq-7020. The executable embeds the Linux
build scripts, Docker recipe, and default Terasic gateware. Run it from any
directory with no FPGA boards checkout.

```sh
cargo install --locked --path .
fpga-builder image.fpga-config
```

Tab to Build or Save profile and press Enter. Press Enter on the SSH field to choose a public key. On a Terasic target, press Enter on Gateware to choose the bundled default
or browse for a local bundle. Use Right to open a directory and Enter to
select it. Parallella
uses the runtime FPGA loader.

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
for onboard U-Boot with FAT boot files. Give boards with different kernel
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
