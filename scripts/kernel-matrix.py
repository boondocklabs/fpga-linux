#!/usr/bin/env python3
"""Group board definitions that build identical kernel packages."""

import hashlib
import json
from pathlib import Path
import tomllib


groups = {}
for path in sorted(Path("boards").glob("*/board.toml")):
    board = tomllib.loads(path.read_text())
    settings = board["build"]
    kernel = {
        name: value
        for name, value in settings.items()
        if name.startswith("kernel_")
        or name in ("cross_compile", "debian_arch")
    }
    kernel["litex_ddr"] = "gateware_rbf" in settings
    for name in ("kernel_fragment", "kernel_seed_fragment"):
        if name in kernel:
            kernel[name] = hashlib.sha256(Path(kernel[name]).read_bytes()).hexdigest()
    key = json.dumps(kernel, sort_keys=True)
    groups.setdefault(key, {
        "board": board["id"],
        "arch": settings.get("debian_arch", "armhf"),
        "revision": settings["kernel_revision"],
    })
print(json.dumps({"include": list(groups.values())}))
