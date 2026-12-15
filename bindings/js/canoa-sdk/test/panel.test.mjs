// What a panel tab describes about itself and what its log answers, from the SDK's classes alone: no host and no native library.
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { LogPanelTab, PagePanelTab, PanelTab, SurfacePanelTab, TerminalPanelTab } from '../src/panel.js';

test('a log answers the latest lines it was asked for', () => {
  class Builds extends LogPanelTab {
    static tab = 'builds';
    static title = 'Builds';
    lines() {
      return ['one', 'two', 'three'];
    }
  }
  assert.deepEqual(new Builds().describe(), { id: 'builds', title: 'Builds', shows: 'log' });
  assert.equal(new Builds().tail({ lines: 2 }), 'two\nthree\n');
  assert.equal(new Builds().tail({ lines: 0 }), '');
  assert.equal(new Builds().tail({ lines: 10 }), 'one\ntwo\nthree\n');
});

test('a terminal names its shell and shows no page', () => {
  class Shell extends TerminalPanelTab {
    static tab = 'dev';
    static title = 'Dev shell';
    static shell = 'git-bash';
  }
  assert.deepEqual(new Shell().describe(), { id: 'dev', title: 'Dev shell', shows: 'terminal', shell: 'git-bash' });
  assert.equal(new Shell().tail({ lines: 5 }), '');
});

test('a tab can show a page at an address', () => {
  class Docs extends PagePanelTab {
    static tab = 'docs';
    static title = 'Docs';
    static icon = 'book';
    static url = 'http://127.0.0.1:4100/docs';
  }
  assert.deepEqual(new Docs().describe(), {
    id: 'docs',
    title: 'Docs',
    icon: 'book',
    shows: 'page',
    url: 'http://127.0.0.1:4100/docs',
  });
  assert.equal(new Docs().tail({ lines: 5 }), '');

  class Plain extends PanelTab {
    static tab = 'plain';
    static title = 'Plain';
    static shows = 'page';
    static url = 'https://localhost/';
  }
  assert.equal(new Plain().describe().shows, 'page');
  assert.equal(new Plain().describe().url, 'https://localhost/');
});

test('a surface tab describes its placement and answers both A2UI slots', () => {
  class Status extends SurfacePanelTab {
    static tab = 'status';
    static title = 'Status';
    static place = 'side_panel';
    static refreshSeconds = 3;

    surface({ folder }) {
      return [{ version: '1.0', createSurface: { surfaceId: folder } }];
    }

    action({ surfaceId, context }) {
      return [{ version: '1.0', updateDataModel: { surfaceId, path: '/value', value: context.value } }];
    }
  }
  const status = new Status();
  assert.deepEqual(status.describe(), {
    id: 'status', title: 'Status', shows: 'surface', place: 'side_panel', refresh_seconds: 3,
  });
  assert.deepEqual(JSON.parse(status.render({ tab: 'status', place: 'side_panel', folder: '/work', state: {} })), [
    { version: '1.0', createSurface: { surfaceId: '/work' } },
  ]);
  assert.deepEqual(JSON.parse(status.act({ name: 'check', surfaceId: '/work', context: { value: 7 } })), [
    { version: '1.0', updateDataModel: { surfaceId: '/work', path: '/value', value: 7 } },
  ]);
});
