// Write a Canoa provider in JavaScript or TypeScript: subclass a kind's base class, set a few static fields or override a few methods,
// and export the class; a guatiao source loads the module like any other, and the host offers the provider.
//
// The modules import each other by relative path only, since the source that runs them (QuickJS) resolves nothing else beside
// `guatiao`, `guatiao/kinds` and `guatiao/provide`: a library imports this file or one of its siblings by a relative path to where
// the SDK is under the library's `paths`.
export {
  AccountProvider,
  AccountWatch,
  accountKind,
  credentialSchema,
  endpointSlot,
  loginMethod,
  loginAbsent,
  loginOutcome,
  loginPresent,
  loginUnknown,
  modelsListed,
  modelsUnknown,
  renewUnchanged,
  renewed,
  usageUnsupported,
} from './account.js';
export { ConfigStore } from './config.js';
export {
  DEFAULT_BACKOFF_MS,
  DaemonDecl,
  EnvOp,
  ExtensionContribution,
  HostDaemon,
  Need,
  Ready,
  Restart,
  ServiceDecl,
  contribution,
  nested,
} from './contribution.js';
export { LentClient, LentReply, LentStream, Multipart, Sdk, SdkProvider } from './sdk.js';
export {
  CatalogGenerator,
  ContentSource,
  fieldsOf,
  listFound,
  openedInline,
  refused,
  release as releaseSpawner,
  resolved,
  scheme,
  statDir,
  statFile,
  statFound,
} from './content.js';
export { FORM_KEY, formMeta, section, ui, when } from './forms.js';
export { GatewayLease, ModelGateway } from './gateway.js';
export * as kinds from './kinds.js';
export {
  FormSecretProvider,
  SecretProvider,
  SystemStoreSecretProvider,
  keepingOf,
  nameOf,
  release,
  secretOf,
} from './secret.js';
export { Notifier, delivery, noticeOf, settingsOf } from './notifier.js';
export { LogPanelTab, MAX_TAIL_LINES, PagePanelTab, PanelTab, SurfacePanelTab, TerminalPanelTab } from './panel.js';
export { FileViewer, MAX_RENDER_BYTES, PageViewer, SurfaceViewer, ViewedFile } from './viewer.js';
export { KbProvider, hitsOf } from './knowledge.js';
export { TelemetryExporter } from './telemetry.js';
export {
  EnvProfileItem,
  NetworkProfileItem,
  ProfileItem,
  SettingProfileItem,
  effect,
  textOf,
  valuesOf,
  wordsOf,
} from './profile.js';
export { MAX_VALUES, SettingsSection } from './section.js';
export { AccountSpeech, SpeechOutput, SpeechProvider } from './speech.js';
export { ModelStore, ProgramStore, StoreExtension } from './store.js';
export { Retry, UsageReader, UsageReading, bucket, failed, reading } from './usage.js';
export { AgentVendor } from './vendor.js';
// What a slot reaches through the host: this machine and the environments (`host()`, `env()`), their paths and programs, and HTTP
// through the host's configured network. Importing the SDK also puts `URL`, `fetch` and the rest of `web.js` on `globalThis` where the
// engine has none.
export {
  CanoaProvider,
} from './slots.js';
export {
  CalledProcessError,
  CompletedProcess,
  Process,
  TimeoutExpired,
} from './process.js';
export {
  BlockingIOError,
  ConnectionError,
  FileExistsError,
  FileNotFoundError,
  IsADirectoryError,
  NotADirectoryError,
  NotImplementedError,
  OSError,
  PermissionError,
  SecretUnavailableError,
  TimeoutError,
  TlsError,
  UnknownEgressError,
  UnknownPlaceError,
  UnknownSecretError,
  ValueError,
  translate,
} from './errors.js';
export { FileHandle, FileStat, Path } from './path.js';
export { Host, egress, env, forgetHosts, host, places, provider, providersOf, readSecret, scope, service, services } from './host.js';
export { Egress } from './egress.js';
export { bound, current } from './reach.js';
export { Exchange, Headers, HttpReply, MAX_REPLY_BYTES, StreamedReply, http } from './http.js';
export { AbortController, AbortError, AbortSignal, Request, Response, fetch, install } from './web.js';
export { sleep } from './timers.js';
export { Client, LoadedProvider, UnknownProviderError, UnknownServiceError, register } from './services.js';
