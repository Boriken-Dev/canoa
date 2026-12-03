import gzip
import os
import tempfile
import unittest
from pathlib import Path

import web_files

BOOTSTRAP = (
    '_flutter.buildConfig = {"builds":[{"compileTarget":"dart2js","renderer":"canvaskit","mainJsPath":"main.dart.js"}]};\n'
    'const config = { fontFallbackBaseUrl: "assets/fonts/fallback/", canvasKitBaseUrl: "canvaskit" };\n'
)
INDEX = (
    '<html><head><link rel="manifest" href="manifest.json"><link rel="stylesheet" href="splash.css">'
    '<link rel="preload" href="assets/FontManifest.json" as="fetch">'
    '<link rel="preload" href="assets/fonts/MaterialIcons-Regular.otf" as="fetch"></head>'
    '<body><script src="splash.js"></script><script src="flutter_bootstrap.js" async></script>' + "x" * 3000
)


def site(root: Path, bootstrap: str = BOOTSTRAP, rebuild: bool = False) -> Path:
    (root / "canvaskit" / "chromium").mkdir(parents=True, exist_ok=rebuild)
    (root / "flutter_bootstrap.js").write_text(bootstrap, encoding="utf-8")
    (root / "main.dart.js").write_text("// code\n" * 400, encoding="utf-8")
    (root / "canvaskit" / "canvaskit.wasm").write_bytes(b"\0asm" + b"\x01" * 3000)
    (root / "index.html").write_text(INDEX, encoding="utf-8")
    (root / "assets" / "fonts").mkdir(parents=True, exist_ok=True)
    (root / "assets" / "FontManifest.json").write_text('[{"family":"Roboto"}]', encoding="utf-8")
    (root / "assets" / "fonts" / "MaterialIcons-Regular.otf").write_bytes(b"icons")
    (root / "splash.js").write_text("// splash\n", encoding="utf-8")
    (root / "splash.css").write_text("/* splash */\n", encoding="utf-8")
    (root / "manifest.json").write_text('{"name":"Canoa"}', encoding="utf-8")
    return root


class VersionFilesTests(unittest.TestCase):
    def test_the_script_and_the_engine_folder_are_named_for_their_contents_and_the_bootstrap_says_so(self):
        with tempfile.TemporaryDirectory() as tmp:
            dist = site(Path(tmp))
            renamed = web_files.version_files(dist)
            script, folder = renamed["main.dart.js"], renamed["canvaskit"]
            self.assertRegex(script, r"^main\.dart\.[0-9a-f]{16}\.js$")
            self.assertRegex(folder, r"^[0-9a-f]{16}$")
            self.assertTrue((dist / script).is_file())
            self.assertTrue((dist / folder / "canvaskit.wasm").is_file())
            self.assertTrue((dist / folder / "chromium").is_dir())
            self.assertFalse((dist / "main.dart.js").exists())
            self.assertFalse((dist / "canvaskit").exists())
            text = (dist / renamed["flutter_bootstrap.js"]).read_text(encoding="utf-8")
            self.assertIn(f'"mainJsPath":"{script}"', text)
            self.assertIn(f'canvasKitBaseUrl: "{folder}"', text)

    def test_the_other_start_files_and_the_assets_carry_a_digest_and_the_page_and_the_engine_ask_for_them_so(self):
        with tempfile.TemporaryDirectory() as tmp:
            dist = site(Path(tmp))
            renamed = web_files.version_files(dist)
            for name in ("splash.js", "splash.css", "manifest.json"):
                self.assertRegex(renamed[name], r"^\w+\.[0-9a-f]{16}\.\w+$")
                self.assertTrue((dist / renamed[name]).is_file(), name)
                self.assertFalse((dist / name).exists(), name)
            self.assertFalse((dist / "flutter_bootstrap.js").exists())
            self.assertRegex(renamed["flutter_bootstrap.js"], r"^flutter_bootstrap\.[0-9a-f]{16}\.js$")
            base = renamed["assets"].split("/")[0]
            self.assertRegex(base, r"^[0-9a-f]{16}$")
            self.assertTrue((dist / base / "assets" / "FontManifest.json").is_file())
            self.assertFalse((dist / "assets").exists())
            text = (dist / renamed["flutter_bootstrap.js"]).read_text(encoding="utf-8")
            self.assertIn(f'assetBase: "{base}/", fontFallbackBaseUrl: "{base}/assets/fonts/fallback/"', text)
            page = (dist / "index.html").read_text(encoding="utf-8")
            for name in ("splash.js", "splash.css", "manifest.json", "flutter_bootstrap.js"):
                self.assertIn(f'"{renamed[name]}"', page)
                self.assertNotIn(f'"{name}"', page)
            self.assertIn(f'href="{base}/assets/FontManifest.json"', page)
            self.assertIn(f'href="{base}/assets/fonts/MaterialIcons-Regular.otf"', page)
            self.assertNotIn('href="assets/', page)

    def test_a_change_to_a_start_file_or_an_asset_changes_its_name_and_no_other(self):
        with tempfile.TemporaryDirectory() as one, tempfile.TemporaryDirectory() as two:
            first = web_files.version_files(site(Path(one)))
            other = site(Path(two))
            (other / "splash.css").write_text("/* other */\n", encoding="utf-8")
            (other / "assets" / "fonts" / "MaterialIcons-Regular.otf").write_bytes(b"other icons")
            second = web_files.version_files(other)
            self.assertNotEqual(first["splash.css"], second["splash.css"])
            self.assertNotEqual(first["assets"], second["assets"])
            self.assertEqual(first["splash.js"], second["splash.js"])
            self.assertEqual(first["manifest.json"], second["manifest.json"])

    def test_the_same_files_get_the_same_names_and_other_files_other_names(self):
        with tempfile.TemporaryDirectory() as one, tempfile.TemporaryDirectory() as two:
            first = web_files.version_files(site(Path(one)))
            same = web_files.version_files(site(Path(two)))
            self.assertEqual(first, same)
        with tempfile.TemporaryDirectory() as tmp:
            dist = site(Path(tmp))
            (dist / "main.dart.js").write_text("// other code\n" * 400, encoding="utf-8")
            self.assertNotEqual(web_files.version_files(dist)["main.dart.js"], first["main.dart.js"])

    def test_what_an_earlier_build_left_in_the_folder_goes_before_the_new_names_are_made(self):
        with tempfile.TemporaryDirectory() as tmp:
            dist = site(Path(tmp))
            first = web_files.version_files(dist)
            web_files.precompress(dist)
            # Flutter writes its two names again into the same folder, beside what the first build left.
            site(dist, rebuild=True)
            second = web_files.version_files(dist)
            self.assertEqual(first, second)
            self.assertEqual(sorted(p.name for p in dist.glob("main.dart.*")), [second["main.dart.js"]])
            self.assertEqual(sorted(p.name for p in dist.glob("splash.*")), sorted([second["splash.js"], second["splash.css"]]))
            self.assertEqual(sorted(p.name for p in dist.iterdir() if p.is_dir()), sorted([second["canvaskit"], second["assets"].split("/")[0]]))

    def test_a_bootstrap_that_says_something_else_stops_the_build(self):
        for bootstrap in (BOOTSTRAP.replace("canvasKitBaseUrl", "canvasKit"), BOOTSTRAP.replace('"mainJsPath":"main.dart.js"', '"mainJsPath":"app.js"')):
            with tempfile.TemporaryDirectory() as tmp:
                with self.assertRaisesRegex(RuntimeError, "single"):
                    web_files.version_files(site(Path(tmp), bootstrap))

    def test_a_page_that_does_not_ask_for_a_file_as_expected_stops_the_build(self):
        with tempfile.TemporaryDirectory() as tmp:
            dist = site(Path(tmp))
            (dist / "index.html").write_text(INDEX.replace('href="splash.css"', 'href="other.css"'), encoding="utf-8")
            with self.assertRaisesRegex(RuntimeError, "splash.css"):
                web_files.version_files(dist)

    def test_a_missing_file_stops_the_build(self):
        with tempfile.TemporaryDirectory() as tmp:
            dist = site(Path(tmp))
            (dist / "main.dart.js").unlink()
            with self.assertRaisesRegex(RuntimeError, "main.dart.js"):
                web_files.version_files(dist)


class PrecompressTests(unittest.TestCase):
    def test_large_files_the_page_loads_get_a_gzip_that_reads_back_and_small_or_incompressible_ones_do_not(self):
        with tempfile.TemporaryDirectory() as tmp:
            dist = site(Path(tmp))
            (dist / "0123456789abcdef" / "assets" / "fonts" / "fallback").mkdir(parents=True)
            (dist / "0123456789abcdef" / "assets" / "fonts" / "fallback" / "Noto.ttf").write_bytes(b"glyph" * 2000)
            (dist / "small.js").write_text("x = 1;")
            (dist / "random.wasm").write_bytes(os.urandom(4096))
            count, raw, coded = web_files.precompress(dist)
            self.assertEqual(count, 2)
            self.assertLess(coded, raw)
            self.assertEqual(gzip.decompress((dist / "main.dart.js.gz").read_bytes()), (dist / "main.dart.js").read_bytes())
            self.assertTrue((dist / "canvaskit" / "canvaskit.wasm.gz").is_file())
            for left_alone in ("index.html.gz", "small.js.gz", "random.wasm.gz", "0123456789abcdef/assets/fonts/fallback/Noto.ttf.gz"):
                self.assertFalse((dist / left_alone).exists(), left_alone)
            self.assertEqual(list(dist.rglob("Noto.ttf.gz")), [])

    def test_the_bytes_are_the_same_each_time_and_a_gzip_of_a_file_that_no_longer_compresses_goes(self):
        with tempfile.TemporaryDirectory() as tmp:
            dist = site(Path(tmp))
            web_files.precompress(dist)
            first = (dist / "main.dart.js.gz").read_bytes()
            (dist / "main.dart.js.gz").unlink()
            web_files.precompress(dist)
            self.assertEqual((dist / "main.dart.js.gz").read_bytes(), first)
            (dist / "main.dart.js").write_bytes(os.urandom(4096))
            web_files.precompress(dist)
            self.assertFalse((dist / "main.dart.js.gz").exists())

    def test_a_gzip_whose_file_is_gone_goes(self):
        with tempfile.TemporaryDirectory() as tmp:
            dist = site(Path(tmp))
            (dist / "old.js.gz").write_bytes(b"gzip of a file this build no longer has")
            web_files.precompress(dist)
            self.assertFalse((dist / "old.js.gz").exists())
            self.assertTrue((dist / "main.dart.js.gz").exists())

    def test_a_gzip_is_newer_than_its_file(self):
        with tempfile.TemporaryDirectory() as tmp:
            dist = site(Path(tmp))
            web_files.precompress(dist)
            self.assertGreaterEqual((dist / "main.dart.js.gz").stat().st_mtime_ns, (dist / "main.dart.js").stat().st_mtime_ns)


if __name__ == "__main__":
    unittest.main()
