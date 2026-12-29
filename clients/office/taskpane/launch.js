// Starting the Canoa on this computer from the task pane, and the secret a manifest rendered for a shared computer carries. Pure:
// it takes `fetch` and the clock as arguments and imports nothing from Office.js, so it runs under `node --test`.
//
// A page cannot start a program. What it can do is ask the small launcher that holds this address while no host runs
// (the office-launcher command), which answers the host's list with `launcher = "/office/launch"` and starts the host the
// page asks it to. A host that runs answers the same path with its entries. The list is a document in the configuration file's
// format, which `parseIndex` reads.

/** Where a host lists itself: `/` and this build's configuration file name. */
export const HOST_INDEX = '/canoa.cfg';

/** Where the launcher is asked to start a host. The launcher's own index names it; this is the only value taken. */
export const LAUNCH_PATH = '/office/launch';
/** The header the secret travels in, and the address parameter the manifest carries it in. */
export const KEY_HEADER = 'x-canoa-office-key';
export const KEY_PARAMETER = 'office_key';

/**
 * The secret in a pane's address (`?office_key=<64 hex digits>`), or undefined. Only that shape is taken: the page sends it on,
 * and a value of any other shape is not one the host made.
 * @param {string} search  `location.search`
 * @returns {string|undefined}
 */
export function keyOf(search) {
  const key = new URLSearchParams(search).get(KEY_PARAMETER);
  return key !== null && /^[0-9a-fA-F]{64}$/.test(key) ? key.toLowerCase() : undefined;
}

/**
 * The headers of a request to this host's own routes.
 * @param {string|undefined} key
 * @param {Record<string, string>} [more]
 * @returns {Record<string, string>}
 */
export function headersFor(key, more = {}) {
  return key === undefined ? { ...more } : { ...more, [KEY_HEADER]: key };
}

/**
 * The text of a basic (`"..."`) TOML string that starts at `text[0]`, and what follows it; null when it does not end.
 * @param {string} text
 * @returns {[string, string]|null}
 */
function basicString(text) {
  const escapes = { b: '\b', t: '\t', n: '\n', f: '\f', r: '\r', '"': '"', '\\': '\\' };
  let out = '';
  for (let at = 1; at < text.length; at += 1) {
    const char = text[at];
    if (char === '"') return [out, text.slice(at + 1)];
    if (char !== '\\') {
      out += char;
      continue;
    }
    at += 1;
    const next = text[at];
    const width = next === 'u' ? 4 : next === 'U' ? 8 : 0;
    if (width > 0) {
      const code = Number.parseInt(text.slice(at + 1, at + 1 + width), 16);
      if (Number.isNaN(code) || code > 0x10ffff) return null;
      out += String.fromCodePoint(code);
      at += width;
    } else if (next in escapes) {
      out += escapes[next];
    } else {
      return null;
    }
  }
  return null;
}

/**
 * One TOML value at the start of `text` (a string, a boolean, a number or an array of them) and what follows it; null when it is
 * none of those.
 * @param {string} text
 * @returns {[unknown, string]|null}
 */
function valueAt(text) {
  const source = text.trimStart();
  if (source.startsWith('"')) return basicString(source);
  if (source.startsWith("'")) {
    const end = source.indexOf("'", 1);
    return end < 0 ? null : [source.slice(1, end), source.slice(end + 1)];
  }
  if (source.startsWith('[')) {
    const items = [];
    let rest = source.slice(1).trimStart();
    while (!rest.startsWith(']')) {
      const item = valueAt(rest);
      if (item === null) return null;
      items.push(item[0]);
      rest = item[1].trimStart();
      if (rest.startsWith(',')) rest = rest.slice(1).trimStart();
      else if (!rest.startsWith(']')) return null;
    }
    return [items, rest.slice(1)];
  }
  const word = /^(true|false)(?![\w-])/.exec(source);
  if (word) return [word[1] === 'true', source.slice(word[0].length)];
  const number = /^[+-]?\d[\d_]*(\.\d+)?([eE][+-]?\d+)?(?![\w-])/.exec(source);
  return number ? [Number(number[0].replaceAll('_', '')), source.slice(number[0].length)] : null;
}

/**
 * Reads the list a host serves, a document in the configuration file's format (TOML), as far as the pane needs: `key = value`
 * lines with strings, booleans, numbers and arrays of them, `[name]` tables and `[[name]]` arrays of tables, and comments. A
 * line of any other form (a multi-line string, an inline table, a date) is left out, and so is the value on it; nothing throws.
 * @param {string} text
 * @returns {Record<string, unknown>}
 */
export function parseIndex(text) {
  const index = {};
  let table = index;
  const lines = String(text).split(/\r?\n/);
  for (let at = 0; at < lines.length; at += 1) {
    const line = lines[at].trim();
    if (line === '' || line.startsWith('#') || line.includes('__proto__')) continue;
    const array = /^\[\[\s*([\w-]+)\s*\]\](\s*#.*)?$/.exec(line);
    if (array) {
      table = {};
      const list = Array.isArray(index[array[1]]) ? index[array[1]] : (index[array[1]] = []);
      list.push(table);
      continue;
    }
    const header = /^\[\s*([\w-]+)\s*\](\s*#.*)?$/.exec(line);
    if (header) {
      table = index[header[1]] = {};
      continue;
    }
    const pair = /^([\w-]+)\s*=\s*(.*)$/.exec(line);
    if (!pair) continue;
    // A multi-line string runs to its closing quotes: skip it whole.
    const quotes = ['"'.repeat(3), "'".repeat(3)].find((each) => pair[2].startsWith(each));
    if (quotes) {
      let rest = pair[2].slice(3);
      while (!rest.includes(quotes) && at + 1 < lines.length) {
        at += 1;
        rest = lines[at];
      }
      continue;
    }
    const value = valueAt(pair[2]);
    if (value === null || !/^\s*(#.*)?$/.test(value[1])) continue;
    table[pair[1]] = value[0];
  }
  return index;
}

/**
 * What a host's list says of what answered: `host` (a Canoa lists its entries), `launcher` (nothing runs; this offers to
 * start it) or `unknown` (anything else, or no answer).
 * @param {unknown} index
 * @returns {'host'|'launcher'|'unknown'}
 */
export function indexKind(index) {
  if (index === null || typeof index !== 'object') return 'unknown';
  if (index.launcher === LAUNCH_PATH) return 'launcher';
  return Array.isArray(index.entries) ? 'host' : 'unknown';
}

/**
 * What answers at this address now.
 * @param {typeof fetch} fetchImpl
 * @returns {Promise<'host'|'launcher'|'unknown'>}
 */
export async function whatAnswers(fetchImpl = fetch) {
  try {
    const response = await fetchImpl('/' + encodeURIComponent(HOST_INDEX.slice(1)), { cache: 'no-store' });
    return response.ok ? indexKind(parseIndex(await response.text())) : 'unknown';
  } catch {
    return 'unknown';
  }
}

/**
 * Asks the launcher to start a host.
 * @param {{key?: string, fetchImpl?: typeof fetch}} options
 * @returns {Promise<{started: boolean, said?: string}>}
 */
export async function startHost({ key, fetchImpl = fetch } = {}) {
  try {
    const response = await fetchImpl(LAUNCH_PATH, { method: 'POST', credentials: 'same-origin', headers: headersFor(key) });
    if (response.ok) return { started: true };
    let said;
    try {
      said = (await response.json()).said;
    } catch {
      said = undefined;
    }
    return { started: false, said: typeof said === 'string' ? said : `the launcher answered ${response.status}` };
  } catch {
    return { started: false, said: 'the launcher did not answer' };
  }
}

/**
 * Waits for a host to answer at this address, looking every `every` milliseconds up to `tries` times.
 * @param {{fetchImpl?: typeof fetch, sleep?: (ms: number) => Promise<void>, tries?: number, every?: number}} options
 * @returns {Promise<boolean>}
 */
export async function waitForHost({ fetchImpl = fetch, sleep = (ms) => new Promise((done) => setTimeout(done, ms)), tries = 60, every = 1000 } = {}) {
  for (let look = 0; look < tries; look += 1) {
    if ((await whatAnswers(fetchImpl)) === 'host') return true;
    await sleep(every);
  }
  return false;
}

/**
 * The whole offer: asks the launcher to start a host and waits for it to answer. The result says which step ended it.
 * @param {{key?: string, fetchImpl?: typeof fetch, sleep?: (ms: number) => Promise<void>, tries?: number, every?: number}} options
 * @returns {Promise<{ok: boolean, said: string}>}
 */
export async function offerStart(options = {}) {
  const asked = await startHost(options);
  if (!asked.started) return { ok: false, said: asked.said ?? 'Canoa was not started' };
  return (await waitForHost(options))
    ? { ok: true, said: 'Canoa is running' }
    : { ok: false, said: 'Canoa was asked to start and has not answered yet' };
}
