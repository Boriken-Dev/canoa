// A provider that reaches files and the network through the host, in TypeScript. The host strips the types when it loads this file and
// checks none: the types are for your editor and `tsc`, which `npm test` runs over this folder. Only syntax that is plain JavaScript
// once the types are gone is accepted (no `enum`, no parameter properties, no decorators).
import { FileNotFoundError } from '../../../../bindings/js/canoa-sdk/src/errors.js';
import { CatalogGenerator, fieldsOf, release } from '../../../../bindings/js/canoa-sdk/src/content.js';
import { env, type Host } from '../../../../bindings/js/canoa-sdk/src/host.js';
import { http, type HttpReply } from '../../../../bindings/js/canoa-sdk/src/http.js';
import type { Path } from '../../../../bindings/js/canoa-sdk/src/path.js';

interface Fields {
  path: string;
  mirror?: string;
}

/** A file of the session's environment, or the address that mirrors it. */
function catalogAt(place: Host, fields: Fields): string {
  const file: Path = place.path(fields.path);
  if (file.isFile()) return file.readText();
  if (!fields.mirror) throw new FileNotFoundError(`${file} is not there and no mirror is named`);
  const reply: HttpReply = http.get(fields.mirror, { timeout: [5, 30], headers: { accept: 'application/json' } });
  if (!reply.ok) throw new Error(`the mirror answered ${reply.status}`);
  return reply.text();
}

/** The catalog of the folder generator, with its fields typed. */
export class FolderCatalogTs extends CatalogGenerator {
  static generator = 'folder_catalog_ts';
  static title = 'A catalog in a folder, in TypeScript';
  static types = ['skills'];
  static reads: 'required' | 'optional' | 'absent' = 'absent';
  static values = {
    type: 'object',
    additionalProperties: false,
    required: ['path'],
    properties: {
      path: { type: 'string', title: 'File' },
      mirror: { type: 'string', title: 'Address to read when the file is not there', default: '' },
    },
  };

  override generate(request: { fields: string }, spawner: { destroy(): void }, content: { destroy(): void }): string {
    release(spawner);
    release(content);
    return catalogAt(env(), fieldsOf(request) as unknown as Fields);
  }
}
