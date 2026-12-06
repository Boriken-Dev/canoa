# `canoa-whisper` — API header

Header-file-style reference for `canoa-whisper`: OpenAI's Whisper as one Canoa Store type, whose models are read from Hugging Face and whose one download runs on two engines, Candle and whisper.cpp, so it can be used without reading its source. It ships inside the package and is self-contained. Development documentation lives with the source at <https://github.com/Boriken-Dev/canoa>.

MSRV Rust 1.94 (`candle-core`). Version `0.0.0-alpha.0`, not published (`publish = false`). `#![forbid(unsafe_code)]`. Depends on `canoa-candle` (the names of a model's files), `serde_json` and, with the default feature `host`, `canoa` (features `store`, `speech`), `canoa-candle` (its speech provider's settings), `coqui-acp-api`, `guatiao`, `guatiao-intake`, `sha2` and, with the default feature `whispercpp`, `canoa-whispercpp`. Without `whispercpp` there is no C or C++ to build, and the models run on Candle alone. Without `host` only `catalog` is built: it has no thread, file or clock, so it compiles to `wasm32-unknown-unknown`, which the web app (`app/web_whisper`) does to read the same Hugging Face listing.

What a host loads is `library` (below). The host names none of it: it carries the library as it carries any other, and lists the type, its models and its speech offer through the generic Store calls.

## Exports

```rust
pub mod catalog;   // what a Hugging Face listing says of the Whisper repositories (below); always built

pub const LIBRARY: &str = "canoa-whisper";   // the name `library` is registered under
pub const NAME: &str = "Whisper";            // what the type is called to the person
pub const STORE_TYPE: &str = "whisper";      // the id of the Store type, and of its speech offer
pub const CANDLE: &str = "candle";           // an engine's id: on a model's pill and as the key of the install dialog's choice
pub const WHISPERCPP: &str = "whispercpp";   // (feature `whispercpp`) the same for whisper.cpp
pub const WRITE_GGML: &str = "write_ggml";   // the action the install asks for after the download

/// What a host links: handed to `Registry::register_local`.
pub fn library(host: guatiao::library::Host) -> Option<LibraryParts>;   // WhisperExtension, WhisperModels, WhisperHf

pub struct WhisperExtension;   // a `store_extension`, id "whisper_extension": the type `whisper` ("Whisper", icon `chip`, no program store, models `whisper_models`, the default catalog `openai`)
pub struct WhisperModels;      // a `model_store`, id "whisper_models": the speech offer and the action that writes whisper.cpp's file
pub struct WhisperHf;          // a `catalog_generator`, id "whisper_hf", serving the type: the Whisper repositories of a Hugging Face publisher
pub struct WhisperHfSettings { pub include: Vec<String>, pub exclude: Vec<String> }   // patterns with `*` on the repository name
pub const SOURCE: &str = "whisper_hf";
pub fn default_catalog() -> DefaultCatalog;   // label `openai`: `[store.whisper.catalogs.openai]`, every field at its default
pub fn catalog_of(revision: &str, models: &[canoa_candle::catalog::Model]) -> Result<ModelsCatalog, String>;   // what the source makes of the repositories it read
```

## The catalog

`catalog` reads Hugging Face's API and names no model, size or digest: `MODELS_API`, `ENDPOINTS` (where a download may come from), `DEFAULT_AUTHOR` (`openai`), `DEFAULT_SEARCH` (`whisper`), `DEFAULT_EXCLUDE` (`*.en`, for a list of the models Candle detects a language with), `CONFIG`, `TOKENIZER`, `WEIGHTS` and `FILE_NAMES` (`canoa-candle`'s), `Check` (`Sha256` of a large file, `GitBlob` of a small one), `File`, `Model` (`url(&File)`, `bytes()`, `file(name)`), `repositories(listing, include, exclude)`, `model_of(description)` (none when the repository lacks the three files), `models_of`, `runs_model(id)` (false for a `.en` model: Candle detects the language from tokens it lacks), `id_of`, `describe_id` and `wildcard`.

## The page

The type has no program and ships no model list. `whisper_hf` reads the publisher index at `hf://openai?search=whisper` and each repository at `main` or the entry's `pin`. A source can also name one repository and follow its ref. The generator answers `canoa.models/1` with commit-specific `hf://` file URIs. A model is one item, a folder `<id>/` of the repository's `config.json`, `tokenizer.json` and `model.safetensors`, each file checked by what the listing states for it (a large file's SHA-256, a small one's git blob id, at the commit the listing was read at), so the badge names those hashes. The id is the repository's name without `whisper-` (`tiny`, `large-v3-turbo`, `tiny.en`).

Each item names its engines in its own data, which the application draws as pills (filled once installed, outlined while available):

- **Candle** (`candle`): reads the three downloaded files. Left off a model whose id ends in `.en`: Candle detects the language from tokens an English-only model lacks.
- **Whisper.cpp** (`whispercpp`, with the feature): reads `<id>/ggml.bin`, which no download supplies. Its action is `write_ggml`, and its variants (`f16`, `q8_0`, `q5_1`, `q5_0`, the full-precision one first and the default) are what the install dialog asks the person to pick. A model installed while the engine was not there has that pill outlined, and the host's row for it offers the same action again ("Add Whisper.cpp to <model>"), which writes the file from the downloaded folder with no download.

The install is the host's `fetch_files` step (the three files, checked) and then `write_ggml`, which `WhisperModels::act` runs with the models folder and the pick (`ModelAct::folder`, `ModelAct::options` = `{"whispercpp": "<variant>"}`): `canoa_whispercpp::convert` writes `<id>/ggml.bin` from the downloaded folder, and `<id>/ggml.json` records `precision`, `bytes` and the file's `sha256`. A model whose rows do not divide into blocks of 32 is refused a quantized form with the tensor's name; the folder stays installed and `f16` works. Removing the row removes `ggml.bin` and `ggml.json` with the three files.

## The speech offer

`describe().speech` is one offer, `SpeechService::in_process(.., "speech_whisper_candle")`. `service` lists, with `query.models`, every way an installed model runs: `candle:<id>` when the three files are there and the engine can run it, `whispercpp:<id>` when `ggml.bin` is, labelled with the form from `ggml.json` ("Tiny, every language (Whisper.cpp, q5_0)"). It answers `settings` and `provider` for `query.model` (`<engine>:<id>`, or a bare id for the first engine that runs it) when that is installed, else for the first that is: the settings of `canoa-candle`'s `speech_whisper_candle` or `canoa-whispercpp`'s `speech_whisper`, both of which read the folder `<models_dir>/<id>/`. With no folder or no model it answers `unavailable` in its own words.

## Gotchas

- The install of a large model runs the converter inside the host's process (tens of seconds, under 1 GB for the largest model, which is mapped, not read whole).
- A folder the person drops in the models folder with the three files (or a `ggml.bin`) is offered by the speech offer, whatever catalog it came from.
- Hugging Face's own listing is the only source of what exists: with no network and nothing read before, the page is empty, with the reason.

## Spanish

`pub const SPANISH: &[(&str, &str)]` holds the `(English, Spanish)` pairs of the texts a person reads in what this crate describes (titles, help, field titles and descriptions, enum labels). `canoa-host` merges it with the other crates' tables (`canoa::texts`) and answers in Spanish where the application asks for it; a text with no word stays English, and a test of `canoa-host` fails for one a description says that no table has. Its table also holds the words of the pages its Store type draws (the speech summary, a model's fact labels and tags, and what the page says while nothing is listed); a text with a value in it names the value in braces (`Remove {model}`), and a test of `canoa-host` fails for a text of a page this crate's rows show that has no word.
