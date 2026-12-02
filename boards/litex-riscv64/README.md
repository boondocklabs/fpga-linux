# Debian 13 for LiteX RISC-V

Select **LiteX RISC-V (RV64)** and choose the boot bundle in the Gateware
picker. The command-line builder accepts the same bundle:

```sh
FPGA_GATEWARE_DIR=/path/to/boot-bundle fpga-sd-builder image.fpga-config /path/to/output
```

The profile must select `litex-riscv64`. Native Linux builds need
`gcc-riscv64-linux-gnu` and the ability to run `riscv64` userspace
(`qemu-riscv64` through binfmt on other CPUs). The Docker builder includes
these tools.

The SoC needs a Linux-capable RV64 core with an MMU and Debian's RVA20
userspace baseline, DRAM, LiteUART, and native LiteSDCard. Use, for example,
a suitably configured VexiiRiscv `debian` variant. Program the corresponding
gateware in the FPGA and enable FAT SD boot in its LiteX BIOS. The RV32
VexRiscv SMP designs use a different userspace.

Place these files in the boot bundle directory:

- `soc.dtb` from the exact gateware build, including its CPU, memory, timer,
  interrupt controller, LiteUART and native LiteSDCard nodes.
- `fw_jump.bin` built for that target. Its text and next-stage addresses must
  match `opensbi_address` and `kernel_address`. OpenSBI must accept the FDT
  pointer from the BIOS in `a1`. The generated manifest supplies hart ID zero.
  With OpenSBI v1.7's generic platform, pass `FW_JUMP_FDT_OFFSET= FW_PAYLOAD=n`
  to use this pointer instead of the generic platform's fixed offset.
- `boot.toml` with physical RAM and BIOS load addresses. For example, for
  a single-hart system with 256 MiB at `0x40000000`, an OpenSBI linked at
  `0x40f00000`, and a jump address of `0x41200000`:

  ```toml
  ram_base = 0x40000000
  ram_size = 0x10000000
  opensbi_address = 0x40f00000
  kernel_address = 0x41200000
  dtb_address = 0x44000000
  ```

Write the output image to an SD card. The first partition contains
`boot.json`, OpenSBI, the raw Linux `Image`, and the patched DTB. The
kernel mounts partition two directly and expands it on first boot.
With the card installed, use the BIOS `sdcardboot` command if the BIOS
does not boot it automatically. The Linux console uses `ttyLXU0` at
115200 baud. Kernel updates require regenerating the boot files.
