# Build status records consumed by the Ratatui frontend.
build_stage() {
    if [[ ${FPGA_BUILD_UI:-0} == 1 ]]; then
        printf '\n@@fpga\tstage\t%s\t%s\n' "$1" "$2"
    fi
}

build_activity() {
    if [[ ${FPGA_BUILD_UI:-0} == 1 ]]; then
        printf '\n@@fpga\t%s\t%s\n' "${2:-activity}" "$1"
    fi
}

build_download() {
    local name=$1
    shift
    if [[ ${FPGA_BUILD_UI:-0} == 1 ]]; then
        printf '\n@@fpga\tdownload\t%s\n' "$name"
        curl --progress-bar --show-error "$@" || return
        printf '\n@@fpga\tdownload-done\n'
    else
        curl "$@"
    fi
}
