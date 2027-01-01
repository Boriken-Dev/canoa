# `canoa-sqlite` — API header

Header-file-style reference for `canoa-sqlite`: the `history_store` provider that keeps a Canoa host's recorded conversations, the list of them each client shows and the properties of every turn in one SQLite database file, so it can be used without reading its source. It ships inside the package and is self-contained. Development documentation lives with the source at <https://github.com/Boriken-Dev/canoa>.

MSRV Rust 1.89. Version `0.0.0-alpha.0`, not published (`publish = false`). `#![forbid(unsafe_code)]`. Depends on `canoa` (feature `history-store`), `coqui-acp-api`, `guatiao`, `guatiao-intake`, `serde_json` and `coqui-db` (features `sqlite` and `records`: SQLite is compiled into the binary through coqui-db, the only crate that names `rusqlite`).

## Exports

```rust
pub const LIBRARY: &str = "canoa-sqlite";   // the name `library` is registered under
pub const ID: &str = "sqlite";              // the provider's id, as canoa.cfg names it
pub const FILE: &str = "history.sqlite3";  // the file in the host's home folder when the settings name none

pub fn library(host: guatiao::library::Host) -> Option<LibraryParts>;   // one provider, SqliteStore

pub struct SqliteStore;   // the `history_store` provider: default, read-write, capabilities `sql` (dialect sqlite), `search`, `blobs`, `compact`
pub struct SqliteDb;      // an opened store (`HistoryDb`); `SqliteDb::open(&Options)`
pub fn options(request: &OpenRequest) -> Result<Options, ProviderError>;   // the settings read, defaults applied
pub struct Options { path, busy_timeout_ms, journal: Journal, synchronous: Synchronous, read_only, create, reply_bytes }
```

## Settings

A JSON object, every key optional, no other key accepted; they live in `canoa.cfg` only.

| Key | Default | Meaning |
| --- | --- | --- |
| `path` | `<home>/history.sqlite3` | the file; a relative path is under the host's home folder |
| `busy_timeout_ms` | 5000 | how long a writer waits for another before `Busy` |
| `journal` | `wal` | `wal` or `delete` |
| `synchronous` | `normal` | `off`, `normal` or `full` |
| `read_only` | false | open without the right to change it; every write and migration answers `ReadOnly` |

## Behaviour

- A new file is created owner-only on Unix, and one that is there is made so, with the files SQLite keeps beside it, unless it is opened read-only; on Windows the home folder's permissions protect it. Nothing is encrypted.
- `migrate` keeps each migration as a record of `canoa_migrations` (key `to_version`, the typed steps as given) in the schema `canoa_catalog`; the host's tables are the schema `canoa_history`, rebuilt from that catalog at each open and whenever another connection added a migration, and revised by coqui-db's counters. `schema()` answers from the catalog, so `bool`, `json`, keys and `requires` survive a reopen. A table is `PRIMARY KEY (key columns)`; a `bool` is an integer, `json` text.
- The file is `history.sqlite3`. A file an earlier build made (it holds a `canoa_tables` table) is not read: opening it, as `path` or otherwise, is `Corrupt` with words that say what it is, and the file is left as it was; delete it, or name another. Earlier conversations are not carried over.
- `write` is one `BEGIN IMMEDIATE` transaction: every change or none. A key or unique-index duplicate is `Conflict`; `upsert` is `ON CONFLICT (key) DO UPDATE`. `{add: n}` is `col = COALESCE(col, 0) + n`.
- Every value is bound; names are checked against the schema. A text test (`prefix`, `contains`, `suffix`) is literal and case-sensitive.
- `select` is keyset-paged (the key's columns end the order); nulls sort lowest. A reply ends at `limit` rows or `reply_bytes`.
- `sql` runs the person's own `SELECT` or `WITH` statement through coqui-db's `read_statement`, with `?` parameters bound; anything that would change the database, or a second statement, is `Bad`.
- `revision()` is the sum of coqui-db's counters of the catalog and the host's tables: it moves when any connection changes data or schema. `compact()` is coqui-db's `compact` (checkpoint the log, `VACUUM`).
- `search`: the `events.text` column has a coqui-db text index of kind `Simple` (case folded, diacritics kept, so `cafe` does not match `café`, as in the in-memory store), made with the table and filled from the rows already there; `Op::Matches` on `events.text` reads it. Any other column answers no rows.

## Spanish

`pub const SPANISH: &[(&str, &str)]` holds the `(English, Spanish)` pairs of the texts a person reads in what this crate describes (titles, help, field titles and descriptions, enum labels). `canoa-host` merges it with the other crates' tables (`canoa::texts`) and answers in Spanish where the application asks for it; a text with no word stays English, and a test of `canoa-host` fails for one a description says that no table has.
