import dataclasses
import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

import brand as brand_file
import install_extension
from install_extension import InstallError, install, stamp, stamped


class InstallTests(unittest.TestCase):
    def setUp(self):
        holder = tempfile.TemporaryDirectory()
        self.addCleanup(holder.cleanup)
        self.base = Path(holder.name)
        self.source, self.target = self.base / "build", self.base / "person" / "extension"
        self.write("manifest.json", "{}")
        self.write("ui/index.html", "one")

    def write(self, name: str, text: str) -> None:
        (self.source / name).parent.mkdir(parents=True, exist_ok=True)
        (self.source / name).write_text(text, encoding="utf-8")

    def held(self) -> dict[str, str]:
        return {path.relative_to(self.target).as_posix(): path.read_text(encoding="utf-8")
                for path in self.target.rglob("*") if path.is_file()}

    def test_the_folder_is_the_build_and_the_stamp_names_every_file(self):
        build = stamp(self.source)
        self.assertEqual(install(self.source, self.target), (build, 3))
        held = self.held()
        self.assertEqual(set(held), {"manifest.json", "ui/index.html", "build-id.js", "build.json"})
        self.assertIn(f'BUILD = "{build}"', held["build-id.js"])
        named = json.loads(held["build.json"])
        self.assertEqual(named["build"], build)
        for name, digest in named["files"].items():
            self.assertEqual(install_extension.digest((self.target / name).read_bytes()), digest)

    def test_the_id_follows_the_contents_and_nothing_else(self):
        first = stamp(self.source)
        self.assertEqual(stamp(self.source), first)
        self.write("ui/index.html", "two")
        self.assertNotEqual(stamp(self.source), first)

    def test_an_update_writes_what_changed_and_deletes_only_what_an_earlier_build_had(self):
        self.write("gone.js", "x")
        stamp(self.source)
        install(self.source, self.target)
        (self.target / "mine.txt").write_text("the person's", encoding="utf-8")
        (self.source / "gone.js").unlink()
        self.write("ui/index.html", "two")
        build = stamp(self.source)
        # The page, the id and the file that went.
        self.assertEqual(install(self.source, self.target), (build, 3))
        held = self.held()
        self.assertEqual(held["ui/index.html"], "two")
        self.assertNotIn("gone.js", held)
        self.assertEqual(held["mine.txt"], "the person's")
        self.assertEqual(install(self.source, self.target), (build, 0))

    def test_a_stamp_that_names_a_file_outside_the_folder_deletes_nothing_there(self):
        stamp(self.source)
        install(self.source, self.target)
        outside = self.base / "person" / "kept.txt"
        outside.write_text("kept", encoding="utf-8")
        held = json.loads((self.target / "build.json").read_text(encoding="utf-8"))
        held["files"]["../kept.txt"] = "0"
        (self.target / "build.json").write_text(json.dumps(held), encoding="utf-8")
        install(self.source, self.target)
        self.assertTrue(outside.exists())

    def test_a_folder_with_something_else_a_checkout_and_the_build_itself_are_refused(self):
        with self.assertRaisesRegex(InstallError, "checkout"):
            install(self.source, self.target)
        stamp(self.source)
        for place in (self.source, self.source / "inside", self.base):
            with self.assertRaises(InstallError):
                install(self.source, place)
        self.target.mkdir(parents=True)
        (self.target / "letters.txt").write_text("x", encoding="utf-8")
        with self.assertRaisesRegex(InstallError, "something other"):
            install(self.source, self.target)
        self.assertEqual(set(self.held()), {"letters.txt"})
        self.assertIsNone(stamped(self.target))

    def test_the_command_says_what_the_person_does_once_and_what_happens_next_time(self):
        stamp(self.source)

        def run() -> subprocess.CompletedProcess:
            return subprocess.run([sys.executable, install_extension.__file__, "--from", str(self.source), "--to", str(self.target)],
                                  capture_output=True, text=True, timeout=60)

        self.assertIn("Load unpacked", run().stdout)
        self.assertIn("already is", run().stdout)
        self.write("ui/index.html", "two")
        stamp(self.source)
        self.assertIn("within a minute", run().stdout)
        (self.source / "build.json").unlink()
        self.assertEqual(run().returncode, 1)


class DefaultFolder(unittest.TestCase):
    def test_the_folder_is_in_the_home_the_brand_names(self):
        ours = brand_file.load(brand_file.DEFAULT_FILE)
        self.assertEqual(install_extension.default_folder(ours), Path.home() / ours.home_dir / "browser-extension")
        other = dataclasses.replace(ours, home_dir=".other")
        self.assertEqual(install_extension.default_folder(other).parent.name, ".other")


if __name__ == "__main__":
    unittest.main()
