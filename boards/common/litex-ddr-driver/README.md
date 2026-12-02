# LiteX HPS DDR driver source

This GPL-2.0 driver accompanies the prebuilt Terasic `litex_ddr.ko` files.
It was imported from `cyclonev-soc/hps-litex/linux/ddr-driver`.
The board definitions pin the prebuilt modules' SHA-256 values.

Build against the matching prepared ARM kernel tree, using the Rust toolchain
selected for that kernel:

```sh
make -C /path/to/prepared/kernel ARCH=arm LLVM=-19 +  CROSS_COMPILE=arm-linux-gnueabihf- +  RUSTC="$(rustup which --toolchain stable rustc)" +  M="$PWD" modules
```

The current bundles target Linux 6.18.62. Board kernel fragments and
the Rust kernel build procedure are included in this repository.
The binary imports have not been reproduced byte for byte from this copy.
