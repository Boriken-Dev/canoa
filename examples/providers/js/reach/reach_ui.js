// Providers that reach files, programs and the network through the host: a catalog generator that reads a file of the session's
// environment and falls back to an address, and a tab of the bottom panel that shows what a program on this machine prints.
//
// `env()` is the environment the call runs in and `host()` this machine; each has `path()`, `run()`, `spawn()` and `info()`, and `http`
// sends through the host's configured network (its route, proxy and client certificates). They work only while the host is calling a
// slot, and everything is synchronous: no `await` inside a slot.
import { FileNotFoundError, OSError, UnknownPlaceError } from '../../../../bindings/js/canoa-sdk/src/errors.js';
import { CatalogGenerator, fieldsOf, release } from '../../../../bindings/js/canoa-sdk/src/content.js';
import { env, host } from '../../../../bindings/js/canoa-sdk/src/host.js';
import { http } from '../../../../bindings/js/canoa-sdk/src/http.js';
import { LogPanelTab } from '../../../../bindings/js/canoa-sdk/src/panel.js';

/**
 * A catalog kept in a file of the session's environment (a folder on that machine, or on the one the session runs on), with an address to
 * read when the file is not there. The slot names neither the host's spawner nor its content host: it lets them go and reaches the world by
 * `env()` and `http`.
 */
export class FolderCatalog extends CatalogGenerator {
  static generator = 'folder_catalog';
  static title = 'A catalog in a folder';
  static types = ['skills'];
  /** @type {'required' | 'optional' | 'absent'} */ static reads = 'absent';
  static values = {
    type: 'object',
    additionalProperties: false,
    required: ['path'],
    properties: {
      path: { type: 'string', title: 'File' },
      mirror: { type: 'string', title: 'Address to read when the file is not there', default: '' },
    },
  };

  /**
   * @param {unknown} request
   * @param {{ destroy(): void }} spawner
   * @param {import('../../../../bindings/js/canoa-sdk/src/content.js').ContentHostHandle} content
   */
  generate(request, spawner, content) {
    release(spawner);
    release(content);
    const fields = fieldsOf(request);
    const file = env().path(String(fields.path));
    if (file.isFile()) return file.readText();
    const mirror = fields.mirror;
    if (!mirror) throw new FileNotFoundError(`${file} is not there and no mirror is named`);
    const reply = http.get(String(mirror));
    if (reply.status !== 200) throw new OSError(`the mirror answered ${reply.status}`);
    return reply.text();
  }
}

/** The last commits of the repository the host runs in, read by running `git` on this machine through the host. */
export class GitLogTab extends LogPanelTab {
  static tab = 'git_log';
  static title = 'Recent commits';

  lines() {
    try {
      const done = host().run(['git', 'log', '--oneline', '-n', '20'], { check: false, text: true });
      return done.returncode === 0 ? String(done.stdout).split(/\r?\n/).filter(Boolean) : [`git: ${String(done.stderr).trim()}`];
    } catch (error) {
      // No git on this machine.
      if (error instanceof OSError || error instanceof UnknownPlaceError) return [`git: ${error.message}`];
      throw error;
    }
  }
}
