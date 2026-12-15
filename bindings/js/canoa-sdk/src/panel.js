// The `panel_tab` kind: a view the application's panels can open.
//
//   export class Builds extends LogPanelTab {
//     static tab = 'builds';
//     static title = 'Builds';
//     lines() { return ['build 41 passed', 'build 42 failed']; }
//   }
//
// A tab shows a shell on the host (`shows = 'terminal'`, optionally the one `shell` names), a log, lines of text the provider keeps
// which the application asks for every couple of seconds while the tab is open (`shows = 'log'`, answered by `tail`), or a page the
// extension serves on this computer's loopback (`shows = 'page'`, at `url`: `http` or `https` on `127.0.0.1`, `[::1]` or `localhost`,
// which the application opens in the person's browser).
//
// A `SurfacePanelTab` draws A2UI in the bottom or side panel and receives its button events through the host.
import { Provider } from './slots.js';

import * as kinds from './kinds.js';
import { dataOf } from './model.js';
import { Unsupported } from 'guatiao';

/** @typedef {'terminal' | 'log' | 'page' | 'surface'} Shows */
/** @typedef {'bottom' | 'side_panel'} Place */
/** @typedef {{tab: string, folder?: string | null, place: Place, state: Record<string, unknown>}} RenderRequest */
/** @typedef {{name: string, surfaceId: string, context: Record<string, unknown>}} SurfaceAction */

/** The most lines a `tail` answers. */
export const MAX_TAIL_LINES = 5000;

/**
 * Subclass it with `tab` (1 to 32 lower-case letters, digits and `_`), `title` and `shows`.
 */
export class PanelTab extends Provider {
  static kinds = [kinds.PanelTab];

  /** @type {string} */ static tab;
  /** @type {string} */ static title;
  /** @type {string | undefined} a line saying what it is */ static help;
  /** @type {string | undefined} the name of one of the application's icons */ static icon;
  /** @type {Shows} */ static shows = 'log';
  /** @type {string | undefined} for a terminal: the id of the shell the host lists that a new tab runs */ static shell;
  /** @type {string | undefined} for a page: its address, `http` or `https` on this computer's loopback */ static url;
  /** @type {Place} */ static place = 'bottom';
  /** @type {number | undefined} seconds between renders while the tab is open */ static refreshSeconds;

  /** The description, from the static fields. */
  info() {
    const c = /** @type {typeof PanelTab} */ (this.constructor);
    return {
      id: c.tab, title: c.title, help: c.help, icon: c.icon, shows: c.shows, shell: c.shell, url: c.url,
      place: c.shows === 'surface' ? c.place : undefined,
      refresh_seconds: c.refreshSeconds,
    };
  }

  describe() {
    return dataOf(this.info());
  }

  /**
   * The latest lines of the log, oldest first, each ended by a newline; empty for a kind that shows no log.
   * @param {{lines: number}} _request at most `MAX_TAIL_LINES`
   * @returns {string}
   */
  tail(_request) {
    return '';
  }

  /** @param {RenderRequest} _request @returns {string} */
  render(_request) {
    throw new Unsupported('this tab shows no surface');
  }

  /** @param {SurfaceAction} _action @returns {string} */
  act(_action) {
    throw new Unsupported('this tab shows no surface');
  }
}

/** A shell on the host: the one `shell` names, or the host's own choice. */
export class TerminalPanelTab extends PanelTab {
  /** @type {Shows} */ static shows = 'terminal';
}

/** A page the extension serves on this computer's loopback: set `url` to `http` or `https` on `127.0.0.1`, `[::1]` or `localhost`. */
export class PagePanelTab extends PanelTab {
  /** @type {Shows} */ static shows = 'page';
}

/** A log: override `lines()` to answer every line the log holds so far, oldest first; `tail` answers the latest of them. */
export class LogPanelTab extends PanelTab {
  /** @type {Shows} */ static shows = 'log';

  /**
   * Every line the log holds, oldest first, with no line break.
   * @returns {string[]}
   */
  lines() {
    return [];
  }

  /** @param {{lines: number}} request */
  tail(request) {
    const wanted = Math.min(Math.max(Math.trunc(Number(request?.lines) || 0), 0), MAX_TAIL_LINES);
    const lines = this.lines();
    const latest = wanted === 0 ? [] : lines.slice(-wanted);
    return latest.map((line) => `${line}\n`).join('');
  }
}

/** A provider-drawn view. Implement `surface(request)` and `action(event)` to return A2UI messages. */
export class SurfacePanelTab extends PanelTab {
  /** @type {Shows} */ static shows = 'surface';

  /** @param {RenderRequest} _request @returns {object[]} */
  surface(_request) {
    throw new Unsupported('implement surface(request)');
  }

  /** @param {SurfaceAction} _event @returns {object[]} */
  action(_event) {
    throw new Unsupported('implement action(event)');
  }

  /** @param {RenderRequest} request */
  render(request) {
    return JSON.stringify(this.surface(request));
  }

  /** @param {SurfaceAction} event */
  act(event) {
    return JSON.stringify(this.action(event));
  }
}
