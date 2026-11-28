// The `environment` kind: a place an agent works, shared with every host of the family. One provider instance is one configuration of
// one place. `describe` is required; `spawner`, `start`, `openDir`, `openTerminal` and `call` are asked only of an environment whose
// `describe` declares the part, and refuse with `Unsupported` until overridden. Every slot may be called from several threads at once.
import { Unsupported } from 'guatiao';
import { Provider } from 'guatiao/provide';

import * as kinds from './kinds.js';

/** Subclass it, answer `describe`, and override the slots for the parts `describe` declares. */
export class Environment extends Provider {
  static kinds = [kinds.Environment];

  describe() {
    throw new Unsupported('describe is not implemented');
  }

  /** The spawner programs are started through in this environment; the host destroys it when it has no more to start. */
  spawner() {
    throw new Unsupported('this environment runs no programs');
  }

  /** @param {unknown} _request */
  start(_request) {
    throw new Unsupported('this environment does not start programs one by one');
  }

  /** @param {string} _path */
  openDir(_path) {
    throw new Unsupported('this environment has no files');
  }

  /** @param {unknown} _request */
  openTerminal(_request) {
    throw new Unsupported('this environment opens no terminal');
  }

  /** @param {unknown} _request */
  call(_request) {
    throw new Unsupported('this environment declares no capability to call');
  }
}
