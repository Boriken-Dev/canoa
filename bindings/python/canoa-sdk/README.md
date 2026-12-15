# canoa-sdk

Write a Canoa provider in Python. Each kind Canoa loads has one base class: a new provider subclasses it, sets a few attributes or
overrides a few methods, and lists the class in its module's `__all__`. A [Guatiao](https://github.com/Boriken-Dev/guatiao) source
for Python loads the module like any other, and the host offers the provider with no change to Canoa.

```python
from canoa_sdk import AgentVendor, StandardTitle

__version__ = "1.0.0"
__all__ = ["Quill"]

class Quill(AgentVendor):
    agent = "quill"
    title = "Quill"
    standards = [StandardTitle("quill-key", "Quill API key")]
```

A library is the module plus a `*.guatiao` manifest naming it and the kinds it serves; the host's `canoa.cfg` entry lists the
manifest's folder and the folders holding Guatiao's Python binding and this package under `source_settings` (`dirs`, `paths`). The
examples in `examples/providers/python` are loaded by `crates/canoa-host/tests/script_providers.rs`.

| Kind | Base class | Module |
| --- | --- | --- |
| `agent_vendor` | `AgentVendor` | `canoa_sdk.vendor` |
| `store_extension`, `program_store`, `model_store` | `StoreExtension`, `ProgramStore`, `ModelStore` | `canoa_sdk.store` |
| `speech_provider`, `speech_output` | `SpeechProvider`, `SpeechOutput` | `canoa_sdk.speech` |
| `secret_provider` | `SecretProvider`, `FormSecretProvider`, `SystemStoreSecretProvider` | `canoa_sdk.secret` |
| `profile_item` | `ProfileItem`, `SettingProfileItem`, `EnvProfileItem`, `NetworkProfileItem` | `canoa_sdk.profile` |
| `content_source`, `catalog_generator` | `ContentSource`, `CatalogGenerator` | `canoa_sdk.content` |
| `settings_section` | `SettingsSection` | `canoa_sdk.settings` |
| `notifier` | `Notifier`, `delivery`, `notice_of`, `settings_of` | `canoa_sdk.notifier` |
| `panel_tab` | `PanelTab`, `TerminalPanelTab`, `LogPanelTab`, `PagePanelTab`, `SurfacePanelTab` | `canoa_sdk.panel` |
| `file_viewer` | `FileViewer`, `SurfaceViewer`, `PageViewer` | `canoa_sdk.viewer` |
| `kb_provider` | `KbProvider`, `Hit`, `Document`, `hits_of` | `canoa_sdk.knowledge` |
| `usage_reader` | `UsageReader`, `UsageReading` | `canoa_sdk.usage` |
| coqui-acp's `acp_harness`, `agent_provider` | re-exported | `canoa_sdk.acp` |

A slot can reach files, programs and the network through the host, whichever place it names: `host()` is this computer and `env(name)` an
environment, each a [hostctl](https://github.com/jose-pr/hostctl) host (`path()` is a [pathapi](https://github.com/jose-pr/pathlib-next)
path, `run()` and `spawn()` start programs), and `canoa_sdk.http` is an HTTP client that sends through the host's configured network. The
libraries are extras (`pip install "canoa-sdk[host,http]"`) and load only when a call needs them.

```python
from canoa_sdk import CatalogSource, env, http

class Listing(CatalogSource):
    ...
    def read(self, request, spawner, fetch):               # the host's reach is kept for the call, not an argument you handle
        text = env().path("/srv/skills.json").read_text()   # a file of the session's environment
        with http.client() as client:                       # a request through the host's route and proxy
            client.request("GET", "https://example.org/skills.json")
```

A provider's settings are the dataclass its `__init__` takes; `canoa_sdk.forms` writes the form that shows them (`ui()` on a field,
`form=` on the class). See `AGENTS.md` for the API.

Development: `GUATIAO_LIBRARY=<guatiao build> PYTHONPATH=<guatiao>/bindings/python/guatiao/src pytest`; after a kind's description
changes, `python tools/write_kinds.py`.
