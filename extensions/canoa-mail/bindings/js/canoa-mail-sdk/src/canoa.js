// Where canoa-sdk's modules are, relative to this folder: the one line that depends on the layout. A library's source resolves only
// `guatiao*` and relative paths, so an installed copy of this SDK names the folder canoa-sdk is under the library's `paths`.
export { Client, LoadedProvider, UnknownServiceError, register, useHost } from '../../../../../../bindings/js/canoa-sdk/src/services.js';
export { CanoaProvider } from '../../../../../../bindings/js/canoa-sdk/src/slots.js';
export { Host, env, host, providersOf, service, services } from '../../../../../../bindings/js/canoa-sdk/src/host.js';
export { bound, current } from '../../../../../../bindings/js/canoa-sdk/src/reach.js';
