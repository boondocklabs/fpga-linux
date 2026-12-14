f2s_enabled() {
    [[ -n ${board_gateware_rbf:-} || ( -n ${FPGA_GATEWARE_DIR:-} && $board_boot_flow == socfpga-extlinux ) ]] || return 1
    if [[ -n ${FPGA_GATEWARE_DIR:-} ]]; then
        f2s_rbf="$FPGA_GATEWARE_DIR/litex_hps-compressed.rbf"
        f2s_overlay="$FPGA_GATEWARE_DIR/litex-hps.dtbo"
        f2s_module="$FPGA_GATEWARE_DIR/litex_ddr.ko"
    else
        f2s_rbf="$base/$board_gateware_rbf"
        f2s_overlay="$base/$board_gateware_overlay"
        f2s_module="$base/$board_kernel_output/litex_ddr.ko"
    fi
}

f2s_verify_assets() {
    f2s_enabled || return 1
    if [[ -n ${FPGA_GATEWARE_DIR:-} ]]; then
        test -s "$f2s_rbf" && test -s "$f2s_overlay" && test -s "$f2s_module"
        return
    fi
    # The default driver is compiled with the selected kernel and checked
    # with the kernel artifacts, not as part of the static gateware.
    printf '%s  %s\n' \
        "$board_gateware_rbf_sha256" "$f2s_rbf" \
        "$board_gateware_overlay_sha256" "$f2s_overlay" | sha256sum -c -
}
