#!/bin/bash
# Launch the local image builder with progress output.
set -euo pipefail
exec 2>&1
base=$1
output=$2
profile=$3
test -s "$profile"
if [[ -n ${FPGA_GATEWARE_DIR:-} ]]; then
    FPGA_GATEWARE_DIR=$(cd -- "$FPGA_GATEWARE_DIR" && pwd -P)
    export FPGA_GATEWARE_DIR
fi
case $(uname -s) in
    Darwin) exec bash "$base/docker-build.sh" "$base" "$output" "$profile" ;;
    Linux) ;;
    *) echo 'Run the image builder on Debian Linux or macOS with Docker Desktop.'; exit 1 ;;
esac
mkdir -p "$base/build"
exec 9>"$base/build/.image-build.lock"
flock -n 9 || { echo 'Another image build is using this directory.'; exit 1; }
mkdir -p -- "$(dirname -- "$output")"
mkdir -- "$output"
(umask 077; touch "$output/build.log")
export FPGA_BUILD_UI=1 FPGA_BUILD_LOCK_HELD=1
if [[ -n ${4:-} ]]; then
    builder=("$4" "${5:---run-image-builder}")
else
    builder=(fpga-sd-builder)
fi
"${builder[@]}" "$base" "$output" "$profile" 2>&1 | tee "$output/build.log"
