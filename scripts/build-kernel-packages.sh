#!/usr/bin/env bash
set -euo pipefail
if [[ $# != 2 ]]; then
    echo "Usage: $0 BOARD OUTPUT_DIRECTORY" >&2
    exit 2
fi
board=$1
output=$(realpath -m "$2")
checkout=$(cd -- "$(dirname -- "$0")/.." && pwd)
context=$(mktemp -d)
trap 'rm -rf "$context"' EXIT
# Keep the source directory owned by the caller. Docker exports files as root,
# but the caller adds the builder source archive after the container exits.
mkdir -p "$context/rust-project" "$output/sources"
cp "$checkout"/{Cargo.toml,Cargo.lock,build.rs} "$context/rust-project/"
cp -R "$checkout/src" "$context/rust-project/"
cp -R "$checkout"/{boards,image-builder} "$context/"
docker build -t fpga-kernel-builder -f "$context/image-builder/Dockerfile.builder" "$context"
docker run --rm --init \
    --mount "type=bind,source=$output,target=/result" \
    --env FPGA_BUILD_JOBS="${FPGA_BUILD_JOBS:-2}" \
    --env FPGA_KERNEL_REVISION \
    fpga-kernel-builder fpga-sd-builder --kernel-only "$board" /result
if python3 - "$checkout/boards/$board/board.toml" <<'PY'
import sys, tomllib
with open(sys.argv[1], 'rb') as stream:
    board = tomllib.load(stream)
sys.exit(0 if board['build']['boot_flow'] == 'agilex5-qspi' else 1)
PY
then
    docker run --rm --init \
        --mount "type=bind,source=$output,target=/result" \
        --env FPGA_BUILD_JOBS="${FPGA_BUILD_JOBS:-2}" \
        fpga-kernel-builder fpga-sd-builder --firmware-only "$board" /result/firmware
fi
git -C "$checkout" archive --format=tar.gz HEAD > "$output/sources/fpga-linux-source.tar.gz"
git -C "$checkout" rev-parse HEAD > "$output/source-commit"
(cd "$output" && sha256sum *.deb > PACKAGES.sha256)
