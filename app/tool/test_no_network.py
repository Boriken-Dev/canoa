"""No build in this folder goes online unless it is asked to with --online.

The deps branch is filled by `python tools/build.py deps refresh` and the SDK by `sdk install`, the only code that fetches;
these tests hold the builds to the deps checkout and the pinned SDK, so a fallback to the network that comes back fails here.
"""
import ast
import os
import re
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import build
import build_guatiao
import build_noise
import build_whisper
import shared_build

HERE = Path(__file__).resolve().parent
NETWORK_MODULES = {"urllib", "http", "socket", "ssl", "ftplib", "smtplib", "requests", "aiohttp", "httpx"}
# The one build script that may reach the network, and only from its `fetch` command (see FetchIsOnlyCommandTests).
MAY_IMPORT_URLLIB = {"portable.py"}


def build_scripts():
    return [p for p in sorted(HERE.glob("*.py")) if not p.name.startswith("test_")]


class NoNetworkLibraryTests(unittest.TestCase):
    def test_a_build_script_imports_no_network_library(self):
        for path in build_scripts():
            tree = ast.parse(path.read_text(encoding="utf-8"))
            imported = {
                (node.module or "").split(".")[0] if isinstance(node, ast.ImportFrom) else alias.name.split(".")[0]
                for node in ast.walk(tree) if isinstance(node, (ast.Import, ast.ImportFrom))
                for alias in (node.names if isinstance(node, ast.Import) else [None])
            }
            allowed = {"urllib"} if path.name in MAY_IMPORT_URLLIB else set()
            self.assertEqual((imported & NETWORK_MODULES) - allowed, set(), f"{path.name} reaches the network by itself")

    def test_a_build_script_names_no_download_program_and_never_falls_back(self):
        for path in build_scripts():
            text = path.read_text(encoding="utf-8")
            self.assertIsNone(re.search(r"\b(curl|wget|Invoke-WebRequest)\b", text), f"{path.name} downloads with a program")
            self.assertNotIn("Building online", text, f"{path.name} falls back to the network")
            self.assertNotIn('"auto"', text, f"{path.name} has an automatic online mode")

    def test_the_appimage_tools_are_fetched_only_by_the_fetch_command(self):
        text = (HERE / "portable.py").read_text(encoding="utf-8")
        tree = ast.parse(text)
        callers = {
            function.name for function in ast.walk(tree) if isinstance(function, ast.FunctionDef)
            for call in ast.walk(function) if isinstance(call, ast.Call)
            and getattr(call.func, "id", None) == "fetch_pinned"
        }
        self.assertEqual(callers - {"fetch_pinned"}, {"fetch_tools"})
        appimage = next(n for n in ast.walk(tree) if isinstance(n, ast.FunctionDef) and n.name == "build_appimage")
        called = {getattr(c.func, "id", None) for c in ast.walk(appimage) if isinstance(c, ast.Call)}
        self.assertNotIn("fetch_pinned", called)
        self.assertNotIn("fetch_tools", called)


class RecordedBuild:
    """Runs a build with every subprocess recorded, and the environment each one would have seen."""

    def __init__(self):
        self.commands: list[list[str]] = []
        self.environments: list[dict[str, str]] = []

    def run(self, command, **kwargs):
        self.commands.append([str(part) for part in command])
        self.environments.append(dict(kwargs.get("env") or os.environ))
        return subprocess.CompletedProcess(command, 0, stdout="", stderr="")


class OfflineInvariantTests(unittest.TestCase):
    """Whatever kind is built, an offline run starts only commands that cannot reach the network."""

    def setUp(self):
        plan = {"PUB_CACHE": str(Path("/seeded")), "CARGO_HOME": str(Path("/cargo_home")), "CARGO_NET_OFFLINE": "true",
                "FLUTTER_SUPPRESS_ANALYTICS": "true", "DART_SUPPRESS_ANALYTICS": "true",
                "FLUTTER_STORAGE_BASE_URL": "http://127.0.0.1:9", "cache": str(Path("/seeded")), "cargo_home": str(Path("/cargo_home"))}
        for patcher in (
            patch.dict("build.os.environ", {"PUB_CACHE": "/user/cache", "CANOA_DEPS": "/deps"}),
            patch("build.require_pinned_sdk"),
            patch("build.require_tools"),
            patch("build.flutter_program", return_value="flutter"),
            patch("build.shared_build.offline_environment", return_value=plan),
            patch("build.shared_build.deps_checkout", return_value=Path("/deps")),
            patch("build.finish_web"),
            patch("build.package_ui"),
            patch("build.package_office"),
            patch("build.office_addin_dlls", return_value=[]),
            patch("build.ensure_runner"),
            patch("build.restore_lock", return_value=False),
            patch("build.built_executable", return_value=Path("CanoaUI.exe")),
            patch("build.office_js_folder", return_value=Path("/deps/cdn/office-js")),
        ):
            patcher.start()
            self.addCleanup(patcher.stop)
        self.recorded = RecordedBuild()
        patcher = patch("build.subprocess.run", side_effect=self.recorded.run)
        patcher.start()
        self.addCleanup(patcher.stop)

    def assert_offline(self):
        self.assertTrue(self.recorded.commands, "the build ran nothing")
        for command, env in zip(self.recorded.commands, self.recorded.environments):
            joined = " ".join(command)
            if command[:3] == ["flutter", "pub", "get"]:
                self.assertIn("--offline", command, joined)
            if command[:2] == ["flutter", "create"]:
                self.fail(f"{joined}: the runner is made by ensure_runner, which is patched here")
            if command[:2] in (["flutter", "build"], ["flutter", "run"]):
                self.assertIn("--no-pub", command, f"{joined} would resolve packages itself")
            if command[0] == "flutter":
                self.assertEqual(env.get("PUB_CACHE"), str(Path("/seeded")), joined)
                self.assertEqual(env.get("CARGO_NET_OFFLINE"), "true", joined)
                self.assertEqual(env.get("FLUTTER_SUPPRESS_ANALYTICS"), "true", joined)
                self.assertNotIn("googleapis", env.get("FLUTTER_STORAGE_BASE_URL", "googleapis-unset"), joined)
            if "build_noise.py" in joined or "build_whisper.py" in joined or "build_guatiao.py" in joined:
                self.assertIn("--deps", command, joined)
                self.assertNotIn("--online", command, joined)

    def test_every_web_kind(self):
        for kind in ("pwa", "chromium", "office"):
            self.recorded.commands.clear()
            self.recorded.environments.clear()
            with patch("sys.argv", ["build.py", kind]):
                build.main()
            self.assert_offline()

    def test_the_desktop_build_and_its_run(self):
        for debug, run in ((False, False), (True, True)):
            self.recorded.commands.clear()
            self.recorded.environments.clear()
            build.build_desktop("windows", debug, run)
            self.assert_offline()

    def test_the_host_web_build(self):
        offline = build.choose_pub(False)
        with patch.object(Path, "is_file", return_value=True), build.environment(build.network_off(offline)):
            build.build_web_for_host(offline)
        self.assert_offline()

    def test_a_portable_build_keeps_the_offline_environment_for_packaging(self):
        seen = []
        with patch("build.build_web_for_host", return_value=Path("app/build/web")), \
                patch("build.package_portable", side_effect=lambda *a: seen.append(dict(os.environ)) or Path("x")):
            build.build_desktop("windows", False, False, portable=True)
        self.assertEqual(seen[0].get("CARGO_NET_OFFLINE"), "true")
        self.assertEqual(seen[0].get("CARGO_HOME"), str(Path("/cargo_home")))


class NoiseTests(unittest.TestCase):
    def test_without_a_deps_checkout_the_build_stops_and_does_not_reach_for_crates_io(self):
        with patch("sys.argv", ["build_noise.py"]), patch.dict("os.environ", {}, clear=False) as env, \
                patch("build_noise.shared_build.deps_checkout", return_value=None), patch("build_noise.build") as built:
            env.pop("CANOA_DEPS", None)
            with self.assertRaises(SystemExit) as stopped:
                build_noise.main()
        self.assertIn("no deps checkout", str(stopped.exception))
        built.assert_not_called()

    def test_online_is_explicit_and_excludes_the_deps_options(self):
        with patch("sys.argv", ["build_noise.py", "--online", "--deps", "/d"]), self.assertRaises(SystemExit):
            build_noise.main()
        with patch("sys.argv", ["build_noise.py", "--online", "--install-bindgen"]), self.assertRaises(SystemExit):
            build_noise.main()
        with patch("sys.argv", ["build_noise.py", "--online"]), patch("build_noise.build", return_value=Path(__file__)) as built:
            build_noise.main()
        self.assertIsNone(built.call_args.args[2])

    def test_whisper_stops_without_a_deps_checkout_and_online_is_explicit(self):
        with patch("sys.argv", ["build_whisper.py"]), patch.dict("os.environ", {}, clear=False) as env,                 patch("build_whisper.shared_build.deps_checkout", return_value=None), patch("build_whisper.build") as built:
            env.pop("CANOA_DEPS", None)
            with self.assertRaises(SystemExit) as stopped:
                build_whisper.main()
        self.assertIn("no deps checkout", str(stopped.exception))
        built.assert_not_called()
        with patch("sys.argv", ["build_whisper.py", "--online", "--deps", "/d"]), self.assertRaises(SystemExit):
            build_whisper.main()
        with patch("sys.argv", ["build_whisper.py", "--online"]), patch("build_whisper.build", return_value=Path(__file__)) as built:
            build_whisper.main()
        self.assertIsNone(built.call_args.args[1])

    def test_the_wasm_builds_run_both_scripts_from_the_deps_checkout(self):
        with patch("build.subprocess.run") as run:
            build.build_wasm(build.Offline(Path("/deps"), Path("/c"), None, {}))
            build.build_wasm(None)
        commands = [[Path(part).name for part in call.args[0][1:]] for call in run.call_args_list]
        self.assertEqual(commands, [["build_noise.py", "--deps", "deps"], ["build_whisper.py", "--deps", "deps"],
                                    ["build_guatiao.py", "--deps", "deps"], ["build_noise.py", "--online"],
                                    ["build_whisper.py", "--online"], ["build_guatiao.py", "--online"]])

    def test_each_wasm_build_runs_cargo_under_its_vendors_offline_plan(self):
        for module, folder, build_it in ((build_noise, "crates-web_noise", lambda: build_noise.build(Path("/out"), False, Path("/deps"))),
                                         (build_whisper, "crates-web_whisper", lambda: build_whisper.build(Path("/out"), Path("/deps")))):
            with self.subTest(folder), patch.object(module, "require_tools"), patch.object(module, "pinned_bindgen", return_value="0"), \
                    patch(f"{module.__name__}.write_holder", create=True, return_value=Path("/holder/Cargo.toml")), \
                    patch(f"{module.__name__}.subprocess.run", side_effect=RuntimeError("stop")) as run, \
                    patch.object(module.shutil, "rmtree"):
                with self.assertRaisesRegex(RuntimeError, "stop"):
                    build_it()
            command = [str(part) for part in run.call_args_list[0].args[0]]
            self.assertEqual(Path(command[1]), shared_build.TOOL)
            tail = command[command.index("offline"):]
            self.assertEqual(tail[:2], ["offline", "run"])
            self.assertEqual(tail[tail.index("--vendor") + 1], folder)
            self.assertEqual(tail[tail.index("--") + 1:][:2], ["cargo", "build"])
            self.assertIn("--offline", tail)

    def test_the_binding_is_the_locks_revision_and_the_command_line_its_wasm_bindgen(self):
        url, rev = build_noise.pinned_source()
        self.assertEqual(url, "https://github.com/Boriken-Dev/coqui-peer-noise")
        self.assertRegex(rev, "^[0-9a-f]{40}$")
        self.assertRegex(build_noise.pinned_bindgen(), r"^\d+\.\d+\.\d+$")
        with tempfile.TemporaryDirectory() as tmp:
            manifest = build_noise.write_holder(Path(tmp) / "holder", url, rev)
            text = manifest.read_text(encoding="utf-8")
            self.assertIn(f'git = "{url}", rev = "{rev}"', text)
            self.assertIn('test-peer = ["coqui-peer-noise-wasm/test-peer"]', text)
            self.assertEqual((manifest.parent / "Cargo.lock").read_bytes(), build_noise.LOCK.read_bytes())
            self.assertIn("coqui_peer_noise_wasm", (manifest.parent / "src" / "lib.rs").read_text(encoding="utf-8"))

    def test_pin_takes_a_whole_revision_and_nothing_else(self):
        with patch("sys.argv", ["build_noise.py", "--pin", "abc"]), self.assertRaises(SystemExit) as stopped:
            build_noise.main()
        self.assertIn("40-digit", str(stopped.exception))
        with patch("sys.argv", ["build_noise.py", "--pin", "a" * 40, "--deps", "/d"]), self.assertRaises(SystemExit):
            build_noise.main()

    def test_a_missing_wasm_target_is_named_not_installed(self):
        with tempfile.TemporaryDirectory() as tmp, patch("build_noise.subprocess.run") as run:
            run.return_value = subprocess.CompletedProcess([], 0, stdout=tmp + "\n")
            with self.assertRaisesRegex(RuntimeError, "rustup target add wasm32-unknown-unknown"):
                build_noise.require_wasm_target()


if __name__ == "__main__":
    unittest.main()
