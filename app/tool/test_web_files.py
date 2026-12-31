import gzip
import json
import os
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

import brand as brand_file
import web_files

BOOTSTRAP = (
    '_flutter.buildConfig = {"builds":[{"compileTarget":"dart2js","renderer":"canvaskit","mainJsPath":"main.dart.js"}]};\n'
    'const config = { fontFallbackBaseUrl: "assets/fonts/fallback/", canvasKitBaseUrl: "canvaskit" };\n'
)
INDEX = (
    '<html><head><script src="caney_mode.js"></script><link rel="manifest" href="manifest.json"><link rel="stylesheet" href="caney_splash.css">'
    '<link rel="stylesheet" href="splash.css">'
    '<link rel="preload" href="assets/FontManifest.json" as="fetch">'
    '<link rel="preload" href="assets/fonts/MaterialIcons-Regular.otf" as="fetch"></head>'
    '<body><script src="caney_splash.js"></script><script src="caney_bootstrap.js"></script>'
    '<script src="flutter_bootstrap.js" async></script>' + "x" * 3000
)


def site(root: Path, bootstrap: str = BOOTSTRAP, rebuild: bool = False, parts: int = 0) -> Path:
    (root / "canvaskit" / "chromium").mkdir(parents=True, exist_ok=rebuild)
    (root / "flutter_bootstrap.js").write_text(bootstrap, encoding="utf-8")
    asks = "".join(f'deferredPartUris:["main.dart.js_{n}.part.js"],\n' for n in range(1, parts + 1))
    (root / "main.dart.js").write_text("// code\n" * 400 + asks, encoding="utf-8")
    for n in range(1, parts + 1):
        (root / f"main.dart.js_{n}.part.js").write_text(f"// library {n}\n" * 300, encoding="utf-8")
    (root / "canvaskit" / "canvaskit.wasm").write_bytes(b"\0asm" + b"\x01" * 3000)
    (root / "index.html").write_text(INDEX, encoding="utf-8")
    (root / "assets" / "fonts").mkdir(parents=True, exist_ok=True)
    (root / "assets" / "FontManifest.json").write_text('[{"family":"Roboto"}]', encoding="utf-8")
    (root / "assets" / "fonts" / "MaterialIcons-Regular.otf").write_bytes(b"icons")
    (root / "caney_mode.js").write_text("// mode\n", encoding="utf-8")
    (root / "caney_splash.js").write_text("// splash\n", encoding="utf-8")
    (root / "caney_splash.css").write_text("/* caney's splash */\n", encoding="utf-8")
    (root / "caney_bootstrap.js").write_text("fetch(`assets/fonts/monospace/${name}`)\n", encoding="utf-8")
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
            for name in ("caney_bootstrap.js", "caney_mode.js", "caney_splash.js", "caney_splash.css", "splash.css", "manifest.json"):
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
            for name in web_files.PAGE_FILES:
                self.assertIn(f'"{renamed[name]}"', page)
                self.assertNotIn(f'"{name}"', page)
            self.assertIn(f'href="{base}/assets/FontManifest.json"', page)
            self.assertIn(f'href="{base}/assets/fonts/MaterialIcons-Regular.otf"', page)
            self.assertNotIn('href="assets/', page)

    def test_the_page_takes_its_monospace_face_from_the_folder_the_assets_moved_to(self):
        with tempfile.TemporaryDirectory() as tmp:
            dist = site(Path(tmp))
            fonts = Path(__file__).resolve().parents[1] / "assets" / "fonts"
            web_files.monospace_face(dist, fonts)
            renamed = web_files.version_files(dist)
            face = f"{renamed['assets']}/fonts/monospace/"
            self.assertIn(f"`{face}${{name}}`", (dist / renamed["caney_bootstrap.js"]).read_text(encoding="utf-8"))
            for name, source in web_files.MONOSPACE_FACE.items():
                self.assertEqual((dist / face / name).read_bytes(), (fonts / source).read_bytes())

    def test_a_change_to_a_start_file_or_an_asset_changes_its_name_and_no_other(self):
        with tempfile.TemporaryDirectory() as one, tempfile.TemporaryDirectory() as two:
            first = web_files.version_files(site(Path(one)))
            other = site(Path(two))
            (other / "splash.css").write_text("/* other */\n", encoding="utf-8")
            (other / "assets" / "fonts" / "MaterialIcons-Regular.otf").write_bytes(b"other icons")
            second = web_files.version_files(other)
            self.assertNotEqual(first["splash.css"], second["splash.css"])
            self.assertNotEqual(first["assets"], second["assets"])
            self.assertEqual(first["caney_splash.css"], second["caney_splash.css"])
            self.assertEqual(first["caney_splash.js"], second["caney_splash.js"])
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
            self.assertEqual(sorted(p.name for p in dist.glob("*splash.*")), sorted(second[name] for name in ("splash.css", "caney_splash.js", "caney_splash.css")))
            self.assertEqual(sorted(p.name for p in dist.glob("*bootstrap.*")), sorted(second[name] for name in ("flutter_bootstrap.js", "caney_bootstrap.js")))
            self.assertEqual(sorted(p.name for p in dist.iterdir() if p.is_dir()), sorted([second["canvaskit"], second["assets"].split("/")[0]]))

    def test_each_deferred_part_is_named_for_its_contents_and_the_script_asks_for_it_by_that_name(self):
        with tempfile.TemporaryDirectory() as tmp:
            dist = site(Path(tmp), parts=2)
            renamed = web_files.version_files(dist)
            script = (dist / renamed["main.dart.js"]).read_text(encoding="utf-8")
            for name in ("main.dart.js_1.part.js", "main.dart.js_2.part.js"):
                self.assertRegex(renamed[name], r"^main\.dart\.js_\d\.[0-9a-f]{16}\.part\.js$")
                self.assertTrue((dist / renamed[name]).is_file(), name)
                self.assertFalse((dist / name).exists(), name)
                self.assertIn(f'"{renamed[name]}"', script)
                self.assertNotIn(f'"{name}"', script)

    def test_a_change_to_a_part_changes_its_name_and_the_scripts_and_no_other_part(self):
        with tempfile.TemporaryDirectory() as one, tempfile.TemporaryDirectory() as two:
            first = web_files.version_files(site(Path(one), parts=2))
            other = site(Path(two), parts=2)
            (other / "main.dart.js_2.part.js").write_text("// other library\n" * 300, encoding="utf-8")
            second = web_files.version_files(other)
            self.assertEqual(first["main.dart.js_1.part.js"], second["main.dart.js_1.part.js"])
            self.assertNotEqual(first["main.dart.js_2.part.js"], second["main.dart.js_2.part.js"])
            self.assertNotEqual(first["main.dart.js"], second["main.dart.js"])

    def test_a_part_the_script_does_not_ask_for_goes_and_one_it_asks_for_that_is_missing_stops_the_build(self):
        with tempfile.TemporaryDirectory() as tmp:
            dist = site(Path(tmp), parts=1)
            (dist / "main.dart.js_7.part.js").write_text("// left by an earlier build\n" * 100, encoding="utf-8")
            web_files.version_files(dist)
            self.assertEqual(len(list(dist.glob("main.dart.js_*.part.js"))), 1)
        with tempfile.TemporaryDirectory() as tmp:
            dist = site(Path(tmp), parts=2)
            (dist / "main.dart.js_2.part.js").unlink()
            with self.assertRaisesRegex(RuntimeError, "main.dart.js_2.part.js"):
                web_files.version_files(dist)

    def test_the_parts_an_earlier_build_named_go_when_the_folder_is_built_again(self):
        with tempfile.TemporaryDirectory() as tmp:
            dist = site(Path(tmp), parts=1)
            first = web_files.version_files(dist)
            web_files.precompress(dist)
            site(dist, rebuild=True, parts=1)
            second = web_files.version_files(dist)
            self.assertEqual(first, second)
            self.assertEqual([p.name for p in dist.glob("main.dart.js_*")], [second["main.dart.js_1.part.js"]])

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

    def test_a_deferred_part_gets_a_gzip_like_the_script(self):
        with tempfile.TemporaryDirectory() as tmp:
            dist = site(Path(tmp), parts=1)
            renamed = web_files.version_files(dist)
            web_files.precompress(dist)
            part = dist / renamed["main.dart.js_1.part.js"]
            self.assertEqual(gzip.decompress(part.with_name(part.name + ".gz").read_bytes()), part.read_bytes())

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


WEB = Path(__file__).resolve().parents[1] / "web"
DEFAULT = brand_file.load(brand_file.DEFAULT_FILE)
ANOTHER = {
    "name": "Agents",
    "short_name": "Ag",
    "accent": "#112233",
    "accent_on_dark": "#AABBCC",
    "config_file": "agents.cfg",
}


def sources(root: Path) -> Path:
    for name in ("index.html", "manifest.json", "splash.css"):
        shutil.copyfile(WEB / name, root / name)
    return root


class BrandPagesTests(unittest.TestCase):
    def test_chromium_uses_the_brands_accents_and_visible_static_labels(self):
        root = WEB.parent.parent / "clients" / "browser" / "chromium"
        written = {**DEFAULT.page_names(), "program": DEFAULT.program, "on_accent": "#FFFFFF", "on_accent_on_dark": "#241707"}
        brand = {**ANOTHER, "program": "agents", "on_accent": "#FFFFFF", "on_accent_on_dark": "#241707"}
        for name in ("manifest.json", "manifest.debug.json", "acp-request.html", "welcome.html", "permissions.html", "pages.css"):
            text = (root / name).read_text(encoding="utf-8")
            rendered = web_files.brand_text(text, f"chromium/{name}", written, brand)
            self.assertNotIn("Canoa", rendered, name)
            if name == "pages.css":
                self.assertIn("--accent: #112233;", rendered)
                self.assertIn("--accent: #AABBCC;", rendered)
            else:
                self.assertIn("Agents", rendered, name)
            if name == "permissions.html":
                self.assertNotIn("canoa", rendered)
                self.assertIn("<code>agents pair --native</code>", rendered)
                self.assertIn("<code>agents serve --program --mcp-offers</code>", rendered)

    def test_a_build_of_the_default_brand_changes_nothing(self):
        with tempfile.TemporaryDirectory() as tmp:
            dist = sources(Path(tmp))
            self.assertEqual(web_files.brand_pages(dist, DEFAULT.page_names(), DEFAULT.page_names()), [])
            for name in ("index.html", "manifest.json", "splash.css"):
                self.assertEqual((dist / name).read_bytes(), (WEB / name).read_bytes(), name)

    def test_the_mark_is_filled_by_the_style_and_not_by_the_page(self):
        page = (WEB / "index.html").read_text(encoding="utf-8")
        style = (WEB / "splash.css").read_text(encoding="utf-8")
        self.assertNotIn(DEFAULT.accent, page)
        self.assertEqual(style.count(DEFAULT.accent), 1)
        self.assertEqual(style.count(DEFAULT.dark_accent), 1)

    def test_another_brand_has_its_name_accents_and_configuration_file_in_the_page_the_manifest_and_the_style(self):
        with tempfile.TemporaryDirectory() as tmp:
            dist = sources(Path(tmp))
            changed = web_files.brand_pages(dist, DEFAULT.page_names(), ANOTHER)
            self.assertEqual(sorted(changed), ["index.html", "manifest.json", "splash.css"])
            page = (dist / "index.html").read_text(encoding="utf-8")
            self.assertIn("<title>Agents</title>", page)
            self.assertIn('content="Agents multi-session agent chat."', page)
            self.assertIn(">Loading Agents…</p>", page)
            self.assertIn('data-es-text="Cargando Agents…"', page)
            self.assertIn('<meta name="host-index" content="agents.cfg">', page)
            self.assertNotIn("Canoa", page)
            self.assertNotIn("canoa.cfg", page)
            manifest = json.loads((dist / "manifest.json").read_text(encoding="utf-8"))
            self.assertEqual((manifest["name"], manifest["short_name"]), ("Agents", "Ag"))
            style = (dist / "splash.css").read_text(encoding="utf-8")
            self.assertIn("--splash-mark: #112233;", style)
            self.assertIn("--splash-mark-dark: #AABBCC;", style)
            self.assertNotIn(DEFAULT.accent, style)
            self.assertNotIn(DEFAULT.dark_accent, style)

    def test_a_name_with_markup_or_quotes_is_written_so_the_page_and_the_manifest_still_read(self):
        with tempfile.TemporaryDirectory() as tmp:
            dist = sources(Path(tmp))
            name = 'A & "B" <C>'
            web_files.brand_pages(dist, DEFAULT.page_names(), {**ANOTHER, "name": name, "short_name": name})
            page = (dist / "index.html").read_text(encoding="utf-8")
            self.assertIn("<title>A &amp; &quot;B&quot; &lt;C&gt;</title>", page)
            self.assertNotIn("<C>", page)
            self.assertEqual(json.loads((dist / "manifest.json").read_text(encoding="utf-8"))["name"], name)

    def test_a_page_that_does_not_hold_what_the_brand_replaces_is_refused(self):
        with tempfile.TemporaryDirectory() as tmp:
            dist = sources(Path(tmp))
            (dist / "index.html").write_text("<html><title>Something else</title></html>", encoding="utf-8")
            with self.assertRaisesRegex(RuntimeError, "index.html does not hold"):
                web_files.brand_pages(dist, DEFAULT.page_names(), ANOTHER)

    def test_a_build_names_the_brands_page_values_and_the_default_file_is_the_one_the_sources_are_written_with(self):
        names = DEFAULT.page_names()
        self.assertEqual(names["config_file"], "canoa.cfg")
        self.assertEqual(set(names), set(ANOTHER))
        self.assertEqual(names["accent_on_dark"], DEFAULT.dark_accent)


def dart_program() -> str | None:
    """The Dart of the Flutter in FLUTTER_ROOT, else the one on PATH."""
    root = os.environ.get("FLUTTER_ROOT")
    if root:
        for name in ("dart.bat", "dart"):
            if (Path(root) / "bin" / name).is_file():
                return str(Path(root) / "bin" / name)
    return shutil.which("dart")


class CaneyFilesTests(unittest.TestCase):
    @unittest.skipUnless(dart_program(), "needs Dart: FLUTTER_ROOT or dart on PATH, and app's packages fetched")
    def test_the_start_files_that_are_caneys_are_as_caney_writes_them(self):
        answer = subprocess.run(
            [dart_program(), "run", "caney:web", "--check", "--to", "web"],
            cwd=WEB.parent, capture_output=True, text=True, timeout=300,
        )
        self.assertEqual(answer.returncode, 0, answer.stdout + answer.stderr)

    def test_the_page_loads_caneys_splash_and_bootstrap_before_its_own(self):
        page = (WEB / "index.html").read_text(encoding="utf-8")
        order = [page.index(each) for each in ('src="caney_mode.js"', 'href="caney_splash.css"', 'href="splash.css"', 'src="caney_splash.js"', 'src="caney_bootstrap.js"', 'src="flutter_bootstrap.js"')]
        self.assertEqual(order, sorted(order))
        self.assertFalse((WEB / "splash.js").exists())


if __name__ == "__main__":
    unittest.main()


class GuatiaoModuleTests(unittest.TestCase):
    """The WebAssembly module of the forms is named for its contents, the page says the name, and it is compressed."""

    def with_module(self, root: Path, body: bytes = b"\0asm" + b"\x02" * 4000) -> Path:
        dist = site(root)
        page = (dist / "index.html").read_text(encoding="utf-8")
        (dist / "index.html").write_text(page.replace("<body>", f"<head2>{web_files.GUATIAO_META}</head2><body>"), encoding="utf-8")
        (dist / "guatiao").mkdir()
        (dist / "guatiao" / "guatiao_intake.wasm").write_bytes(body)
        return dist

    def test_the_module_carries_its_digest_and_the_page_names_it_so(self):
        with tempfile.TemporaryDirectory() as tmp:
            dist = self.with_module(Path(tmp))
            renamed = web_files.version_files(dist)
            named = renamed[web_files.GUATIAO_MODULE]
            self.assertRegex(named, r"^guatiao/guatiao_intake\.[0-9a-f]{16}\.wasm$")
            self.assertTrue((dist / named).is_file())
            self.assertFalse((dist / web_files.GUATIAO_MODULE).exists())
            page = (dist / "index.html").read_text(encoding="utf-8")
            self.assertIn(f'<meta name="guatiao-module" content="{named}">', page)
            self.assertNotIn(web_files.GUATIAO_META, page)

    def test_another_module_has_another_name_and_an_earlier_one_does_not_stay(self):
        with tempfile.TemporaryDirectory() as one, tempfile.TemporaryDirectory() as two:
            first = web_files.version_files(self.with_module(Path(one)))[web_files.GUATIAO_MODULE]
            other = self.with_module(Path(two), b"\0asm" + b"\x03" * 4000)
            (other / first).write_bytes(b"left by an earlier build")
            (other / (first + ".gz")).write_bytes(b"its gzip form")
            second = web_files.version_files(other)[web_files.GUATIAO_MODULE]
            self.assertNotEqual(first, second)
            self.assertFalse((other / first).exists())
            self.assertFalse((other / (first + ".gz")).exists())

    def test_a_page_that_does_not_name_the_module_stops_the_build(self):
        with tempfile.TemporaryDirectory() as tmp:
            dist = site(Path(tmp))
            (dist / "guatiao").mkdir()
            (dist / "guatiao" / "guatiao_intake.wasm").write_bytes(b"\0asm" + b"\x02" * 4000)
            with self.assertRaisesRegex(RuntimeError, "guatiao module"):
                web_files.version_files(dist)

    def test_the_named_module_is_compressed(self):
        with tempfile.TemporaryDirectory() as tmp:
            dist = self.with_module(Path(tmp))
            named = web_files.version_files(dist)[web_files.GUATIAO_MODULE]
            web_files.precompress(dist)
            self.assertTrue((dist / (named + ".gz")).is_file())
