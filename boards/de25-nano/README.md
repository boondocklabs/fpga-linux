# Terasic DE25-Nano

Select **Terasic DE25-Nano (Agilex 5)** in the TUI, or use `de25-nano`
as the first line of a `.fpga-config` profile. The builder produces
`de25-nano-debian13-arm64.img.zst` with Debian 13 ARM64, SSH, Avahi,
DHCP retry, first-boot filesystem expansion, and the configured account.
The serial console is `ttyS0` at 115200 baud.

This target is under development and has not been boot-tested on a DE25-Nano.

## Boot firmware prerequisite

Agilex 5 starts the HPS through a board-specific SDM/QSPI FPGA image containing
HPS handoff and SPL. An SD card alone cannot replace this initial firmware.
Use the DE25-Nano hardware design and QSPI firmware corresponding to the
vendor software release below. The builder does not program QSPI or generate
a `.sof`/`.jic` file, and it does not bundle a DE10-Nano bitstream.

The builder compiles Trusted Firmware BL31 and U-Boot for this board. The
SD FAT partition contains `u-boot.itb`, `Image`, `initrd.img`,
`socfpga_agilex5_de25_nano.dtb`, and `extlinux/extlinux.conf`. The QSPI SPL
must be configured to load `u-boot.itb` from FAT partition 1. U-Boot then
loads the Debian kernel and initramfs through extlinux. The ext4 root is
partition 2. There is no Cyclone V SPL partition.

The output also includes `u-boot-spl-dtb.hex`, `bl31.bin`, and `u-boot.config`.
For a new QSPI image, incorporate that SPL into the matching DE25-Nano HPS
hardware project using Quartus, as described in the vendor guide. Use the
correct board hardware revision and memory handoff. Flashing requires a
separate, explicit operation with the board attached.

## Source versions

The board TOML pins source commits and archive SHA-256 checksums from
Altera's `QPDS26.3_REL_BASELINE_PR` release:

- Linux SoCFPGA 6.18.37, with the vendor DE25-Nano device tree.
- Arm Trusted Firmware 2.15.0, platform `agilex5`.
- U-Boot SoCFPGA 2026.07, `socfpga_agilex5_de25_nano_defconfig`.

`kernel.config` enables Rust and the `rust_minimal` sample module, SD,
Ethernet, USB, and the firmware-mediated FPGA manager. The existing managed
`fpga-load` utility is for Cyclone V and Zynq and is not installed on this
target. Runtime reconfiguration needs an Agilex-specific hardware design
and overlay workflow.

Kernel updates refresh the raw ARM64 boot files through
`agilex5-update-boot`. They do not overwrite the QSPI firmware.

In a prepared Linux build environment, these commands build individual
components without making a root filesystem:

```sh
fpga-sd-builder --kernel-only de25-nano /path/to/kernel-output
fpga-sd-builder --firmware-only de25-nano /path/to/firmware-output
```

References:

- [Altera DE25-Nano Linux boot guide, release 26.3](https://altera-fpga.github.io/rel-26.3/embedded-designs/agilex-5/terasic/de25-nano/boot-examples/ug-linux-boot-de25-nano/)
- [Terasic DE25-Nano resources and hardware revisions](https://www.terasic.com.tw/cgi-bin/page/archive.pl?CategoryNo=123&Language=English&No=1384&PartNo=4)
