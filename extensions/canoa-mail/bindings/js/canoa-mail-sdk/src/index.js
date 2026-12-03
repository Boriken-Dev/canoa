// Write or call a provider of the kinds `canoa-mail` defines, on top of canoa-sdk.
//
// The base classes (providers.js), the clients (consumers.js), the kinds (kinds.js) and the models (models.d.ts) are written from
// include/canoa-mail.kinds.json; add what is the extension's own in modules beside them and export it here.
export * from './consumers.js';
export * from './helpers.js';
export * from './providers.js';
export * as kinds from './kinds.js';
export { CanoaProvider, UnknownServiceError, bound, env, host, providersOf, service, services } from './canoa.js';
