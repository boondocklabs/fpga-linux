# LiteX HPS DDR driver source

This GPL-2.0 driver was imported from `cyclonev-soc/hps-litex/linux/ddr-driver`.
The image builder compiles it using the same kernel tree, configuration,
and toolchain as the Terasic kernel packages. The resulting module's
release is checked during both the kernel build and image assembly.

For a manual build, use the matching prepared ARM kernel tree:

```sh
make -C /path/to/prepared/kernel ARCH=arm LLVM=-19 \
  CROSS_COMPILE=arm-linux-gnueabihf- \
  RUSTC="$(rustup which --toolchain stable rustc)" M="$PWD" modules
```
