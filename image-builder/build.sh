#!/bin/bash
# Compatibility entry point for scripts using BASE OUTPUT PROFILE.
set -euo pipefail
base=${1:-$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)}
output=${2:-"$base/output"}
profile=${3:?Pass an image profile}
exec fpga-sd-builder "$base" "$output" "$profile"
