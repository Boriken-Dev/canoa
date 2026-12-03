// Two catalog generators that use what the host lends a slot, so a test can run a provider author's calls against the real host.
//
// Each reads its entry's fields (a program to run, a folder, an address) and answers a catalog whose skills are the results of four
// steps: run the program, write and list a file in the folder, GET the address, and ask for an environment that does not exist. The
// description of each skill is the step's result as JSON.
//
// `ReachProbe` makes the calls with the SDK's `host()`, `env()` and `http`. `RawProbe` makes the same calls on the `host_reach` its
// slot is handed, which a method that names the argument receives.
import { UnknownPlaceError } from '../../../../bindings/js/canoa-sdk/src/errors.js';
import { CatalogGenerator, fieldsOf, release } from '../../../../bindings/js/canoa-sdk/src/content.js';
import { env, host } from '../../../../bindings/js/canoa-sdk/src/host.js';
import { http } from '../../../../bindings/js/canoa-sdk/src/http.js';
import '../../../../bindings/js/canoa-sdk/src/web.js';
import { inflateGzip } from '../../../../bindings/js/canoa-sdk/src/inflate.js';
import { sleep } from '../../../../bindings/js/canoa-sdk/src/timers.js';

const NOTE = 'kept by the host';
/** `hello hello hello hello`, gzipped. */
const GZIPPED = [31, 139, 8, 0, 0, 0, 0, 0, 0, 10, 203, 72, 205, 201, 201, 87, 200, 64, 39, 1, 227, 81, 61, 141, 23, 0, 0, 0];

const VALUES = {
  type: 'object',
  additionalProperties: false,
  required: ['program', 'flag', 'script', 'folder', 'url'],
  properties: {
    program: { type: 'string', title: 'Shell' },
    flag: { type: 'string', title: 'Its option for a script' },
    script: { type: 'string', title: 'Script: a line on each stream and a status of 3' },
    folder: { type: 'string', title: 'Folder' },
    url: { type: 'string', title: 'Address' },
  },
};

/** @param {unknown} text */
const lines = (text) => String(text).split(/\r?\n/).filter(Boolean);

/**
 * The catalog of the steps' results; a step that throws is its error's class and text.
 * @param {Record<string, () => unknown>} steps
 */
function catalog(steps) {
  const skills = Object.entries(steps).map(([name, step]) => {
    let result;
    try {
      result = step();
    } catch (error) {
      result = { raised: /** @type {Error} */ (error)?.name ?? 'Error', text: String(/** @type {Error} */ (error)?.message ?? error) };
    }
    return { name, description: JSON.stringify(result), source: 'owner/repo' };
  });
  return JSON.stringify({ skills });
}

/** The four steps through `host()`, `env()` and `http`. */
export class ReachProbe extends CatalogGenerator {
  static generator = 'reach_probe';
  static title = 'Reach probe';
  static types = ['skills'];
  /** @type {'required' | 'optional' | 'absent'} */ static reads = 'absent';
  static values = VALUES;

  /**
   * @param {unknown} request
   * @param {{ destroy(): void }} spawner
   * @param {{ destroy(): void }} content
   */
  generate(request, spawner, content) {
    release(spawner);
    release(content);
    const fields = /** @type {Record<string, string>} */ (fieldsOf(request));
    return catalog({
      run: () => {
        const done = host().run([fields.program, fields.flag, fields.script], { check: false, text: true });
        return { stdout: lines(done.stdout), stderr: lines(done.stderr), code: done.returncode };
      },
      files: () => {
        const folder = host().path(fields.folder);
        const note = folder.joinpath('note.txt');
        note.writeText(NOTE);
        return { text: note.readText(), names: folder.iterdir().map((entry) => entry.name).sort() };
      },
      web: () => {
        const reply = http.get(fields.url);
        return { status: reply.status, header: reply.headers.get('x-probe'), body: reply.text() };
      },
      // What the SDK brings to an engine that has no `URL`, no `zlib` and no timers.
      local: () => {
        let fired = false;
        setTimeout(() => {
          fired = true;
        }, 5);
        sleep(30);
        return {
          inflated: new TextDecoder().decode(inflateGzip(new Uint8Array(GZIPPED))),
          url: new URL('../x?y=1#z', 'http://example.org/a/b/c').href,
          params: new URLSearchParams({ q: 'a b' }).toString(),
          timer: fired,
          fetchIsHere: typeof fetch === 'function',
        };
      },
      unknown: () => {
        try {
          env('no-such-environment');
        } catch (error) {
          return { lookup: error instanceof UnknownPlaceError, text: /** @type {Error} */ (error).message };
        }
        return { lookup: false, text: 'no error' };
      },
    });
  }
}

/** The same steps on the `host_reach` the slot is handed, as the host's own calls: no `host()`, no SDK client. */
export class RawProbe extends CatalogGenerator {
  static generator = 'reach_raw';
  static title = 'Raw reach probe';
  static types = ['skills'];
  /** @type {'required' | 'optional' | 'absent'} */ static reads = 'absent';
  static values = VALUES;

  /**
   * @param {unknown} request
   * @param {{ destroy(): void }} spawner
   * @param {{ destroy(): void }} content
   * @param {any} reach the host's `host_reach`
   */
  generate(request, spawner, content, reach) {
    release(spawner);
    release(content);
    const fields = /** @type {Record<string, string>} */ (fieldsOf(request));
    return catalog({
      run: () => {
        const process = reach.spawn('here', { argv: [fields.program, fields.flag, fields.script], stdin: false });
        /** @type {Record<number, number[]>} */
        const output = { 1: [], 2: [] };
        for (const stream of [1, 2]) {
          for (;;) {
            const buffer = new Uint8Array(4096);
            const count = Number(process.read(stream, buffer, 2000n));
            if (count < 0) break;
            output[stream].push(...buffer.subarray(0, count));
          }
        }
        const exit = process.wait(10000n);
        process.destroy();
        return {
          stdout: lines(new TextDecoder().decode(new Uint8Array(output[1]))),
          stderr: lines(new TextDecoder().decode(new Uint8Array(output[2]))),
          code: Number(exit.code),
        };
      },
      files: () => {
        const folder = fields.folder;
        const path = `${folder.replace(/[\\/]+$/, '')}${folder.includes('\\') ? '\\' : '/'}note.txt`;
        reach.writeFile('here', path, new TextEncoder().encode(NOTE), { atomic: true, parents: false });
        const page = reach.list('here', folder, '', 100);
        return {
          text: new TextDecoder().decode(reach.readFile('here', path, 1048576n)),
          names: page.entries.map((/** @type {{ name: string }} */ entry) => entry.name).sort(),
        };
      },
      web: () => {
        const reply = reach.fetch({ method: 'GET', url: fields.url, headers: [], max_redirects: 0, decode: false, max_reply_bytes: 1048576 });
        const header = reply.head.headers.find((/** @type {{ name: string }} */ item) => item.name.toLowerCase() === 'x-probe');
        return { status: reply.head.status, header: header.value, body: new TextDecoder().decode(reply.body) };
      },
      unknown: () => {
        try {
          reach.stat('no-such-environment', '/', true);
        } catch (error) {
          return { text: /** @type {Error} */ (error).message };
        }
        return { text: 'no error' };
      },
    });
  }
}
