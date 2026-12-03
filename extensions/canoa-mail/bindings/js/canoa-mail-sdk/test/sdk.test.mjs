// The mail SDK for JavaScript: its helpers, the providers and clients it writes, and that what the host calls reaches a backend written
// with it. Needs GUATIAO_NODE (node --import <canoa-sdk>/tools/guatiao_hook.mjs --test test/).
import assert from 'node:assert/strict';
import test from 'node:test';

import { BadValue, Unsupported } from 'guatiao';

import {
  AUTH_REFUSED_PREFIX,
  MailBackend,
  MailBackendClient,
  Mailbox,
  MailboxClient,
  WELL_KNOWN_FOLDERS,
  authRefused,
  findFolder,
  isValidId,
  plainSubject,
  wellKnown,
} from '../src/index.js';

const folders = [
  { id: 'f1', path: 'Inbox', name: 'Inbox' },
  { id: 'f2', path: 'Work/Reports', name: 'Reports' },
  { id: 'f3', path: 'Home/Reports', name: 'Reports' },
];

test('a folder is found by id, path or an unshared name, and a shared name is refused', () => {
  assert.equal(findFolder(folders, ' inbox ').id, 'f1');
  assert.equal(findFolder(folders, 'f2').path, 'Work/Reports');
  assert.equal(findFolder(folders, 'home/reports').id, 'f3');
  assert.throws(() => findFolder(folders, 'reports'), (e) => e instanceof BadValue && /name a path/.test(e.message));
  assert.throws(() => findFolder(folders, 'nothing'), /no folder is named nothing/);
});

test('a subject loses the prefixes replies and forwards add', () => {
  assert.equal(plainSubject('Re: AW: Fwd: Lunch'), 'Lunch');
  assert.equal(plainSubject('  Lunch '), 'Lunch');
});

test('the well-known names and the backend id rule', () => {
  assert.equal(wellKnown('Sent Items'), 'sentitems');
  assert.equal(wellKnown('nothing'), undefined);
  assert.deepEqual(WELL_KNOWN_FOLDERS.slice(0, 2), ['inbox', 'sent']);
  assert.ok(isValidId('my_mail2') && !isValidId('My Mail') && !isValidId(''));
});

test('a sign-in that failed is refused with the words the host reads', () => {
  assert.match(authRefused('bad password').message, new RegExp(`^${AUTH_REFUSED_PREFIX}bad password$`));
});

test('a backend subclass serves mail_backend, and a slot it leaves refuses', () => {
  assert.deepEqual(MailBackend.kinds.map((k) => k.name), ['mail_backend']);
  assert.throws(() => new MailBackend().open({}, {}), Unsupported);
  assert.throws(() => new Mailbox().folders(), Unsupported);
  assert.equal(new Mailbox().sendMessage, undefined, 'an optional slot is left unfilled, so the host runs its default');
});

test('a client is of its kind, and the mailbox a backend opens is a mailbox client', () => {
  assert.equal(MailBackendClient.kind.name, 'mail_backend');
  assert.equal(MailboxClient.kind.name, 'mailbox');
  assert.equal(typeof MailboxClient.prototype.findByMessageId, 'function');
  assert.throws(() => new MailboxClient({ has: () => false }).sendMessage({}), Unsupported);
});
