"""The build of guatiao's WebAssembly module: what it writes, what it builds from and that it never reaches the network by itself."""
import re
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import build_guatiao
import shared_build

ROOT = Path(__file__).resolve().parents[2]


def locked(text: str, name: str) -> str:
    """The revision a lock names for the git package `name`."""
    found = re.search(rf'^name = "{name}"\nversion = "[^"]+"\nsource = "git\+[^?"]+\?rev=([0-9a-f]{{40}})#', text, re.M)
    assert found, name
    return found.group(1)


class HolderTests(unittest.TestCase):
    def test_the_modules_revision_is_the_one_the_workspace_builds_the_host_from(self):
        # The page's functions and the desktop's are one revision of guatiao: the host's library (Cargo.lock) and this module's lock.
        cargo = (ROOT / "Cargo.lock").read_text(encoding="utf-8")
        mine = build_guatiao.LOCK.read_text(encoding="utf-8")
        for name in ("guatiao", "guatiao-intake"):
            self.assertEqual(locked(mine, name), locked(cargo, name), name)

    def test_the_holder_links_both_surfaces_with_no_feature_beyond_the_defaults(self):
        with tempfile.TemporaryDirectory() as tmp:
            manifest = build_guatiao.write_holder(Path(tmp), build_guatiao.REPOSITORY, "a" * 40)
            text = manifest.read_text(encoding="utf-8")
            self.assertIn(f'guatiao = {{ git = "{build_guatiao.REPOSITORY}", rev = "{"a" * 40}" }}', text)
            self.assertIn("guatiao-intake = {", text)
            self.assertNotIn("features", text, "no regex (a schema's pattern is not checked in a page) and no load (a page has no files)")
            self.assertEqual((Path(tmp) / "src" / "lib.rs").read_text(encoding="utf-8"), "use guatiao as _;\nuse guatiao_intake as _;\n")
            self.assertEqual((Path(tmp) / "Cargo.lock").read_text(encoding="utf-8"), build_guatiao.LOCK.read_text(encoding="utf-8"))


class BuildTests(unittest.TestCase):
    def test_cargo_runs_locked_for_wasm_under_the_vendors_offline_plan_and_the_module_is_copied(self):
        with tempfile.TemporaryDirectory() as tmp, \
                patch.object(build_guatiao, "require_wasm_target"), patch.object(build_guatiao.shutil, "which", return_value="cargo"), \
                patch.object(build_guatiao, "target_dir", return_value=Path(tmp) / "target"), \
                patch.object(build_guatiao.shared_build, "offline_command", side_effect=lambda deps, vendor, cmd: ["plan", vendor, *cmd]) as plan, \
                patch.object(build_guatiao.subprocess, "run") as run:
            built = Path(tmp) / "target" / "wasm32-unknown-unknown" / "release"
            built.mkdir(parents=True)
            (built / f"{build_guatiao.NAME}.wasm").write_bytes(b"\0asm")
            out = build_guatiao.build(Path(tmp) / "out", Path("/deps"))
            self.assertEqual(out.read_bytes(), b"\0asm")
            self.assertEqual(out.name, "guatiao_intake.wasm")
            self.assertEqual(plan.call_args.args[:2], (Path("/deps"), "crates-web_guatiao"))
            command = run.call_args.args[0]
            for part in ("--locked", "--offline", "wasm32-unknown-unknown", "--release"):
                self.assertIn(part, command)

    def test_online_builds_without_a_plan(self):
        with tempfile.TemporaryDirectory() as tmp, \
                patch.object(build_guatiao, "require_wasm_target"), patch.object(build_guatiao.shutil, "which", return_value="cargo"), \
                patch.object(build_guatiao, "target_dir", return_value=Path(tmp) / "target"), \
                patch.object(build_guatiao.subprocess, "run") as run:
            built = Path(tmp) / "target" / "wasm32-unknown-unknown" / "release"
            built.mkdir(parents=True)
            (built / f"{build_guatiao.NAME}.wasm").write_bytes(b"\0asm")
            build_guatiao.build(Path(tmp) / "out", None)
            self.assertEqual(run.call_args.args[0][0], "cargo")
            self.assertNotIn("--offline", run.call_args.args[0])

    def test_without_a_deps_checkout_it_stops_and_online_is_explicit(self):
        with patch("sys.argv", ["build_guatiao.py"]), patch.dict("os.environ", {}, clear=False) as env, \
                patch("build_guatiao.shared_build.deps_checkout", return_value=None), patch("build_guatiao.build") as built:
            env.pop("CANOA_DEPS", None)
            with self.assertRaises(SystemExit) as stopped:
                build_guatiao.main()
        self.assertIn("no deps checkout", str(stopped.exception))
        built.assert_not_called()
        with patch("sys.argv", ["build_guatiao.py", "--online", "--deps", "/d"]), self.assertRaises(SystemExit):
            build_guatiao.main()
        with patch("sys.argv", ["build_guatiao.py", "--online"]), patch("build_guatiao.build", return_value=Path(__file__)) as built:
            build_guatiao.main()
        self.assertIsNone(built.call_args.args[1])

    def test_the_vendor_folder_the_build_reads_is_one_the_deps_branch_mirrors(self):
        cfg = (ROOT / "tools" / "build.cfg").read_text(encoding="utf-8")
        self.assertIn('folder = "crates-web_guatiao"\nlock = "app/tool/guatiao_wasm.lock"', cfg)


if __name__ == "__main__":
    unittest.main()
