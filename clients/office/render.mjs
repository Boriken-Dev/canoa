// Renders an add-in manifest for one origin and brand.
import { readFileSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
const defaultBrand = new URL('../../app/brand.json', import.meta.url);
const rules = JSON.parse(readFileSync(new URL('../../app/tool/branded.json', import.meta.url), 'utf8'));

/** The add-in ids: fixed per kind, so a person who renders again for another origin replaces the add-in, not adds a second. */
export const IDS = {
  outlook: '9aa21379-39d3-4bf5-a771-e341b13d51db',
  documents: '4c67403b-6e15-4886-9bfb-c624ca3fcf8a',
};

/** The add-in's version in the manifest: four numbers. */
export const VERSION = '0.1.0.0';

/** The Office applications a documents manifest may name, as Office's manifest calls them, with the application each is. */
export const DOCUMENT_HOSTS = { Document: 'Word', Workbook: 'Excel', Presentation: 'PowerPoint' };

/**
 * `origin` as the manifest writes it, or an error: `https://host[:port]` with nothing after it. Office on the web loads only
 * HTTPS pages, and a path, a query, a fragment or a login in the address would not be an origin.
 * @param {string} origin
 * @returns {string}
 */
export function checkOrigin(origin) {
  let url;
  try {
    url = new URL(origin);
  } catch {
    throw new Error(`not an address: ${origin}`);
  }
  if (url.protocol !== 'https:') throw new Error('the origin must be https: Office on the web loads no other page');
  if (url.username || url.password || url.search || url.hash || (url.pathname !== '/' && url.pathname !== '')) {
    throw new Error('the origin is a scheme, a host and an optional port, with nothing after it');
  }
  if (!/^[a-z0-9.-]+$/.test(url.hostname)) throw new Error('the origin names a host of letters, digits, hyphens and dots');
  return url.origin;
}

/**
 * The query that carries the home's secret in the pane's address, or nothing. The secret is exactly 64 hexadecimal digits, which
 * need no escaping anywhere in the manifest.
 * @param {string|undefined} secret
 * @returns {string}
 */
export function keyQuery(secret) {
  if (secret === undefined) return '';
  const key = String(secret).trim();
  if (!/^[0-9a-fA-F]{64}$/.test(key)) throw new Error('the secret is 64 hexadecimal digits: the contents of the secret file in the home of the host');
  return `?office_key=${key.toLowerCase()}`;
}

/** `text` safe inside an XML attribute or element. */
function escapeXml(text) {
  return text.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;').replace(/'/g, '&apos;');
}

/**
 * The manifest of `kind` for `origin`.
 * @param {'outlook'|'documents'} kind
 * @param {{origin: string, hosts?: string[], secret?: string, brandFile?: string, template?: string}} options  `hosts`: which of `Document`, `Workbook`
 *   and `Presentation` a documents manifest names, all three by default; `secret`: the 64 hexadecimal digits the host keeps in its home
 *   when `[host.web] office_secret` is on, which the pane's address then carries; `template` is for tests.
 * @returns {string}
 */
export function render(kind, options) {
  if (!Object.hasOwn(IDS, kind)) throw new Error(`unknown manifest: ${kind} (outlook or documents)`);
  const origin = checkOrigin(options.origin);
  const key = keyQuery(options.secret);
  const template = options.template ?? readFileSync(join(here, kind, 'manifest.xml.in'), 'utf8');
  let hostsXml = '';
  if (kind === 'documents') {
    const hosts = options.hosts && options.hosts.length > 0 ? options.hosts : Object.keys(DOCUMENT_HOSTS);
    for (const host of hosts) {
      if (!Object.hasOwn(DOCUMENT_HOSTS, host)) throw new Error(`unknown host: ${host} (${Object.keys(DOCUMENT_HOSTS).join(', ')})`);
    }
    hostsXml = [...new Set(hosts)].map((host) => `    <Host Name="${host}"/>`).join('\n');
  }
  const standard = JSON.parse(readFileSync(defaultBrand, 'utf8'));
  const brandFile = options.brandFile || process.env.BRAND_FILE;
  const brand = brandFile ? JSON.parse(readFileSync(brandFile, 'utf8')) : standard;
  if (typeof brand.name !== 'string' || !brand.name.trim()) throw new Error('the brand file needs a name');
  let xml = template
    .replaceAll('{{KEY}}', key)
    .replaceAll('{{ORIGIN}}', escapeXml(origin))
    .replaceAll('{{ID}}', IDS[kind])
    .replaceAll('{{VERSION}}', VERSION)
    .replaceAll('{{HOSTS}}', hostsXml);
  for (const [format, pattern, key] of rules[`office/${kind}/manifest.xml.in`]) {
    if (format !== 'xml' || key !== 'name') throw new Error(`unknown manifest rule: ${format}/${key}`);
    const old = pattern.replace('{}', () => escapeXml(standard[key]));
    if (!xml.includes(old)) throw new Error(`${kind}/manifest.xml.in does not hold ${old}`);
    xml = xml.replaceAll(old, () => pattern.replace('{}', () => escapeXml(brand[key])));
  }
  return xml;
}

/** Reads the command line: the kind first, then `--origin`, `--hosts` and `--out`, each with a value. */
export function parseArguments(argv) {
  const [kind, ...rest] = argv;
  const options = {};
  for (let at = 0; at < rest.length; at += 2) {
    const name = rest[at];
    const value = rest[at + 1];
    if (!['--origin', '--hosts', '--out', '--secret', '--secret-file', '--brand'].includes(name) || value === undefined) throw new Error(`unexpected argument: ${name}`);
    options[name.slice(2)] = value;
  }
  if (options.secret !== undefined && options['secret-file'] !== undefined) throw new Error('give --secret or --secret-file, not both');
  return {
    kind,
    origin: options.origin,
    hosts: options.hosts?.split(',').filter(Boolean),
    out: options.out,
    secret: options.secret,
    secretFile: options['secret-file'],
    ...(options.brand === undefined ? {} : { brandFile: options.brand }),
  };
}

function main() {
  const usage = 'usage: node render.mjs outlook|documents --origin https://HOST [--brand FILE] [--hosts Document,Workbook,Presentation] [--secret HEX | --secret-file FILE] [--out FILE]';
  let parsed;
  try {
    parsed = parseArguments(process.argv.slice(2));
    if (!parsed.origin) throw new Error('--origin is required');
    const secret = parsed.secretFile === undefined ? parsed.secret : readFileSync(parsed.secretFile, 'utf8');
    const manifest = render(parsed.kind, { ...parsed, secret });
    if (parsed.out) writeFileSync(parsed.out, manifest);
    else process.stdout.write(manifest);
  } catch (error) {
    process.stderr.write(`${error.message}\n${usage}\n`);
    process.exitCode = 2;
  }
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) main();
