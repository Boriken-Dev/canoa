"""Tests of tools/test.py's planning: changed paths in, steps out. No git, cargo or build runs; the trees are temporary."""
import argparse
import importlib.util
import os
import sys
import tempfile
import types
import unittest
from pathlib import Path

# tools/test.py by path: its name is also a standard-library package.
_spec = importlib.util.spec_from_file_location("canoa_test_runner", Path(__file__).resolve().parent / "test.py")
runner = importlib.util.module_from_spec(_spec)
sys.modules["canoa_test_runner"] = runner
_spec.loader.exec_module(runner)

META = {"packages": [
    {"name": "lib-a", "manifest_path": "/w/crates/lib-a/Cargo.toml", "rust_version": "1.89", "dependencies": []},
    {"name": "lib-b", "manifest_path": "/w/extensions/lib-b/Cargo.toml", "rust_version": "1.89", "dependencies": [{"name": "lib-a"}, {"name": "serde"}]},
    {"name": "lib-c", "manifest_path": "/w/extensions/lib-c/Cargo.toml", "rust_version": None, "dependencies": [{"name": "lib-b"}]},
    {"name": "lone", "manifest_path": "/w/crates/lone/Cargo.toml", "rust_version": "1.89", "dependencies": []},
    {"name": "canoa-host", "manifest_path": "/w/crates/canoa-host/Cargo.toml", "rust_version": "1.100", "dependencies": [{"name": "lib-a"}]},
]}
SLOW = runner.parse_slow("# c\nslow_one  # why\nmod::slow_two  # why\nflutter: big_test.dart  # why\nflutter: a named test  # why\n")


def opts(**kw):
    base = dict(base="origin/main", all=False, slow=False, only=None, list=False, jobs=None, hang_minutes=20)
    base.update(kw)
    return argparse.Namespace(**base)


def ctx(root, files, which=lambda p: "/bin/" + p, environ=None, windows=False, toolchains=("1.89", "1.100"),
        guatiao_python=lambda root, environ: ("/g/src", "a stand-in"), can_import=lambda module: True, pin_engine=None,
        pinned_sdk=None, guatiao_node=lambda root, environ: ("/g/node", "a stand-in")):
    packages = runner.workspace_packages(META, "/w")
    return runner.Context(root, files, packages, SLOW, which=which, environ=environ or {}, windows=windows,
                          versions=runner.package_versions(META), has_toolchain=lambda v: v in toolchains,
                          guatiao_python=guatiao_python, can_import=can_import, pin_engine=pin_engine, pinned_sdk=pinned_sdk,
                          guatiao_node=guatiao_node)


def plan(root, files, **kw):
    return runner.make_plan(ctx(root, files), opts(**kw), Path(root) / "logs")


def names(steps):
    return [s.name for s in steps]


def app_tree(root):
    """app/ with lib/a.dart <- lib/b.dart <- test/b_test.dart, an unrelated test, a fixture and a host test."""
    app = Path(root) / "app"
    for sub in ("lib", "test", "test/fixtures"):
        (app / sub).mkdir(parents=True, exist_ok=True)
    (app / "pubspec.yaml").write_text("name: demo\n", encoding="utf-8")
    (app / "lib/a.dart").write_text("int a = 1;\n", encoding="utf-8")
    (app / "lib/b.dart").write_text("import 'package:demo/a.dart';\n", encoding="utf-8")
    (app / "test/b_test.dart").write_text("import 'package:demo/b.dart';\n", encoding="utf-8")
    (app / "test/c_test.dart").write_text("import 'package:demo/other.dart';\nvar f = 'fixtures/data.json';\n", encoding="utf-8")
    (app / "test/big_test.dart").write_text("import 'package:demo/a.dart';\n", encoding="utf-8")
    (app / "test/chat_host_test.dart").write_text("import '../lib/b.dart';\n", encoding="utf-8")
    (app / "lib/other.dart").write_text("", encoding="utf-8")
    (app / "test/fixtures/data.json").write_text("{}", encoding="utf-8")


class Rust(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = Path(self.tmp.name)

    def test_a_change_selects_its_package_and_everything_that_depends_on_it(self):
        steps, why = plan(self.root, ["crates/lib-a/src/lib.rs"], only=["rust"])
        test = next(s for s in steps if s.name == "test")
        self.assertEqual(test.argv[:9], ["cargo", "test", "-p", "canoa-host", "-p", "lib-a", "-p", "lib-b", "-p"])
        self.assertIn("lib-c", test.argv)
        self.assertNotIn("lone", test.argv)
        self.assertTrue(any("lib-c depends on a changed package" in w for w in why))

    def test_a_leaf_package_selects_only_itself(self):
        steps, _ = plan(self.root, ["extensions/lib-c/src/x.rs"], only=["rust"])
        test = next(s for s in steps if s.name == "test")
        self.assertEqual([a for a in test.argv if a.startswith(("lib-", "lone"))], ["lib-c"])

    def test_the_host_in_the_set_builds_the_examples_before_its_tests(self):
        steps, _ = plan(self.root, ["crates/lib-a/src/lib.rs"], only=["rust"])
        self.assertEqual(names(steps), ["fmt", "clippy", "clippy_msrv_1.89", "clippy_msrv_1.100", "examples", "test", "doc"])
        steps, _ = plan(self.root, ["crates/lone/src/lib.rs"], only=["rust"])
        self.assertEqual(names(steps), ["fmt", "clippy", "clippy_msrv_1.89", "test", "doc"])

    def test_the_lockfile_or_a_root_manifest_selects_every_package(self):
        for f in ("Cargo.lock", "Cargo.toml", "rustfmt.toml", ".cargo/config.toml"):
            steps, _ = plan(self.root, [f], only=["rust"])
            test = next(s for s in steps if s.name == "test")
            self.assertEqual(test.argv.count("-p"), 5, f)

    def test_an_input_outside_any_package_selects_the_host(self):
        steps, why = plan(self.root, ["examples/providers/x.py"], only=["rust"])
        self.assertIn("canoa-host", next(s for s in steps if s.name == "test").argv)
        self.assertTrue(any("loaded by canoa-host's tests" in w for w in why))

    def test_slow_tests_are_skipped_unless_asked_for(self):
        steps, _ = plan(self.root, ["crates/lone/src/lib.rs"], only=["rust"])
        argv = next(s for s in steps if s.name == "test").argv
        self.assertEqual(argv[argv.index("--") + 1:], ["--skip=slow_one", "--skip=mod::slow_two"])
        steps, _ = plan(self.root, ["crates/lone/src/lib.rs"], only=["rust"], slow=True)
        argv = next(s for s in steps if s.name == "test").argv
        self.assertEqual(argv[argv.index("--") + 1:], [])

    def test_all_runs_the_workspace_and_jobs_reach_cargo(self):
        steps, _ = plan(self.root, None, only=["rust"], jobs=2)
        test = next(s for s in steps if s.name == "test")
        self.assertIn("--workspace", test.argv)
        self.assertEqual(test.argv[test.argv.index("--jobs") + 1], "2")
        self.assertIn("examples", names(steps))

    def test_the_host_without_a_deps_checkout_says_so(self):
        _, why = plan(self.root, ["crates/canoa-host/src/a.rs"], only=["rust"])
        self.assertTrue(any("CANOA_DEPS is not set" in w and "CANOA_OFFICE_JS=cdn" in w for w in why))
        _, why = plan(self.root, ["crates/lone/src/a.rs"], only=["rust"])
        self.assertFalse(any("CANOA_DEPS" in w for w in why))

    def test_no_rust_file_means_no_rust_step(self):
        steps, why = plan(self.root, ["docs/index.md"], only=["rust"])
        self.assertEqual(steps, [])
        self.assertIn("rust: no package is touched", why)

    def test_each_package_is_linted_with_the_toolchain_it_declares(self):
        steps, _ = plan(self.root, ["crates/lib-a/src/lib.rs"], only=["rust"])
        old = next(s for s in steps if s.name == "clippy_msrv_1.89")
        self.assertEqual(old.argv[:3], ["cargo", "+1.89", "clippy"])
        self.assertEqual([a for a in old.argv if a.startswith(("lib-", "canoa-"))], ["lib-a", "lib-b"])  # lib-c declares none
        for flag in ("--all-targets", "--all-features", "-D", "warnings"):
            self.assertIn(flag, old.argv)
        new = next(s for s in steps if s.name == "clippy_msrv_1.100")
        self.assertEqual([a for a in new.argv if a.startswith(("lib-", "canoa-"))], ["canoa-host"])

    def test_a_toolchain_that_is_not_installed_is_a_skip_even_with_only(self):
        c = ctx(self.root, ["crates/lib-a/src/lib.rs"], toolchains=("1.100",))
        steps, _ = runner.make_plan(c, opts(only=["rust"]), self.root / "logs")
        old = next(s for s in steps if s.name == "clippy_msrv_1.89")
        self.assertIn("1.89 toolchain is not installed", old.skip)
        self.assertEqual(runner.outcome(old, ["rust"]), "skip")
        self.assertIsNone(next(s for s in steps if s.name == "clippy_msrv_1.100").skip)

    def test_all_lints_every_declaring_package_with_its_toolchain(self):
        steps, _ = plan(self.root, None, only=["rust"])
        old = next(s for s in steps if s.name == "clippy_msrv_1.89")
        self.assertEqual([a for a in old.argv if a.startswith(("lib-", "lone"))], ["lib-a", "lib-b", "lone"])

    def test_the_docs_are_built_with_warnings_denied_for_the_selected_packages(self):
        steps, _ = plan(self.root, ["crates/lone/src/lib.rs"], only=["rust"])
        doc = next(s for s in steps if s.name == "doc")
        self.assertEqual(doc.argv, ["cargo", "doc", "--no-deps", "-p", "lone", "--all-features"])
        self.assertEqual(doc.env, {"RUSTDOCFLAGS": "-D warnings"})
        steps, _ = plan(self.root, None, only=["rust"], jobs=3)
        doc = next(s for s in steps if s.name == "doc")
        self.assertIn("--workspace", doc.argv)
        self.assertEqual(doc.argv[doc.argv.index("--jobs") + 1], "3")

    def test_the_workspace_graph_ignores_outside_dependencies(self):
        pk = runner.workspace_packages(META, "/w")
        self.assertEqual(pk["lib-b"], ("extensions/lib-b/", ["lib-a"]))


class Flutter(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = Path(self.tmp.name)
        app_tree(self.root)

    def chosen(self, steps):
        return [a for s in steps if s.name.startswith("flutter_test") for a in s.argv if a.endswith("_test.dart")]

    def test_a_test_is_chosen_by_what_it_imports_even_through_another_file(self):
        steps, why = plan(self.root, ["app/lib/a.dart"], only=["flutter"], slow=True)
        self.assertEqual(self.chosen(steps), ["test/b_test.dart", "test/big_test.dart", "test/chat_host_test.dart"])
        self.assertTrue(any("b_test.dart imports" in w for w in why))

    def test_slow_files_and_names_are_left_out_unless_asked_for(self):
        steps, _ = plan(self.root, ["app/lib/a.dart"], only=["flutter"])
        self.assertNotIn("test/big_test.dart", self.chosen(steps))
        test = next(s for s in steps if s.name == "flutter_test_1")
        self.assertIn("--name", test.argv)
        self.assertIn("a\\ named\\ test", test.argv[test.argv.index("--name") + 1].replace("\\ ", "\\ "))
        steps, _ = plan(self.root, ["app/lib/a.dart"], only=["flutter"], slow=True)
        self.assertNotIn("--name", next(s for s in steps if s.name == "flutter_test_1").argv)

    def test_a_dart_package_runs_its_own_checks_and_the_app_tests_that_reach_it(self):
        package = self.root / "clients/dart/shared"
        (package / "lib").mkdir(parents=True)
        (package / "pubspec.yaml").write_text("name: shared\n", encoding="utf-8")
        (package / "lib/inner.dart").write_text("const inner = 1;\n", encoding="utf-8")
        (package / "lib/outer.dart").write_text("export 'inner.dart';\n", encoding="utf-8")
        (self.root / "app/test/shared_test.dart").write_text("import 'package:shared/outer.dart';\n", encoding="utf-8")
        steps, why = plan(self.root, ["clients/dart/shared/lib/inner.dart"], only=["flutter"], slow=True)
        self.assertEqual(self.chosen(steps), ["test/shared_test.dart"])
        self.assertIn("dart_analyze_shared", names(steps))
        self.assertEqual(next(s for s in steps if s.name == "dart_test_shared").argv[1:], ["test"])
        steps, _ = plan(self.root, ["app/lib/a.dart"], only=["flutter"])
        self.assertNotIn("dart_test_shared", names(steps))

    def test_a_fixture_selects_the_tests_that_name_it(self):
        steps, _ = plan(self.root, ["app/test/fixtures/data.json"], only=["flutter"])
        self.assertEqual(self.chosen(steps), ["test/c_test.dart"])

    def test_pubspec_selects_every_test(self):
        steps, _ = plan(self.root, ["app/pubspec.lock"], only=["flutter"], slow=True)
        self.assertEqual(len(self.chosen(steps)), 4)

    def test_a_host_test_names_the_host_it_runs_against(self):
        steps, _ = plan(self.root, ["app/lib/a.dart"], only=["flutter"])
        test = next(s for s in steps if s.name == "flutter_test_1")
        self.assertTrue(test.env["CANOA_TEST_HOST"].endswith("canoa"))
        self.assertIn("examples", names(steps))

    def test_a_test_that_draws_a_form_builds_the_host_library_and_names_it(self):
        (self.root / "app/test/form_test.dart").write_text("import '../lib/a.dart';\nvoid f() => testForm('x', (t) async {});\n", encoding="utf-8")
        steps, why = plan(self.root, ["app/lib/a.dart"], only=["flutter"])
        self.assertIn("canoa_ffi", names(steps))
        self.assertLess(names(steps).index("canoa_ffi"), names(steps).index("flutter_test_1"))
        test = next(s for s in steps if s.name == "flutter_test_1")
        self.assertRegex(test.env["CANOA_TEST_LIBRARY"], r"canoa_ffi\.dll$|libcanoa_ffi\.(so|dylib)$")
        self.assertTrue(any("draws a form" in w for w in why))

    def test_tests_that_draw_no_form_do_not_build_the_library(self):
        steps, _ = plan(self.root, ["app/lib/a.dart"], only=["flutter"])
        self.assertNotIn("canoa_ffi", names(steps))
        self.assertNotIn("CANOA_TEST_LIBRARY", next(s for s in steps if s.name == "flutter_test_1").env)

    def test_nothing_under_app_means_no_flutter_step(self):
        steps, _ = plan(self.root, ["crates/lone/src/lib.rs"], only=["flutter"])
        self.assertEqual(steps, [])
        steps, _ = plan(self.root, ["app/native/x.rs"], only=["flutter"])
        self.assertEqual(steps, [])

    def test_a_missing_flutter_is_a_skip_that_fails_only_when_asked_for(self):
        c = ctx(self.root, ["app/lib/a.dart"], which=lambda p: None)
        steps, _ = runner.make_plan(c, opts(), self.root / "logs")
        flutter = [s for s in steps if s.group == "flutter"]
        self.assertTrue(flutter and all("Flutter not found" in s.skip for s in flutter))
        self.assertEqual(runner.outcome(flutter[0], None), "skip")
        self.assertEqual(runner.outcome(flutter[0], ["flutter"]), "fail")

    def test_flutter_root_names_the_program(self):
        (self.root / "sdk" / "bin").mkdir(parents=True)
        (self.root / "sdk" / "bin" / "flutter").write_text("", encoding="utf-8")
        c = ctx(self.root, ["app/lib/a.dart"], which=lambda p: None, environ={"FLUTTER_ROOT": str(self.root / "sdk")})
        steps, _ = runner.make_plan(c, opts(), self.root / "logs")
        self.assertTrue(all(s.skip is None for s in steps if s.group == "flutter"))


class Parts(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = Path(self.tmp.name)
        for d in ("tools", "app/tool"):
            (self.root / d).mkdir(parents=True)
        for f in ("tools/dev.py", "tools/test_dev.py", "tools/test_docs_brand.py", "tools/other.py", "app/tool/build.py", "app/tool/test_build.py"):
            (self.root / f).write_text("", encoding="utf-8")

    def test_the_kinds_json_selects_both_sdks(self):
        steps, _ = plan(self.root, ["crates/canoa/include/canoa.guatiao.kinds.json"], only=["js", "py"])
        self.assertEqual(names(steps), ["js_sdk_install", "js_sdk_1_npm", "js_sdk_2_kinds", "py_sdk_kinds"])

    def test_the_js_sdk_check_is_npm_test_and_the_kinds_check(self):
        steps, _ = plan(self.root, ["bindings/js/canoa-sdk/src/a.ts"], only=["js"])
        argvs = [s.argv for s in steps if not s.name.endswith("install")]
        self.assertEqual(argvs, [["npm", "test"], ["node", "tools/write_kinds.mjs", "--check"]])

    def test_a_missing_node_is_a_skip(self):
        c = ctx(self.root, ["clients/office/x.js"], which=lambda p: None)
        steps, _ = runner.make_plan(c, opts(), self.root / "logs")
        self.assertTrue(steps and all("node not found" in s.skip for s in steps))

    def test_docs_run_for_a_page_the_nav_or_the_brand(self):
        for f in ("docs/index.md", "mkdocs.yml", "tools/docs_brand.py"):
            steps, _ = plan(self.root, [f], only=["docs"])
            self.assertEqual(names(steps), ["mkdocs", "docs_brand"], f)
        steps, _ = plan(self.root, ["crates/lone/src/lib.rs"], only=["docs"])
        self.assertEqual(steps, [])

    def test_a_tool_runs_its_own_test_and_data_runs_them_all(self):
        steps, _ = plan(self.root, ["tools/dev.py"], only=["py"])
        self.assertEqual(names(steps), ["py_test_dev"])
        steps, _ = plan(self.root, ["tools/slow_tests.txt"], only=["py"])
        self.assertEqual(names(steps), ["py_test_dev"])  # test_docs_brand belongs to the docs group
        steps, _ = plan(self.root, ["app/tool/build.py"], only=["py"])
        self.assertEqual(names(steps), ["py_test_build"])
        self.assertEqual(steps[0].cwd, self.root / "app/tool")

    def test_default_groups_all_apply_and_only_filters(self):
        files = ["docs/a.md", "tools/dev.py"]
        steps, _ = plan(self.root, files)
        self.assertEqual({s.group for s in steps}, {"docs", "py"})
        steps, _ = plan(self.root, files, only=["py"])
        self.assertEqual({s.group for s in steps}, {"py"})


class Environment(unittest.TestCase):
    """What a step is given so that it does not depend on the machine: Guatiao's Python package, mkdocs and the SDK's dart."""

    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = Path(self.tmp.name)
        (self.root / "tools").mkdir()

    def kinds(self, **kw):
        c = ctx(self.root, ["bindings/python/canoa-sdk/tools/write_kinds.py"], **kw)
        steps, why = runner.make_plan(c, opts(only=["py"]), self.root / "logs")
        return next(s for s in steps if s.name == "py_sdk_kinds"), why

    def test_the_kinds_check_finds_guatiaos_python_package_and_the_plan_says_where_from(self):
        step, why = self.kinds(environ={"PYTHONPATH": "/more"})
        self.assertEqual(step.env["PYTHONPATH"], "/g/src" + runner.os.pathsep + "/more")
        self.assertIsNone(step.skip)
        self.assertTrue(any("from a stand-in" in w for w in why), why)

    def test_the_kinds_check_without_the_package_is_a_skip_that_fails_only_when_asked_for(self):
        step, why = self.kinds(guatiao_python=lambda root, environ: (None, "guatiao 9c3c1d53 is in no cargo checkout"))
        self.assertIn("no cargo checkout", step.skip)
        self.assertEqual(runner.outcome(step, None), "skip")
        self.assertEqual(runner.outcome(step, ["py"]), "fail")
        self.assertTrue(any("nowhere" in w for w in why))

    def write_manifest(self, rev="9c3c1d53b5b4ce96c78367e87783c51ae255fd8f"):
        (self.root / "Cargo.toml").write_text(
            '[workspace.dependencies]\nguatiao-serde = { git = "https://x/guatiao", rev = "0000000000", default-features = false }\n'
            'guatiao = { git = "https://github.com/Boriken-Dev/guatiao", rev = "%s", features = ["load"] }\n' % rev, encoding="utf-8")

    def test_the_pinned_revision_is_the_one_of_the_guatiao_line(self):
        self.write_manifest()
        self.assertEqual(runner.pinned_guatiao_rev(self.root), "9c3c1d53b5b4ce96c78367e87783c51ae255fd8f")

    def test_guatiao_python_src_wins_and_is_checked(self):
        self.write_manifest()
        src = self.root / "g"
        (src / "guatiao").mkdir(parents=True)
        found, how = runner.real_guatiao_python(self.root, {"GUATIAO_PYTHON_SRC": str(src)})
        self.assertEqual(found, str(src))
        self.assertIn("GUATIAO_PYTHON_SRC", how)
        found, how = runner.real_guatiao_python(self.root, {"GUATIAO_PYTHON_SRC": str(self.root / "nope")})
        self.assertIsNone(found)
        self.assertIn("has no guatiao/ package", how)

    def test_the_pinned_revision_is_read_from_cargos_checkout(self):
        self.write_manifest()
        home = self.root / "cargo"
        package = home / "git" / "checkouts" / "guatiao-abc" / "9c3c1d5" / runner.GUATIAO_SRC / "guatiao"
        package.mkdir(parents=True)
        found, how = runner.real_guatiao_python(self.root, {"CARGO_HOME": str(home)})
        self.assertEqual(Path(found), package.parent)
        self.assertIn("9c3c1d53", how)

    def test_the_pinned_revision_is_archived_from_cargos_database(self):
        import shutil
        import subprocess
        if shutil.which("git") is None:
            self.skipTest("git not found")
        work = self.root / "work"
        (work / runner.GUATIAO_SRC / "guatiao").mkdir(parents=True)
        (work / runner.GUATIAO_SRC / "guatiao" / "__init__.py").write_text("", encoding="utf-8")
        git = ["git", "-c", "user.name=t", "-c", "user.email=t@example.com", "-C", str(work)]
        subprocess.run([*git, "init", "-q"], check=True)
        subprocess.run([*git, "add", "."], check=True)
        subprocess.run([*git, "commit", "-q", "-m", "x"], check=True)
        rev = subprocess.run([*git, "rev-parse", "HEAD"], check=True, capture_output=True, text=True).stdout.strip()
        self.write_manifest(rev)
        home = self.root / "cargo"
        (home / "git" / "db").mkdir(parents=True)
        subprocess.run(["git", "clone", "-q", "--bare", str(work), str(home / "git" / "db" / "guatiao-abc")], check=True)
        environ = {"CARGO_HOME": str(home), "CARGO_TARGET_DIR": str(self.root / "target")}
        found, how = runner.real_guatiao_python(self.root, environ)
        self.assertTrue((Path(found) / "guatiao" / "__init__.py").is_file(), (found, how))
        self.assertIn("git archive", how)
        again, how = runner.real_guatiao_python(self.root, environ)
        self.assertEqual(again, found)
        self.assertIn("kept in", how)

    def test_no_pin_and_no_variable_says_what_to_set(self):
        found, how = runner.real_guatiao_python(self.root, {})
        self.assertIsNone(found)
        self.assertIn("GUATIAO_PYTHON_SRC", how)

    def docs(self, only=None, **kw):
        c = ctx(self.root, ["docs/index.md"], **kw)
        steps, _ = runner.make_plan(c, opts(only=only), self.root / "logs")
        return steps

    def test_docs_without_an_importable_mkdocs_skip_with_how_to_install_it_unless_asked_for(self):
        steps = self.docs(can_import=lambda module: False)
        self.assertEqual(names(steps), ["mkdocs", "docs_brand"])
        for step in steps:
            self.assertIn("pip install mkdocs-material", step.skip)
            self.assertIn("cannot be imported", step.skip)
            self.assertEqual(runner.outcome(step, None), "skip")
            self.assertEqual(runner.outcome(step, ["docs"]), "fail")
        self.assertTrue(all(s.skip is None for s in self.docs()))

    def test_a_missing_mkdocs_program_is_the_same_skip(self):
        steps = self.docs(which=lambda p: None)
        self.assertTrue(all("mkdocs not found" in s.skip for s in steps))

    def flutter_sdk(self, dart=True):
        sdk = self.root / "sdk"
        (sdk / "bin").mkdir(parents=True)
        (sdk / "bin" / "flutter").write_text("", encoding="utf-8")
        if dart:
            (sdk / "bin" / "cache" / "dart-sdk" / "bin").mkdir(parents=True)
            (sdk / "bin" / "cache" / "dart-sdk" / "bin" / "dart").write_text("", encoding="utf-8")
        app_tree(self.root)
        return sdk

    def flutter_tests(self, environ, which=lambda p: None):
        c = ctx(self.root, ["app/lib/a.dart"], which=which, environ=environ)
        steps, _ = runner.make_plan(c, opts(only=["flutter"]), self.root / "logs")
        return [s for s in steps if s.name.startswith("flutter_test_")]

    def test_flutter_tests_use_the_sdks_own_dart_when_none_is_named(self):
        sdk = self.flutter_sdk()
        tests = self.flutter_tests({"FLUTTER_ROOT": str(sdk)})
        self.assertTrue(tests)
        for step in tests:
            self.assertEqual(Path(step.env["CANOA_TEST_DART"]), sdk / "bin" / "cache" / "dart-sdk" / "bin" / "dart")

    def test_the_dart_is_found_from_flutter_on_the_path_too(self):
        sdk = self.flutter_sdk()
        tests = self.flutter_tests({}, which=lambda p: str(sdk / "bin" / "flutter"))
        self.assertTrue(tests[0].env["CANOA_TEST_DART"].endswith("dart"))

    def test_a_dart_the_person_named_is_left_alone_and_an_sdk_without_one_names_none(self):
        sdk = self.flutter_sdk()
        tests = self.flutter_tests({"FLUTTER_ROOT": str(sdk), "CANOA_TEST_DART": "/mine/dart"})
        self.assertNotIn("CANOA_TEST_DART", tests[0].env)
        (sdk / "bin" / "cache" / "dart-sdk" / "bin" / "dart").unlink()
        tests = self.flutter_tests({"FLUTTER_ROOT": str(sdk)})
        self.assertNotIn("CANOA_TEST_DART", tests[0].env)


PIN = "a" * 40
OTHER = "b" * 40


class PinnedFlutter(unittest.TestCase):
    """The Flutter every Flutter step uses is the one tools/flutter.pin names, found by the engine its SDK has run with."""

    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = Path(self.tmp.name)
        app_tree(self.root)

    def sdk(self, name, engine):
        sdk = self.root / name
        (sdk / "bin" / "cache").mkdir(parents=True)
        (sdk / "bin" / "flutter").write_text("", encoding="utf-8")
        if engine:
            (sdk / "bin" / "cache" / "engine.stamp").write_text(engine + "\n", encoding="utf-8")
        return sdk

    def steps(self, environ=None, which=lambda p: None, **kw):
        c = ctx(self.root, ["app/lib/a.dart"], which=which, environ=environ or {}, pin_engine=PIN, **kw)
        steps, _ = runner.make_plan(c, opts(only=["flutter"]), self.root / "logs")
        return [s for s in steps if s.group == "flutter"]

    def test_the_sdk_with_the_pinned_engine_runs_analyze_and_every_shard(self):
        sdk = self.sdk("pinned", PIN)
        steps = self.steps({"FLUTTER_ROOT": str(sdk)})
        programs = {s.argv[0] for s in steps if s.name != "flutter_pub"}
        self.assertEqual(programs, {str(sdk / "bin" / "flutter")})
        self.assertIn("flutter_analyze", names(steps))
        self.assertTrue(all(s.skip is None for s in steps))

    def test_the_flutter_on_path_with_another_engine_fails_every_flutter_step_naming_the_mismatch(self):
        other = self.sdk("path", OTHER)
        steps = self.steps(which=lambda p: str(other / "bin" / "flutter"))
        self.assertTrue(steps)
        for step in steps:
            self.assertIn("no Flutter matches tools/flutter.pin", step.skip)
            self.assertIn(PIN[:12], step.skip)
            self.assertIn(OTHER[:12], step.skip)
            self.assertIn("flutter on PATH", step.skip)
            self.assertEqual(runner.outcome(step, None), "fail", "a wrong SDK is a failure, not a skip")

    def test_a_named_sdk_of_another_engine_gives_way_to_the_pinned_install_and_that_to_nothing_on_path(self):
        wrong = self.sdk("named", OTHER)
        install = self.sdk("install", PIN)
        steps = self.steps({"FLUTTER_ROOT": str(wrong)}, pinned_sdk=str(install), which=lambda p: str(wrong / "bin" / "flutter"))
        self.assertEqual({s.argv[0] for s in steps if s.name != "flutter_pub"}, {str(install / "bin" / "flutter")})
        self.assertTrue(all(s.skip is None for s in steps))

    def test_an_sdk_that_has_never_run_has_no_stamp_and_is_taken_as_it_is(self):
        fresh = self.sdk("fresh", None)
        steps = self.steps({"FLUTTER_ROOT": str(fresh)})
        self.assertTrue(all(s.skip is None for s in steps))

    def test_no_flutter_at_all_is_still_the_old_skip(self):
        steps = self.steps()
        self.assertTrue(all("Flutter not found" in s.skip for s in steps))
        self.assertEqual(runner.outcome(steps[0], None), "skip")


class JsSdk(unittest.TestCase):
    def sdk_steps(self, **kw):
        c = ctx(Path("/w"), ["bindings/js/canoa-sdk/src/a.ts"], **kw)
        steps, why = runner.make_plan(c, opts(only=["js"]), Path("/w/logs"))
        return [s for s in steps if not s.name.endswith("install")], why

    def test_the_sdk_checks_are_given_the_node_binding_they_read(self):
        steps, why = self.sdk_steps()
        self.assertTrue(steps and all(s.env == {"GUATIAO_NODE": "/g/node"} and s.skip is None for s in steps))
        self.assertTrue(any("from a stand-in" in w for w in why))

    def test_an_unbuilt_binding_is_a_skip_saying_how_to_build_it_that_fails_only_when_asked_for(self):
        steps, _ = self.sdk_steps(guatiao_node=lambda root, environ: (None, "Guatiao's Node binding is not built here: set GUATIAO_NODE"))
        self.assertTrue(all("GUATIAO_NODE" in s.skip for s in steps))
        self.assertEqual(runner.outcome(steps[0], None), "skip")
        self.assertEqual(runner.outcome(steps[0], ["js"]), "fail")

    def test_a_named_folder_needs_its_dist_and_the_unbuilt_checkout_is_not_taken(self):
        with tempfile.TemporaryDirectory() as tmp:
            folder = Path(tmp) / "node"
            folder.mkdir()
            found, how = runner.real_guatiao_node(Path(tmp), {"GUATIAO_NODE": str(folder)})
            self.assertIsNone(found)
            self.assertIn("no dist/", how)
            (folder / "dist").mkdir()
            self.assertEqual(runner.real_guatiao_node(Path(tmp), {"GUATIAO_NODE": str(folder)})[0], str(folder))
            found, how = runner.real_guatiao_node(Path(tmp), {"CARGO_HOME": str(Path(tmp) / "none")})
            self.assertIsNone(found)
            self.assertIn("not built", how)


class Output(unittest.TestCase):
    """What a step is run with, and how the runner prints."""

    def step_env(self, environ):
        c = ctx(Path("/w"), [], environ=environ)
        return runner.step_env(c, runner.Step("x", ["x"], "/w", "rust"))

    def test_with_no_deps_checkout_and_no_choice_the_host_builds_with_the_office_js_address(self):
        self.assertEqual(self.step_env({})["CANOA_OFFICE_JS"], "cdn")

    def test_a_deps_checkout_or_a_choice_is_left_alone(self):
        self.assertNotIn("CANOA_OFFICE_JS", self.step_env({"CANOA_DEPS": "/d"}))
        self.assertEqual(self.step_env({"CANOA_OFFICE_JS": "dir"})["CANOA_OFFICE_JS"], "dir")
        self.assertNotIn("CANOA_OFFICE_JS", self.step_env({"CANOA_OFFICE_JS_DIR": "/o"}))

    def test_children_print_utf8(self):
        env = self.step_env({})
        self.assertEqual((env["PYTHONUTF8"], env["PYTHONIOENCODING"]), ("1", "utf-8"))

    def test_the_runner_prints_what_the_console_cannot_show(self):
        import io
        raw = io.BytesIO()
        old = sys.stdout
        wrapper = io.TextIOWrapper(raw, encoding="cp1252", errors="strict")
        sys.stdout = wrapper
        try:
            runner.utf8_output()
            print("Boh\u00edo \u2014 \u4e2d")
            wrapper.flush()
            wrapper.detach()
        finally:
            sys.stdout = old
        self.assertEqual(raw.getvalue().decode("utf-8").strip(), "Boh\u00edo \u2014 \u4e2d")


class Fake:
    """A process that ends at `end` (a clock time) and writes a line to the log at each time in `writes`."""

    def __init__(self, clock, log, end=None, writes=(), code=0):
        self.clock, self.log, self.end, self.writes, self.code = clock, log, end, list(writes), code
        self.killed = False
        self.pid = 1

    def poll(self):
        while self.writes and self.writes[0] <= self.clock.now:
            self.writes.pop(0)
            self.log.write(b"line\n")
            self.log.flush()
        if self.killed:
            return -9
        if self.end is not None and self.clock.now >= self.end:
            self.returncode = self.code
            return self.code
        return None

    def kill(self):
        self.killed = True


class Clock:
    def __init__(self):
        self.now = 0.0

    def __call__(self):
        return self.now

    def sleep(self, seconds):
        self.now += seconds


class Watchdog(unittest.TestCase):
    def run_fake(self, hang_seconds, **fake):
        clock = Clock()
        made = []

        def popen(argv, **kw):
            made.append(Fake(clock, kw["stdout"], **fake))
            return made[0]

        with tempfile.TemporaryDirectory() as tmp:
            step = runner.Step("t", ["x"], tmp, "rust")
            code = runner.run_step(ctx(tmp, []), step, Path(tmp) / "t.log", hang_seconds=hang_seconds, popen=popen, clock=clock,
                                   sleep=clock.sleep, kill=lambda p: p.kill())
            return code, made[0], (Path(tmp) / "t.log").read_text(encoding="utf-8")

    def test_a_step_that_goes_quiet_is_killed_and_reported_hung(self):
        code, proc, log = self.run_fake(600, writes=[5, 30])
        self.assertEqual(code, runner.HUNG)
        self.assertTrue(proc.killed)
        self.assertIn("HUNG: no output for 10 minutes", log)
        self.assertGreaterEqual(proc.clock.now, 630)  # ten quiet minutes after the last line, not after the start

    def test_a_step_that_keeps_printing_is_never_hung(self):
        code, proc, _ = self.run_fake(600, writes=list(range(0, 3000, 300)), end=3000, code=0)
        self.assertEqual(code, 0)
        self.assertFalse(proc.killed)

    def test_a_step_that_ends_quietly_before_the_limit_keeps_its_status(self):
        code, _, _ = self.run_fake(600, end=100, code=3)
        self.assertEqual(code, 3)

    def test_no_limit_turns_the_watchdog_off(self):
        code, proc, _ = self.run_fake(None, end=5000, code=0)
        self.assertEqual(code, 0)
        self.assertFalse(proc.killed)

    def test_a_hung_step_fails_the_run(self):
        self.assertTrue(runner.summary([("t", runner.HUNG, 1, "x")], Path("."), 1)[-1].startswith("FAIL: t"))

    def test_the_default_is_twenty_minutes(self):
        self.assertEqual(runner.parse_args([]).hang_minutes, 20)
        self.assertEqual(runner.parse_args(["--hang-minutes", "3"]).hang_minutes, 3)


class StepEnvironment(unittest.TestCase):
    def test_a_step_is_told_nothing_of_the_session_that_runs_it(self):
        environ = {"PATH": "p", "AGENT": "x", "agents_profile": "shell", "AOS_HOME": "h", "RUST_OVERLAY_ROOT": "r",
                   "CANOA_TASK_TOKEN": "t", "CANOA_TEST_HOST": "canoa"}
        ctx = types.SimpleNamespace(environ=environ, root=Path("tree"))
        env = runner.step_env(ctx, types.SimpleNamespace(env={}))
        self.assertEqual(env["CANOA_CREDENTIAL_STORE"], "memory")
        self.assertEqual((env["PATH"], env["CANOA_TEST_HOST"]), ("p", "canoa"))
        for name in ("AGENT", "agents_profile", "AOS_HOME", "RUST_OVERLAY_ROOT", "CANOA_TASK_TOKEN"):
            self.assertNotIn(name, env)


class LeftBehind(unittest.TestCase):
    def test_what_is_left_is_named_and_the_folder_removed(self):
        with tempfile.TemporaryDirectory() as root:
            temp = Path(root) / "ctr-x"
            for name in ("canoa-asks-12-0", "canoa-asks-12-1", "ct-isolated-7/CODEX_HOME", "ct-isolated-7/t/ct9-f0-0"):
                (temp / name).mkdir(parents=True)
            object_file = temp / "canoa-asks-12-0" / "object"
            object_file.write_bytes(b"x")
            os.chmod(str(object_file), 0o400)
            said = runner.left_behind(temp, {"notes"}, {"notes", "crates/x/Microsoft/cache"})
            self.assertEqual(said, ["left behind:", "  in the run's temporary folder: 3", "    2 canoa-asks-N-N",
                                    "    1 ctN-N-N", "  added to the tree:", "    crates/x/Microsoft/cache"])
            self.assertFalse(temp.exists())

    def test_nothing_left_is_said_so(self):
        with tempfile.TemporaryDirectory() as root:
            temp = Path(root) / "ctr-x"
            (temp / "ct-isolated-7" / "t").mkdir(parents=True)
            self.assertEqual(runner.left_behind(temp, set(), set()), ["left behind: nothing"])

    def test_untracked_files_are_read_between_zeros(self):
        self.assertEqual(runner.untracked(lambda args: "a\0b/c\0"), {"a", "b/c"})


class Support(unittest.TestCase):
    def test_slow_file_entries(self):
        self.assertEqual(SLOW.rust, ["slow_one", "mod::slow_two"])
        self.assertEqual(SLOW.flutter_files, ["big_test.dart"])
        self.assertEqual(SLOW.flutter_names, ["a named test"])

    def test_a_slow_list_parses_and_every_entry_says_why(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "slow_tests.txt"
            path.write_text("# header\n\nslow_one  # a reason\nflutter: big_test.dart  # another\n", encoding="utf-8")
            slow = runner.parse_slow(path.read_text(encoding="utf-8"))
        self.assertEqual((slow.rust, slow.flutter_files), (["slow_one"], ["big_test.dart"]))

    def test_the_committed_slow_list_parses_and_every_entry_says_why(self):
        text = (Path(__file__).resolve().parent / "slow_tests.txt").read_text(encoding="utf-8")
        entries = [l for l in text.splitlines() if l.strip() and not l.startswith("#")]
        self.assertGreater(len(entries), 40)
        self.assertTrue(all("  # " in l for l in entries), [l for l in entries if "  # " not in l])

    def test_changed_files_are_committed_uncommitted_and_untracked(self):
        answers = {"merge-base": "abc\n", "diff": "a.rs\0b.rs\0", "ls-files": "new.rs\0b.rs\0"}
        seen = []

        def git(args):
            seen.append(args)
            return answers[args[0]]

        self.assertEqual(runner.changed_files(git, "origin/main"), ["a.rs", "b.rs", "new.rs"])
        self.assertEqual(seen[0], ["merge-base", "origin/main", "HEAD"])
        self.assertIn("abc", seen[1])

    def test_the_web_dist_is_set_only_when_unset(self):
        step = runner.Step("t", ["x"], "/w", "rust")
        self.assertTrue(runner.step_env(ctx("/w", []), step)["CANOA_WEB_DIST"].replace("\\", "/").endswith("crates/canoa-host/tests/site"))
        c = ctx("/w", [], environ={"CANOA_WEB_DIST": "/mine"})
        self.assertEqual(runner.step_env(c, step)["CANOA_WEB_DIST"], "/mine")
        self.assertNotIn("CANOA_OFFICE_JS", runner.step_env(ctx("/w", [], environ={"CANOA_DEPS": "/d"}), step))

    def test_failing_lines_prefer_the_errors_and_fall_back_to_the_tail(self):
        self.assertEqual(runner.failing_lines("ok\nerror[E0308]: x\nok\ntest a ... FAILED\n"), ["error[E0308]: x", "test a ... FAILED"])
        self.assertEqual(runner.failing_lines("\n".join(map(str, range(30)))), [str(n) for n in range(20, 30)])

    def test_a_run_keeps_the_log_and_reports_the_failure(self):
        with tempfile.TemporaryDirectory() as tmp:
            c = ctx(tmp, [])
            c.environ = {}
            ok = runner.Step("good", [sys.executable, "-c", "print('hi')"], tmp, "py")
            bad = runner.Step("bad", [sys.executable, "-c", "print('error: boom'); raise SystemExit(3)"], tmp, "py")
            skipped = runner.Step("gone", ["nope"], tmp, "docs", skip="nope not found")
            lines = []
            results = runner.execute(c, [ok, bad, skipped], opts(), Path(tmp) / "logs", echo=lines.append)
            self.assertEqual([(r[0], r[1]) for r in results], [("good", "ok"), ("bad", "FAIL"), ("gone", "skipped")])
            self.assertIn("    error: boom", lines)
            self.assertIn("hi", (Path(tmp) / "logs" / "01_good.log").read_text(encoding="utf-8"))
            self.assertTrue(runner.summary(results, Path(tmp), 1)[-1].startswith("FAIL: bad"))


if __name__ == "__main__":
    unittest.main()
