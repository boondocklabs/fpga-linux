# Third-party components

Original builder and TUI code is licensed under BSD-2-Clause. The following
components retain their own licenses.

- `image-builder/f2s-boot.c` declares GPL-2.0-or-later.
- `boards/*/gateware/litex_ddr.ko` declares GPL. The driver source and
  Makefile are supplied in `boards/common/litex-ddr-driver/`, with its
  GPL-2.0 SPDX notice preserved. See `LICENSES/GPL-2.0.txt`.
- The Terasic gateware uses LiteX, LiteX-Boards, and Migen. Their notices are
  preserved in `LICENSES/LiteX.txt`, `LICENSES/LiteX-Boards.txt`, and
  `LICENSES/Migen.txt`. The board TOML files record the binary checksums.
- The builder downloads the Linux kernel, U-Boot, dtbocfg, Debian packages,
  and toolchains from their upstream sources. These components retain their
  upstream licenses. Kernel source URLs and checksums are in the board
  definitions. The dtbocfg source revision and local patch are in the builder.
  Distributing generated images or executables with embedded components
  requires preserving the applicable notices and source availability.
- Rust dependencies and their versions are listed in `Cargo.lock`.

The existing prebuilt Terasic gateware was imported from the companion
`cyclonev-soc/hps-litex` project. Its complete FPGA source and build environment
have not been imported here. The included driver source has not been rebuilt
to demonstrate byte-for-byte correspondence with the prebuilt module.
Review these binary provenance and source-distribution details before
publishing binaries or redistributing the bundled module.
