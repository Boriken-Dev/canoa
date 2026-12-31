"""What a web build gets so that a page served over a network starts quickly: names that carry the contents, and a smaller copy of each large file.

Both run on the build's output folder after Flutter and write nothing but there; no network, no fetch.

- `version_files` renames what a release build leaves under a fixed name and the host would have to ask about at every start:
  `main.dart.js` becomes `main.dart.<digest>.js`, each deferred part of it (`main.dart.js_N.part.js`, one for each library the
  app loads on first use) becomes `main.dart.js_N.<digest>.part.js` and the script is told the new names, `canvaskit/` and
  `assets/` move under folders named by a digest, and the bootstraps, the splash's script and styles and the manifest carry theirs; `index.html`
  names them all. The host sends a file whose name or folder holds such a digest with `Cache-Control: ... immutable`, so a
  returning browser reads them from its cache with no request, and a new build is a new name. Only `index.html` (and the host's list, the brand's configuration file) is asked about at each start.
- `brand_pages` says the brand's name, short name, accents and configuration file in the page, the manifest and the splash style,
  which the sources write with the default brand's.
- `precompress` writes `NAME.gz` (and `NAME.br` when the `brotli` module is installed) beside each large file the page loads;
  the host sends it, by `Accept-Encoding`, instead of the original.
"""
from __future__ import annotations

import base64
import gzip
import hashlib
import html
import json
import re
import shutil
from collections.abc import Mapping
from pathlib import Path

# What the bootstrap names today, and the line of app/web/flutter_bootstrap.js that says where the engine's files are.
MAIN_NAME = "main.dart.js"
# The files dart2js writes for the libraries imported `deferred as`; the script names them in `deferredPartUris`.
PART_PATTERN = re.compile(r"main\.dart\.js_(\d+)\.part\.js")
BUILD_CONFIG_MAIN = '"mainJsPath":"main.dart.js"'
CANVASKIT_SETTING = 'canvasKitBaseUrl: "canvaskit"'
FALLBACK_SETTING = 'fontFallbackBaseUrl: "assets/fonts/fallback/"'
# Where caney_bootstrap.js asks for the face a page draws `monospace` with, and the fonts the build gives it.
MONOSPACE_FOLDER = "assets/fonts/monospace/"
MONOSPACE_FACE = {"regular.ttf": "SourceCodePro-Regular.otf", "bold.ttf": "SourceCodePro-Bold.otf"}
# The other files `index.html` names for the start, each renamed for its contents when the build has it.
PAGE_FILES = ("flutter_bootstrap.js", "caney_bootstrap.js", "caney_mode.js", "caney_splash.js", "caney_splash.css", "splash.css", "manifest.json")

# The WebAssembly module of guatiao's forms (app/tool/build_guatiao.py) and the meta tag of `index.html` that tells the app where it is.
GUATIAO_MODULE = "guatiao/guatiao_intake.wasm"
GUATIAO_META = f'<meta name="guatiao-module" content="{GUATIAO_MODULE}">'

# The files worth sending in a smaller form, by extension, and the smallest worth it.
COMPRESSIBLE = {".js", ".wasm", ".json", ".css", ".svg", ".ttf", ".otf", ".html"}
MIN_BYTES = 1024
# Fetched one at a time, only when a glyph needs one: not worth doubling what the host carries.
SKIPPED_FOLDER = "assets/fonts/fallback/"
# `index.html` is read whole by a server that moves the page below a prefix.
SKIPPED_NAMES = {"index.html"}


def _escaped(kind: str, text: str) -> str:
    """`text` as it is written inside the markup (`html`) or the string (`json`) of a page file."""
    if kind in ("html", "xml"):
        return html.escape(text, quote=True)
    if kind in ("json", "js"):
        quoted = json.dumps(text, ensure_ascii=False)[1:-1]
        return quoted.replace("'", r"\u0027") if kind == "js" else quoted
    return text


# What a file of the page says of the brand, as the sources of `app/web` write it: the text with `{}` where the value goes, and
# which value of the brand it is.
BRANDED = json.loads(Path(__file__).with_name("branded.json").read_text(encoding="utf-8"))


def brand_pages(dist: Path, written: Mapping[str, str], brand: Mapping[str, str]) -> list[str]:
    """Says the brand's names in the files of the page that carry the default brand's.

    `written` and `brand` hold `name`, `short_name`, `accent`, `accent_on_dark` and `config_file`: the values the sources of `app/web`
    are written with (the default brand's) and the ones this build carries. The page (`index.html`: its title, description, the
    loading line in English and Spanish and the `host-index` the bootstrap asks for), the manifest (`name` and `short_name`) and the
    splash style (the mark's fill, light and dark) are rewritten; a build of the default brand changes nothing. Returns the files it
    changed.

    Raises when a file does not hold what a differing value replaces, so that a page written another way is looked at and not served
    under the default brand's names.
    """
    changed: list[str] = []
    for name in BRANDED:
        path = dist / name
        if "/" in name or not path.is_file():
            continue
        before = path.read_bytes().decode("utf-8")
        text = brand_text(before, name, written, brand)
        if text != before:
            path.write_text(text, encoding="utf-8", newline="")
            changed.append(name)
    return changed


def brand_text(text: str, name: str, written: Mapping[str, str], brand: Mapping[str, str]) -> str:
    """Apply the rules for one source, checking them against its original text."""
    substitutions = {}
    for kind, pattern, key in BRANDED.get(name, ()):
        was = pattern.replace("{}", _escaped(kind, written[key]))
        if was not in text:
            raise RuntimeError(f"{name} does not hold {was!r}, which the brand's {key} replaces")
        new = pattern.replace("{}", _escaped(kind, brand[key]))
        if was != new:
            substitutions[was] = new
    if not substitutions:
        return text
    matches = re.compile("|".join(map(re.escape, substitutions)))
    return matches.sub(lambda match: substitutions[match[0]], text)


def brand_splash(dist: Path, written: Path, icon: Path) -> None:
    """Draw the icon's silhouette in the splash's light or dark accent."""
    if written == icon:
        return
    drawing = icon.read_bytes()
    if drawing == written.read_bytes():
        return
    page = dist / "index.html"
    text = page.read_bytes().decode("utf-8")
    slot = re.compile(r'(<div class="caney-splash-mark" aria-hidden="true">\s*)<svg\b.*?</svg>', re.DOTALL)
    if len(slot.findall(text)) != 1:
        raise RuntimeError("index.html must have one SVG in the splash mark")
    # Loading SVG as an image keeps its own shapes and transparent cuts. The mask uses only its alpha.
    image = base64.b64encode(drawing).decode("ascii")
    mark = (
        '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">\n'
        '          <mask id="splash-icon" mask-type="alpha" maskUnits="userSpaceOnUse" x="0" y="0" width="64" height="64">\n'
        f'            <image width="64" height="64" href="data:image/svg+xml;base64,{image}"/>\n'
        '          </mask>\n'
        '          <rect width="64" height="64" mask="url(#splash-icon)"/>\n'
        '        </svg>'
    )
    text = slot.sub(lambda match: match[1] + mark, text)
    page.write_text(text, encoding="utf-8", newline="")


def text_on_accent(accent: str) -> str:
    """White or the app's dark brown, whichever has greater contrast with the accent."""
    def luminance(color: str) -> float:
        channels = (int(color[i:i + 2], 16) / 255 for i in (1, 3, 5))
        return sum(weight * (c / 12.92 if c <= 0.03928 else ((c + 0.055) / 1.055) ** 2.4)
                   for weight, c in zip((0.2126, 0.7152, 0.0722), channels))

    dark = "#241707"
    background = luminance(accent) + 0.05
    return "#FFFFFF" if 1.05 / background >= background / (luminance(dark) + 0.05) else dark


def digest(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()[:16]


def monospace_face(dist: Path, fonts: Path) -> None:
    """Puts the app's fixed-width font of the folder `fonts` where the page takes its `monospace` face: a browser gives a page none."""
    folder = dist / MONOSPACE_FOLDER
    folder.mkdir(parents=True, exist_ok=True)
    for name, source in MONOSPACE_FACE.items():
        (folder / name).write_bytes((fonts / source).read_bytes())


def version_files(dist: Path) -> dict[str, str]:
    """Names what the page loads at its start after its contents, and tells the files that ask for it.

    `main.dart.js`, the engine's `canvaskit/`, the files of `PAGE_FILES` the build has get the
    digest of their bytes in their name, and `assets/` moves under a folder named by the digest of everything in it, which the
    bootstrap gives the engine as `assetBase`. `index.html` then names them all; it alone is asked about at each start.

    Raises when the bootstrap or the page does not say what this expects: a Flutter that wrote them another way must be looked
    at, not served under names no request matches.
    """
    bootstrap = dist / "flutter_bootstrap.js"
    main = dist / MAIN_NAME
    engine = dist / "canvaskit"
    wasm = engine / "canvaskit.wasm"
    assets = dist / "assets"
    index = dist / "index.html"
    for needed in (bootstrap, main, wasm, assets / "FontManifest.json", index):
        if not needed.is_file():
            raise RuntimeError(f"{needed.name} is not in the web build: its files cannot be named for their contents")
    text = bootstrap.read_text(encoding="utf-8")
    for line in (BUILD_CONFIG_MAIN, CANVASKIT_SETTING, FALLBACK_SETTING):
        if text.count(line) != 1:
            raise RuntimeError(f"flutter_bootstrap.js has no single {line}: Flutter's bootstrap changed, or app/web/flutter_bootstrap.js lost its setting")
    forget_earlier(dist)
    parts = name_parts(dist, main)
    script = f"main.dart.{digest(main)}.js"
    folder = digest(wasm)
    base = tree_digest(assets)
    main.rename(dist / script)
    engine.rename(dist / folder)
    (dist / base).mkdir()
    assets.rename(dist / base / "assets")
    text = (
        text.replace(BUILD_CONFIG_MAIN, f'"mainJsPath":"{script}"')
        .replace(CANVASKIT_SETTING, f'canvasKitBaseUrl: "{folder}"')
        .replace(FALLBACK_SETTING, f'assetBase: "{base}/", fontFallbackBaseUrl: "{base}/assets/fonts/fallback/"')
    )
    bootstrap.write_text(text, encoding="utf-8", newline="")
    start = dist / "caney_bootstrap.js"
    if start.is_file():
        asked = replace_once(start.read_text(encoding="utf-8"), MONOSPACE_FOLDER, f"{base}/{MONOSPACE_FOLDER}", "the monospace face")
        start.write_text(asked, encoding="utf-8", newline="")
    renamed = {MAIN_NAME: script, **parts, "canvaskit": folder, "assets": f"{base}/assets"}
    page = index.read_text(encoding="utf-8")
    for name in PAGE_FILES:
        file = dist / name
        if not file.is_file():
            continue
        stem, _, suffix = name.rpartition(".")
        named = f"{stem}.{digest(file)}.{suffix}"
        file.rename(dist / named)
        page = replace_once(page, f'"{name}"', f'"{named}"', name)
        renamed[name] = named
    module = dist / GUATIAO_MODULE
    if module.is_file():
        folder_name, _, file_name = GUATIAO_MODULE.rpartition("/")
        named = f"{file_name.removesuffix('.wasm')}.{digest(module)}.wasm"
        module.rename(module.with_name(named))
        page = replace_once(page, GUATIAO_META, GUATIAO_META.replace(file_name, named), "the guatiao module")
        renamed[GUATIAO_MODULE] = f"{folder_name}/{named}"
    page = page.replace('href="assets/', f'href="{base}/assets/')
    index.write_text(page, encoding="utf-8", newline="")
    return renamed


def name_parts(dist: Path, main: Path) -> dict[str, str]:
    """Renames each deferred part of `main` for its contents and writes the new names into `main`, which asks for them by name.

    Answers old name to new name. A part the script does not ask for is a leftover of an earlier build and goes; a name the
    script asks for that is not there stops the build, since the page would fail when the library is first opened.
    """
    script = main.read_bytes()
    asked = {name.decode() for name in re.findall(rb'"(main\.dart\.js_\d+\.part\.js)"', script)}
    present = {path.name: path for path in dist.iterdir() if PART_PATTERN.fullmatch(path.name)}
    for name in sorted(set(present) - asked):
        present[name].unlink()
    renamed: dict[str, str] = {}
    for name in sorted(asked):
        part = present.get(name)
        if part is None:
            raise RuntimeError(f"{MAIN_NAME} loads {name}, which the web build did not write")
        number = PART_PATTERN.fullmatch(name).group(1)  # type: ignore[union-attr]
        named = f"main.dart.js_{number}.{digest(part)}.part.js"
        part.rename(dist / named)
        if script.count(f'"{name}"'.encode()) != 1:
            raise RuntimeError(f"{MAIN_NAME} names {name} more than once: Flutter's deferred loading changed")
        script = script.replace(f'"{name}"'.encode(), f'"{named}"'.encode())
        renamed[name] = named
    if renamed:
        main.write_bytes(script)
    return renamed


def replace_once(text: str, old: str, new: str, name: str) -> str:
    if text.count(old) != 1:
        raise RuntimeError(f"index.html has no single {old}: it does not ask for {name} as this expects")
    return text.replace(old, new)


def tree_digest(folder: Path) -> str:
    """One digest of every file's path and bytes under `folder`."""
    whole = hashlib.sha256()
    for path in sorted(folder.rglob("*")):
        if path.is_file():
            whole.update(path.relative_to(folder).as_posix().encode())
            whole.update(hashlib.sha256(path.read_bytes()).digest())
    return whole.hexdigest()[:16]


def forget_earlier(dist: Path) -> None:
    """Flutter leaves what an earlier build wrote in its output folder: the names this module gave then must not stay."""
    for path in (dist / "guatiao").glob("guatiao_intake.*.wasm*"):
        if re.fullmatch(r"guatiao_intake\.[0-9a-f]{16}\.wasm(\.gz|\.br)?", path.name):
            path.unlink()
    for path in dist.iterdir():
        if re.fullmatch(r"(main\.dart|flutter_bootstrap|caney_bootstrap|caney_mode|caney_splash|splash|manifest)\.[0-9a-f]{16}\.(js|css|json)(\.gz|\.br)?|main\.dart\.js_\d+\.[0-9a-f]{16}\.part\.js(\.gz|\.br)?", path.name):
            path.unlink()
        elif path.is_dir() and re.fullmatch(r"[0-9a-f]{16}", path.name) and ((path / "canvaskit.wasm").is_file() or (path / "assets" / "FontManifest.json").is_file()):
            shutil.rmtree(path)


def wanted(dist: Path, path: Path) -> bool:
    relative = path.relative_to(dist).as_posix()
    return (
        path.is_file()
        and path.suffix in COMPRESSIBLE
        and path.name not in SKIPPED_NAMES
        and SKIPPED_FOLDER not in relative
        and path.stat().st_size >= MIN_BYTES
    )


def brotli_module():
    try:
        import brotli  # type: ignore[import-not-found]
    except ImportError:
        return None
    return brotli


def precompress(dist: Path) -> tuple[int, int, int]:
    """Writes `NAME.gz` (and `NAME.br`, with the `brotli` module) beside each large file, when it comes out smaller.

    The bytes are the same for the same file (no name or time in a gzip header). Answers how many files were coded, their
    size and the size of their gzip form.
    """
    brotli = brotli_module()
    count = raw = coded = 0
    # A form whose file is gone (an earlier build's) is never served: the host would send it for nothing.
    for path in dist.rglob("*"):
        if path.suffix in (".gz", ".br") and path.is_file() and not path.with_suffix("").exists():
            path.unlink()
    for path in sorted(dist.rglob("*")):
        if not wanted(dist, path):
            continue
        data = path.read_bytes()
        forms = {".gz": gzip.compress(data, 9, mtime=0)}
        if brotli is not None:
            forms[".br"] = brotli.compress(data, quality=11)
        written = False
        for suffix, smaller in forms.items():
            beside = path.with_name(path.name + suffix)
            if len(smaller) < len(data):
                beside.write_bytes(smaller)
                written = True
            else:
                beside.unlink(missing_ok=True)
        if written:
            count += 1
            raw += len(data)
            coded += len(forms[".gz"])
    return count, raw, coded

