// A mail backend written in JavaScript: a mailbox of two fixed messages, so canoa-mail has an account to list, search and read through
// a script. Offered to the host like any extension's, it adds the backend `standin_js` to `mail/accounts`.
//
// It uses the SDK of the kinds canoa-mail defines, on top of canoa-sdk: `MailBackend` for the provider and `Mailbox` for the object
// `open` answers with.
import { BadValue } from 'guatiao';

import { FOLDER_INBOX, MailBackend, Mailbox, plainSubject } from '../../../../extensions/canoa-mail/bindings/js/canoa-mail-sdk/src/index.js';

const FOLDERS = [{ id: FOLDER_INBOX, name: 'Inbox', path: 'Inbox', total: 2, unread: 1 }];

/** @param {string} owner */
const messages = (owner) => {
  const sender = { name: 'Bo', address: 'bo@example.org' };
  return [
    { id: 'm1', subject: 'Re: Lunch on Friday', from: sender, to: [{ name: '', address: owner }], received: '2026-12-01T10:00:00Z', unread: true, folder: FOLDER_INBOX, preview: 'Noon works.', conversation: 'c1' },
    { id: 'm2', subject: 'Lunch on Friday', from: { name: 'Ana', address: owner }, to: [sender], received: '2026-12-01T09:00:00Z', unread: false, folder: FOLDER_INBOX, preview: 'Are you free?', conversation: 'c1' },
  ];
};

/**
 * The account's settings of a `validate` or `open` request: they come as JSON text.
 * @param {any} request
 */
const settingsOf = (request) => JSON.parse((request.toJS ? request.toJS() : request).settings);

/** The mailbox `open` answers with: every slot reads the two fixed messages. */
class StandinMailbox extends Mailbox {
  /** @param {string} owner */
  constructor(owner) {
    super();
    this.items = messages(owner);
  }

  folders() {
    return FOLDERS;
  }

  /** @param {any} query */
  search(query) {
    const wanted = query.toJS ? query.toJS() : query;
    const text = (wanted.text ?? '').toLowerCase();
    const found = this.items.filter((m) => `${m.subject}${m.preview}`.toLowerCase().includes(text));
    return { items: found.slice(0, Number(wanted.limit ?? 20)), more: false, total: found.length };
  }

  /** @param {string} id */
  read(id) {
    const item = this.items.find((m) => m.id === id);
    if (!item) throw new BadValue(`no message ${id}`);
    return { summary: item, body: `${item.preview}\n`, attachments: [], message_id: `<${id}@example.org>` };
  }

  /** @param {string} messageId */
  findByMessageId(messageId) {
    return this.items.find((m) => `<${m.id}@example.org>` === messageId)?.id ?? null;
  }

  /** @param {any} ids */
  summaries(ids) {
    const wanted = ids.toJS ? ids.toJS() : ids;
    return wanted.flatMap((/** @type {string} */ name) => this.items.filter((m) => m.id === name));
  }

  /** @param {any} summary */
  thread(summary) {
    const mine = (summary.toJS ? summary.toJS() : summary).conversation;
    return [...this.items].reverse().filter((m) => m.conversation === mine);
  }

  /** @param {any} draft */
  draft(draft) {
    const wanted = draft.toJS ? draft.toJS() : draft;
    return { id: 'd1', subject: plainSubject(wanted.subject ?? ''), folder: 'drafts' };
  }

  change() {}
}

/** The backend `standin_js`. */
export class StandinMail extends MailBackend {
  describe() {
    return {
      id: 'standin_js',
      title: 'Stand-in mail (JavaScript)',
      description: 'A mailbox of two fixed messages, written in JavaScript',
      no_secret_state: 'needs no password',
      schema: { type: 'object', properties: { owner: { type: 'string', default: 'ana@example.org' } } },
    };
  }

  /** @param {any} request */
  validate(request) {
    const owner = settingsOf(request).owner ?? '';
    if (!owner.includes('@')) throw new BadValue('owner is not a mail address');
    return { needs_secret: false, details: [owner], check_urls: [] };
  }

  /** @param {any} request */
  open(request) {
    return new StandinMailbox(settingsOf(request).owner ?? 'ana@example.org');
  }
}
