#!/bin/bash
set -euo pipefail
base=$1
output=$2
profile=$3

if ! command -v docker >/dev/null || ! docker info >/dev/null 2>&1; then
    echo 'Start Docker Desktop and make sure docker info succeeds before building.' >&2
    exit 1
fi
test -s "$profile"
mkdir -p -- "$(dirname -- "$output")"
(umask 077; mkdir -- "$output")

build_image() (
    cache_id=$(printf '%s' "$base" | shasum -a 256 | cut -c1-20)
    container=
    metadata=$(mktemp -d)
    trap 'status=$?; if [[ -s "$metadata/cid" ]]; then docker rm -f "$(cat "$metadata/cid")" >/dev/null || true; fi; rm -rf "$metadata"; exit "$status"' EXIT
    cp -R "$base/rust-project" "$metadata/rust-project"
    cp -R "$base/boards" "$metadata/boards"
    mkdir "$metadata/image-builder"
    for asset in "$base"/*; do
        case ${asset##*/} in
            boards|rust-project|build|downloads|src|logs|output*|authorized_keys|*.profile|*.fpga-config|board-settings.sh) continue ;;
        esac
        if [[ -f $asset || ${asset##*/} == examples ]]; then
            cp -R "$asset" "$metadata/image-builder/"
        fi
    done
    cp "$base/Dockerfile.builder" "$metadata/Dockerfile.builder"
    image_key=$(
        cd "$metadata"
        find rust-project boards image-builder Dockerfile.builder -type f -print0 |
            xargs -0 shasum -a 256 |
            LC_ALL=C sort |
            shasum -a 256 | cut -c1-32
    )
    image="fpga-sd-image-builder:trixie-$image_key"
    if docker image inspect "$image" >/dev/null 2>&1; then
        echo "Reusing Debian Docker builder $image"
    else
        echo "Preparing Debian Docker builder $image"
        docker build --progress=plain -t "$image" -f "$metadata/Dockerfile.builder" "$metadata"
    fi
    mounts=(--mount "type=bind,source=$base,target=/checkout,readonly"
                  --mount "type=volume,source=fpga-sd-image-$cache_id,target=/work")
    if [[ -n ${FPGA_GATEWARE_DIR:-} ]]; then
        mounts+=(--mount "type=bind,source=$FPGA_GATEWARE_DIR,target=/custom-gateware,readonly"
                 --env FPGA_GATEWARE_DIR=/custom-gateware)
    fi
    docker create --cidfile "$metadata/cid" --privileged --init "${mounts[@]}" \
        "$image" bash /checkout/docker-entrypoint.sh >/dev/null
    container=$(cat "$metadata/cid")
    docker cp "$profile" "$container:/image.profile"
    docker start --attach "$container"
    test "$(docker inspect --format '{{.State.ExitCode}}' "$container")" = 0
    echo 'Copying verified build outputs to macOS'
    docker cp "$container:/result/." "$output/"
)

build_image 2>&1 | tee "$output/build.log"
