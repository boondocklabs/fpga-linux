# Maintaining FPGA Linux

For installation and image building, see the [user README](../README.md).

## Build and publication workflows

The [TUI workflow](../.github/workflows/tui.yml) runs tests and builds native
Linux and macOS binaries for x86-64 and ARM64. Its downloadable Actions
artifacts are retained for 30 days.

The [kernel workflow](../.github/workflows/kernels.yml) builds on relevant
pushes to `main`, pull requests, and manual dispatch. Matching board kernel
definitions are grouped into build families. Each run adds a
`+ciRUN.ATTEMPT` Debian package revision. Agilex 5 builds also export the
board's Trusted Firmware and U-Boot artifacts, with source archives.

The scheduled job checks kernel.org daily for a newer upstream 6.18 LTS
release. It pins the version and archive SHA-256, builds all kernel families
and matching modules, and signs the package repository. Only a successful
candidate advances `main` and deploys to Pages. The DE25-Nano vendor tree
keeps its own source, version, and checksum pins.

Manual dispatch supports:

- **build:** Build the current pins and publish successful `main` builds.
- **check:** Preview an upstream update without building, committing, or publishing.
- **update:** Build and publish a newer upstream candidate when one exists.

The publication job uses the repository's configured `APT_GPG_PRIVATE_KEY`
secret. Its fingerprint must match `apt/signing-key-fingerprint.txt`.
The public key is tracked in `apt/archive-keyring.gpg` and exported to Pages.

Pages serves the latest complete publication. Source archives are shared
under `sources/upstream/`; each family's `SOURCES.sha256` lists its archives.
Board settings, generated kernel configuration, source commit, and matching
out-of-tree modules are published alongside them. The loose modules are
separate from the APT kernel packages.

## Board definitions

Each target lives in `boards/<board-id>/board.toml`. Keep its kernel
fragments, boot configuration, default gateware, and any gateware source
in that directory. Paths in `[build]` are relative to the embedded bundle
root. `build.rs` embeds the board directories and generates board settings
when compiling the tools.

To add a target using an existing boot flow, copy a board directory, set its
ID to the directory name, and update its settings and assets. Give different
kernel configurations distinct package suffixes and cache paths. Available
boot flows are:

| Boot flow | Use |
| --- | --- |
| `socfpga-extlinux` | Cyclone V SD SPL/U-Boot and extlinux |
| `qspi-uenv` | Parallella onboard QSPI U-Boot with SD boot files |
| `agilex5-qspi` | Agilex 5 QSPI SPL loading an SD U-Boot FIT and ARM64 Linux |
| `litex-bios` | LiteX BIOS, OpenSBI, and a supplied RV64 boot bundle |

A new boot flow needs an implementation in the shared
[Rust builder](../src/builder/). A custom `kernel_url` marks a vendor source
pin that the scheduled upstream updater leaves unchanged.

## Component builds

In a prepared Linux build environment:

```sh
fpga-sd-builder --kernel-only parallella-z7020 /path/to/kernel-output
fpga-sd-builder --firmware-only de25-nano /path/to/firmware-output
```

`FPGA_BUILD_JOBS` controls compiler parallelism. `FPGA_KERNEL_REVISION`
overrides the Debian revision for kernel-only builds. The TUI's `--base DIR`
option selects an extracted build bundle for development.

Run `cargo test --locked --all-targets` and
`python3 scripts/test-update-kernel.py` for library and updater checks.
`scripts/test-apt-repo.sh` checks signed indexes and shared source manifests
with disposable packages and a temporary signing key. It needs Linux APT
repository tools and GnuPG.
