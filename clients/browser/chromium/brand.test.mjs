// No script names the brand in a text but through brand.js, so a build of another brand shows none of the default's names. The
// pages and manifests are staged and checked by app/tool/test_build.py.
import assert from 'node:assert/strict';
import { readdirSync, readFileSync } from 'node:fs';
import test from 'node:test';
import { CONFIG_FILE, NAME, PROGRAM } from './brand.js';

const read = (name) => readFileSync(new URL(name, import.meta.url), 'utf8');
const scripts = readdirSync(new URL('.', import.meta.url))
  .filter((name) => /\.m?js$/.test(name) && !name.endsWith('.test.mjs') && name !== 'brand.js');
/** The line of its own that a classic script, which cannot import, keeps. */
const OWN_LINE = `const BRAND_NAME = "${NAME}";`;
const CLASSIC = ['acp-page.js', 'bridge.js'];

// The name as a word of its own (not `needsCanoa`), the program as a command, and the configuration file. Identifiers
// (`dev.boriken.canoa`, `canoa-acp`, `canoa.host.status`, `canoa_grants`) are none of these.
const literal = (text) => text.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
const NAMED = new RegExp([
  `(?<![\\w$.])${literal(NAME)}(?![\\w$])`,
  `(?<![\\w$./-])${literal(PROGRAM)}(?= [a-z-])`,
  `(?<![\\w$./-])${literal(CONFIG_FILE)}`,
].join('|'));

/** The lines with their comments blanked: those that open a line, and `// …` after code. */
const code = (text) => text
  .replace(/^[ \t]*\/\*[\s\S]*?\*\//gm, (comment) => comment.replace(/[^\n]/g, ''))
  .replace(/(^|[ \t])\/\/( .*)?$/gm, '')
  .split('\n');

const naming = (file, text) => code(text).flatMap((line, at) => (NAMED.test(line) ? [`${file}:${at + 1}: ${line.trim()}`] : []));

test('the module holds the default brand\'s names', () => {
  const brand = JSON.parse(read('../../../app/brand.json'));
  assert.deepEqual([NAME, PROGRAM, CONFIG_FILE], [brand.name, brand.program, brand.config_file]);
});

test('each classic script keeps the module\'s name on one line', () => {
  for (const file of CLASSIC) assert.equal(read(file).split(OWN_LINE).length - 1, 1, `${file} holds ${OWN_LINE} once`);
});

test('no text names the brand outside the module', () => {
  const found = scripts.flatMap((file) => {
    const text = read(file);
    return naming(file, CLASSIC.includes(file) ? text.replace(OWN_LINE, '') : text);
  });
  assert.deepEqual(found, [], 'take the name from brand.js');
});

test('the check sees a name in a text, and not in a comment or an identifier', () => {
  for (const text of [`say("${NAME} did not answer");`, `\`${NAME}'s chat\``, `'run ${PROGRAM} revoke'`, `"see ${CONFIG_FILE}"`]) {
    assert.equal(naming('x.js', text).length, 1, text);
  }
  const clean = `// ${NAME} on this computer\n/** ${NAME} */\nsend("canoa.host.status", needs${NAME}); // ${PROGRAM} serve\nconst ID = "dev.boriken.canoa";`;
  assert.deepEqual(naming('x.js', clean), []);
});
