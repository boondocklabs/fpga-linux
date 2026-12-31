#!/usr/bin/env python3
"""Offline fixtures for scheduled release selection and pin updates."""

import importlib.util
from pathlib import Path
import tempfile
import unittest

spec = importlib.util.spec_from_file_location(
    "update_kernel", Path(__file__).with_name("update-kernel.py")
)
updater = importlib.util.module_from_spec(spec)
spec.loader.exec_module(updater)


def release(version, moniker="longterm", eol=False):
    return {"version": version, "moniker": moniker, "iseol": eol}


class UpdateKernel(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.boards = Path(folder.name)
        self.digest = "a" * 64
        self.replacement = "b" * 64
        self.paths = [self.board("terasic"), self.board("parallella"), self.board("litex")]

    def board(self, board):
        path = self.boards / board / "board.toml"
        path.parent.mkdir()
        path.write_text(
            f'id = "{board}"\n[build]\n'
            f'kernel_version = "6.18.99" # keep this comment\n'
            f'kernel_sha256 = "{self.digest}"\n'
            'kernel_suffix = "-custom"\n'
        )
        return path

    def test_select_and_apply(self):
        feed = {"releases": [
            release("6.18.100-rc1"),
            release("6.18.999", "review"),
            release("6.18.999", eol=True),
            release("6.12.150"),
            release("6.19.1"),
            release("6.18.99"),
            release("6.18.100"),
        ]}
        pins, candidate = updater.plan(self.boards, feed)
        self.assertEqual(candidate, "6.18.100")
        sums = f"{self.digest} linux-6.18.100.tar.gz\n{self.replacement} linux-6.18.100.tar.xz\n"
        updater.apply(pins, candidate, updater.release_checksum(sums, candidate))
        for path in self.paths:
            self.assertIn('kernel_version = "6.18.100" # keep this comment', path.read_text())
            self.assertIn(f'kernel_sha256 = "{self.replacement}"', path.read_text())
            self.assertIn('kernel_suffix = "-custom"', path.read_text())
        self.assertEqual(updater.plan(self.boards, feed)[1], "")

    def test_vendor_kernel_remains_pinned(self):
        vendor = self.board("de25-nano")
        vendor.write_text(vendor.read_text().replace("6.18.99", "6.12.11") +
                          'kernel_url = "https://example.invalid/vendor/commit.tar.gz"\n')
        before = vendor.read_bytes()
        pins, candidate = updater.plan(self.boards, {"releases": [release("6.18.100")]})
        self.assertEqual(len(pins), 3)
        updater.apply(pins, candidate, self.replacement)
        self.assertEqual(vendor.read_bytes(), before)

    def test_no_downgrade_or_other_series(self):
        self.assertEqual(updater.plan(self.boards, {"releases": [release("6.18.98")]})[1], "")
        with self.assertRaises(ValueError):
            updater.plan(self.boards, {"releases": [release("6.12.121"), release("6.19.99")]})

    def test_mixed_pins_fail_closed(self):
        path = self.paths[0]
        path.write_text(path.read_text().replace("6.18.99", "6.18.98"))
        with self.assertRaisesRegex(ValueError, "must agree"):
            updater.plan(self.boards, {"releases": [release("6.18.100")]})

    def test_checksum_must_match_exactly_once(self):
        valid = f"{self.digest} linux-6.18.100.tar.xz\n"
        for sums in ("", "123 linux-6.18.100.tar.xz\n", valid * 2):
            with self.subTest(sums=sums), self.assertRaises(ValueError):
                updater.release_checksum(sums, "6.18.100")

    def test_validation_does_not_partially_edit_boards(self):
        pins, version = updater.plan(self.boards, {"releases": [release("6.18.100")]})
        path, text, old, digest = pins[-1]
        pins[-1] = (path, text.replace('kernel_version = "6.18.99"', "kernel_version = '6.18.99'"),
                    old, digest)
        before = [path.read_bytes() for path in self.paths]
        with self.assertRaises(ValueError):
            updater.apply(pins, version, self.digest)
        self.assertEqual([path.read_bytes() for path in self.paths], before)


if __name__ == "__main__":
    unittest.main()
