#!/usr/bin/env python3
"""Select and pin a newer 6.18 LTS release from kernel.org metadata."""

import argparse
import json
import re
import sys
import tomllib
from pathlib import Path

VERSION = re.compile(r"6\.18\.(0|[1-9][0-9]*)")
SHA256 = re.compile(r"[0-9a-f]{64}")


def patch_number(version):
    match = VERSION.fullmatch(version) if isinstance(version, str) else None
    if match is None:
        raise ValueError(f"not a 6.18 patch version: {version!r}")
    return int(match[1])


def latest_version(feed):
    versions = [
        r["version"]
        for r in feed["releases"]
        if r.get("moniker") == "longterm"
        and r.get("iseol") is False
        and VERSION.fullmatch(r.get("version", ""))
    ]
    if not versions:
        raise ValueError("no supported 6.18 LTS release in kernel.org feed")
    return max(versions, key=patch_number)


def release_checksum(checksums, version):
    name = f"linux-{version}.tar.xz"
    matches = [
        fields[0]
        for line in checksums.splitlines()
        if len(fields := line.split()) == 2 and fields[1] == name
    ]
    if len(matches) != 1 or not SHA256.fullmatch(matches[0]):
        raise ValueError(f"expected one valid upstream checksum for {name}")
    return matches[0]


def plan(boards, feed):
    pins = []
    for path in sorted(boards.glob("*/board.toml")):
        text = path.read_text()
        build = tomllib.loads(text)["build"]
        # Vendor trees have their own commits, versions and archive checksums.
        # Replacing those pins with a kernel.org release would break the build.
        if "kernel_url" in build:
            continue
        version, digest = build["kernel_version"], build["kernel_sha256"]
        patch_number(version)
        if not SHA256.fullmatch(digest):
            raise ValueError(f"{path}: invalid kernel checksum")
        pins.append((path, text, version, digest))
    if not pins or len({(version, digest) for _, _, version, digest in pins}) != 1:
        raise ValueError("all upstream board configurations must agree on the 6.18 LTS pin")
    latest = latest_version(feed)
    current = pins[0][2]
    return pins, latest if patch_number(latest) > patch_number(current) else ""


def apply(pins, version, digest):
    updates = []
    for path, text, previous, previous_digest in pins:
        for key, old, new in (
            ("kernel_version", previous, version),
            ("kernel_sha256", previous_digest, digest),
        ):
            pattern = rf'(?m)^({key}\s*=\s*)"{re.escape(old)}"([ \t]*(?:#.*)?)$'
            text, count = re.subn(pattern, rf'\g<1>"{new}"\2', text)
            if count != 1:
                raise ValueError(f"{path}: could not replace exactly one {key}")
        build = tomllib.loads(text)["build"]
        if (build["kernel_version"], build["kernel_sha256"]) != (version, digest):
            raise ValueError(f"{path}: invalid generated pin")
        updates.append((path, text))
    for path, text in updates:
        path.write_text(text)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--releases", type=Path, required=True)
    parser.add_argument("--boards", type=Path, default=Path("boards"))
    parser.add_argument("--checksums", type=Path, help="Apply the update using upstream SHA-256 sums")
    args = parser.parse_args()
    try:
        pins, version = plan(args.boards, json.loads(args.releases.read_text()))
        if not version:
            print(f"Already current at {pins[0][2]}; no kernel bump.", file=sys.stderr)
            return
        if args.checksums:
            apply(pins, version, release_checksum(args.checksums.read_text(), version))
        print(version)
    except (KeyError, TypeError, ValueError, OSError) as exc:
        parser.exit(1, f"Kernel update failed: {exc}\n")


if __name__ == "__main__":
    main()
