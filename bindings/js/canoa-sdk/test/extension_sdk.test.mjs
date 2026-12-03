// tools/write_extension_sdk.mjs: what it reads, what it writes for an extension, and that what canoa-mail commits is current. Needs
// GUATIAO_NODE (the generator runs Guatiao's kind writer).
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { copyFileSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import test from 'node:test';
import { fileURLToPath } from 'node:url';

import { className, methodName, typeOf } from '../tools/write_extension_sdk.mjs';

const here = path.dirname(fileURLToPath(import.meta.url));
const tool = path.resolve(here, '../tools/write_extension_sdk.mjs');
const mail = path.resolve(here, '../../../../extensions/canoa-mail');

const run = (folder, ...flags) => spawnSync(process.execPath, [tool, folder, ...flags], { encoding: 'utf8' });

/** An extension called canoa-demo with canoa-mail's kinds and models, in a folder of its own. */
function demo() {
  const folder = path.join(mkdtempSync(path.join(tmpdir(), 'canoa-ext-')), 'canoa-demo');
  mkdirSync(path.join(folder, 'include'), { recursive: true });
  for (const kind of ['kinds', 'schemas']) {
    copyFileSync(path.join(mail, `include/canoa-mail.${kind}.json`), path.join(folder, `include/canoa-demo.${kind}.json`));
  }
  return folder;
}

test('what canoa-mail commits is what its descriptions write', () => {
  const done = run(mail, '--check');
  assert.equal(done.status, 0, done.stderr);
});

test('it writes the package of an extension, and --check says when it is stale', () => {
  const folder = demo();
  try {
    assert.equal(run(folder).status, 0);
    const src = path.join(folder, 'bindings/js/canoa-demo-sdk/src');
    assert.deepEqual(readdirSync(src).sort(), ['canoa.js', 'consumers.js', 'index.js', 'kinds.d.ts', 'kinds.js', 'models.d.ts', 'providers.js']);
    assert.equal(run(folder, '--check').status, 0);
    writeFileSync(path.join(src, 'providers.js'), '// edited\n');
    const stale = run(folder, '--check');
    assert.equal(stale.status, 1);
    assert.match(stale.stderr, /canoa-demo\/bindings\/js\/canoa-demo-sdk\/src\/providers\.js is not what/);
    // what is the extension's own is not written over
    writeFileSync(path.join(src, 'index.js'), '// mine\n');
    assert.equal(run(folder).status, 0);
    assert.equal(readFileSync(path.join(src, 'index.js'), 'utf8'), '// mine\n');
  } finally {
    rmSync(path.dirname(folder), { recursive: true, force: true });
  }
});

test('a client has the slots of its kind by their JavaScript names, and the defaults of the slots a provider may leave', () => {
  const consumers = readFileSync(path.join(mail, 'bindings/js/canoa-mail-sdk/src/consumers.js'), 'utf8');
  assert.match(consumers, /findByMessageId\(messageId\) \{\n    return this\.invoke\('findByMessageId', false, messageId\);/);
  assert.match(consumers, /validate\(request\) \{\n    return this\.invoke\('validate', true, request\);/);
  assert.match(consumers, /defaultSendMessage\(_message\) \{\n    throw new Unsupported/);
  assert.match(consumers, /register\(MailBackendClient, MailboxClient\);/);
});

test('a kind canoa-sdk has is not an extension kind: its provider base is not written', () => {
  const providers = readFileSync(path.join(mail, 'bindings/js/canoa-mail-sdk/src/providers.js'), 'utf8');
  assert.doesNotMatch(providers, /class HostReach/);
  assert.match(providers, /class MailBackend extends CanoaProvider/);
});

test('names of kinds, slots and models', () => {
  assert.equal(className('mail_backend'), 'MailBackend');
  assert.equal(methodName('find_by_message_id'), 'findByMessageId');
  const person = { type: 'object', properties: { name: { type: 'string' } }, required: ['name'] };
  const named = new Map([[JSON.stringify({ properties: { name: { type: 'string' } }, required: ['name'], type: 'object' }), 'Person']]);
  assert.equal(typeOf({ type: 'string' }, named), 'string');
  assert.equal(typeOf({ type: ['string', 'null'] }, named), 'string | null');
  assert.equal(typeOf({ type: 'array', items: { type: 'integer' } }, named), 'Array<number>');
  assert.equal(typeOf({ anyOf: [{ enum: ['a', 'b'], type: 'string' }, { type: 'null' }] }, named), '"a" | "b" | null');
  assert.equal(typeOf({ ...person, type: ['object', 'null'] }, named), 'Person | null');
  assert.equal(typeOf({ type: 'object', properties: { x: { type: 'number' } } }, named), 'Record<string, unknown>');
  assert.equal(typeOf({}, named), 'unknown');
});
