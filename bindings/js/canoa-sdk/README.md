# canoa-sdk (JavaScript and TypeScript)

Write a Canoa provider in JavaScript or TypeScript. Each kind Canoa loads has one base class: a new provider subclasses it, sets a few
static fields or overrides a few methods, and exports the class. A [Guatiao](https://github.com/Boriken-Dev/guatiao) source for
JavaScript (QuickJS, built in: no Node needed) or the Node binding loads the module like any other, and the host offers the provider
with no change to Canoa.

```js
import { AgentVendor } from './canoa-sdk/src/vendor.js';

export class Quill extends AgentVendor {
  static agent = 'quill';
  static title = 'Quill';
  static standards = [{ id: 'quill-key', title: 'Quill API key' }];
}
```

In TypeScript the same provider is a `.ts` or `.mts` file (`examples/providers/js/vendor_ts`). The host strips the types when it
loads it, and only erasable syntax is accepted (no `enum`, `namespace` with values, parameter properties, decorators or `export =`);
types are checked by your own tools (`tsc`, an editor), never at load.

The package is plain ES modules with JSDoc and generated `.d.ts` files (`npm run types` writes `types/`), so it works from JavaScript
and TypeScript alike. Its modules import each other and `guatiao`, `guatiao/kinds` and `guatiao/provide` only: QuickJS resolves
nothing else, so a library imports the SDK by a relative path to where it is under the library's `paths`
(`examples/providers/js` does) or bundles it.

| Kind | Base class | Module |
| --- | --- | --- |
| `agent_vendor` | `AgentVendor` | `canoa-sdk/vendor` |
| `store_extension`, `program_store`, `model_store` | `StoreExtension`, `ProgramStore`, `ModelStore` | `canoa-sdk/store` |
| `speech_provider`, `speech_output` | `SpeechProvider`, `SpeechOutput` | `canoa-sdk/speech` |
| `secret_provider` | `SecretProvider`, `FormSecretProvider`, `SystemStoreSecretProvider` | `canoa-sdk/secret` |
| `profile_item` | `ProfileItem`, `SettingProfileItem`, `EnvProfileItem`, `NetworkProfileItem` | `canoa-sdk/profile` |
| `content_source`, `catalog_generator` | `ContentSource`, `CatalogGenerator` | `canoa-sdk/content` |
| `settings_section` | `SettingsSection` | `canoa-sdk/section` |
| `notifier` | `Notifier`, `delivery`, `noticeOf`, `settingsOf` | `canoa-sdk/notifier` |
| `panel_tab` | `PanelTab`, `TerminalPanelTab`, `LogPanelTab`, `PagePanelTab`, `SurfacePanelTab` | `canoa-sdk/panel` |
| `file_viewer` | `FileViewer`, `SurfaceViewer`, `PageViewer` | `canoa-sdk/viewer` |
| `kb_provider` | `KbProvider`, `hitsOf` | `canoa-sdk/knowledge` |
| `usage_reader` | `UsageReader`, `UsageReading` | `canoa-sdk/usage` |

A slot also reaches files, programs and the network through the host: `host()` is this computer and `env(name)` an environment, each with
`path()` (a `Path` in `pathapi`'s shape, in camel case: `readText`, `writeBytes`, `iterdir`, `open`, `mkdir`, `rename`, ...), `run()`,
`spawn()` and `info()`, and `http` and `fetch` send through the host's configured network (its route, proxy and client certificates). Everything
is synchronous, so there is no `await` in a slot; the SDK brings `URL`, `fetch`, timers and a gzip decoder to QuickJS, which has none.

```js
import { CatalogGenerator, fieldsOf, release } from './canoa-sdk/src/content.js';
import { env } from './canoa-sdk/src/host.js';
import { http } from './canoa-sdk/src/http.js';

export class Listing extends CatalogGenerator {
  static generator = 'listing';
  static title = 'A listing';
  static types = ['skills'];
  static reads = 'absent';
  generate(request, spawner, content) {
    release(spawner);
    release(content);
    const fields = fieldsOf(request);
    const file = env().path(fields.path);            // the session's environment
    return file.isFile() ? file.readText() : http.get(fields.mirror).text();   // through the host's network
  }
}
```

The examples in `examples/providers/js` are loaded by `crates/canoa-host/tests/script_providers.rs`. See `AGENTS.md` for the API.
Development: `npm install` (TypeScript is a dev dependency), then `GUATIAO_NODE=<guatiao>/bindings/node/guatiao npm test`, which typechecks the SDK and the
examples in `examples/providers/js`, writes the `.d.ts` files to a folder it removes afterwards and runs the unit tests in `test/` (`npm run typecheck` is the check alone, `npm run unit` the tests alone, `npm run types` writes `types/`);
after a kind's description changes, `GUATIAO_NODE=<guatiao>/bindings/node/guatiao node tools/write_kinds.mjs`.
