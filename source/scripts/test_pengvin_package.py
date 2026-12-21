"""Offline checks for the release folder consumed by the Linux package script."""
from pathlib import Path
import tempfile
import unittest

from pengvin_package import digest, validate_release


class PackageTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.release = Path(temp.name)
        self.revision = "a" * 40
        for name in ["mods/catalog/item.png", "mods/pandamart.ini", "mods/phonemod-v6.5.dll",
                     "licenses/example.txt", "LICENSE-GPL-3.0.txt", "LICENSE-PandaMart-MIT.txt", "LICENSE-VODKA.txt"]:
            path = self.release / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(b"fixture")
        (self.release / "NOTICE.txt").write_text(f"Source commit {self.revision}.\n")
        self.manifest()

    def manifest(self):
        lines = [f"{digest(p)}  {p.relative_to(self.release).as_posix()}\n"
                 for p in self.release.rglob("*") if p.is_file() and p.name != "SHA256SUMS.txt"]
        (self.release / "SHA256SUMS.txt").write_text("".join(lines))

    def test_version_and_revision(self):
        self.assertEqual(validate_release(self.release, self.revision)[0], "6.5")
        with self.assertRaises(ValueError):
            validate_release(self.release, "b" * 40)

    def test_reject_changed_asset(self):
        (self.release / "mods/catalog/item.png").write_bytes(b"wrong")
        with self.assertRaises(ValueError):
            validate_release(self.release, self.revision)

    def test_reject_unlisted_asset(self):
        (self.release / "mods/catalog/extra.png").write_bytes(b"wrong")
        with self.assertRaises(ValueError):
            validate_release(self.release, self.revision)

    def test_reject_ambiguous_versions(self):
        (self.release / "mods/phonemod-v6.dll").write_bytes(b"old")
        self.manifest()
        with self.assertRaises(ValueError):
            validate_release(self.release, self.revision)


if __name__ == "__main__":
    unittest.main()
