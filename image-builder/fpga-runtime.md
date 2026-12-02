# Runtime FPGA programming on DE10-Nano

Use a full, unencrypted Cyclone V .rbf for your DE10-Nano. Its HPS interfaces,
SDRAM, pins and clocks must agree with the standard DE10-Nano bootloader
handoff. This loader does not replace that handoff or reconfigure the HPS.

Stop applications and DMA using FPGA peripherals, then run:

    sudo fpga-load /path/to/design.rbf
    sudo fpga-load --status

The loader validates input before removing the previous managed design.
Kernel FPGA-region sequencing isolates the three HPS/FPGA bridges, programs
the FPGA through the firmware loader, and re-enables bridges after success.
On a programming failure the previous design is not automatically restored.
Check dmesg before retrying.

For peripherals, copy the example from
/usr/share/doc/de10-fpga-loader/examples/fpga-peripherals.dts and add the
exact devices/registers/interrupts for your design. Then:

    dtc -@ -I dts -O dtb -o design.dtbo design.dts
    sudo fpga-load --overlay design.dtbo design.rbf

The DTBO must have exactly one fragment@0 with target-path pointing to
/soc/base_fpga_region. Put devices inside its __overlay__. External labels
can reference the base tree symbols. The loader supplies firmware-name and
three fpga-bridges phandles. Partial, encrypted and external configurations
are rejected. Device removal unregisters drivers; stop applications/DMA
first and use drivers supporting removal. Essential HPS devices, root
storage and the console must not be in a removable FPGA overlay.

Validate without changing hardware:

    sudo fpga-load --dry-run --overlay design.dtbo design.rbf

Without --overlay, only programming/bridge management happens; no Linux
peripheral devices are added. To remove devices and isolate bridges:

    sudo fpga-load --unload

Unloading does not erase FPGA configuration. No runtime bitstream is
automatically loaded after reboot by this image.

Base DT bridge drivers are registered with bridge-enable=0, initially
isolating lightweight HPS-to-FPGA, HPS-to-FPGA and FPGA-to-HPS.
FPGA-to-SDRAM remains disabled and needs design-specific handoff/configuration.

The pinned dtbocfg module has local fixes for error propagation,
failed-overlay cleanup and serialized attribute access. It loads at boot;
the CLI mounts configfs on demand. Use fpga-load rather than raw configfs
operations. Unmanaged overlays block replacement/removal. The CLI removes
its configfs directory only after the kernel confirms deactivation.

Cached RBF files: /lib/firmware/fpga-load/ (old hashes can be removed when
unused). Active metadata: /run/fpga-load/. The module package depends on the
exact image kernel build. Rebuild the module and package after a kernel change. Upstream
source/license, commit identifier and patch are in the documentation directory.

Omit fpga-bridges from supplied overlays; the loader provides the bridge list.
Dry-run checks file type/size and device-tree consistency; only programming
on the real FPGA can validate that the RBF matches the hardware.
