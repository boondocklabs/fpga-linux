FROM debian:trixie-slim

ENV DEBIAN_FRONTEND=noninteractive

RUN apt-get update && apt-get install -y --no-install-recommends \
    ca-certificates gcc-arm-linux-gnueabihf libc6-dev-armhf-cross \
    gcc-aarch64-linux-gnu libc6-dev-arm64-cross \
    gcc-riscv64-linux-gnu libc6-dev-riscv64-cross \
    mmdebstrap arch-test qemu-user qemu-user-binfmt binfmt-support \
    mtools u-boot-tools device-tree-compiler dosfstools e2fsprogs fdisk \
    bison flex bc libssl-dev libgnutls28-dev libelf-dev python3-dev \
    python3-setuptools python3-pyelftools python3-packaging swig zstd rsync cpio dpkg-dev debhelper \
    clang-19 llvm-19 lld-19 bindgen kmod openssl openssh-client curl git \
    systemd util-linux make gcc g++ pkg-config xz-utils patch

ENV RUSTUP_HOME=/opt/rustup CARGO_HOME=/opt/cargo
ENV PATH="/opt/cargo/bin:${PATH}"
RUN curl -fsSLo /tmp/rustup.sh https://sh.rustup.rs && \
    sh /tmp/rustup.sh -y --no-modify-path --profile minimal --component rust-src,rustfmt && \
    rm /tmp/rustup.sh

COPY rust-project/ /tmp/rust-project/
COPY boards/ /tmp/rust-project/boards/
COPY image-builder/ /tmp/rust-project/image-builder/
RUN cargo build --locked --release --no-default-features --bin fpga-sd-builder --manifest-path /tmp/rust-project/Cargo.toml && \
    install /tmp/rust-project/target/release/fpga-sd-builder /usr/local/bin/fpga-sd-builder && \
    rm -rf /tmp/rust-project
