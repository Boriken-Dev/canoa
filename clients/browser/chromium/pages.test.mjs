// The extension's own pages follow the browser's light or dark: each links the shared stylesheet, which declares both
// schemes and draws the dark colours only under `prefers-color-scheme: dark`, and none pins the page to one scheme.
import assert from 'node:assert/strict';
import { existsSync, readFileSync } from 'node:fs';
import test from 'node:test';

const read = (name) => readFileSync(new URL(name, import.meta.url), 'utf8');
const pages = ['welcome.html', 'permissions.html', 'acp-request.html'];

test('the stylesheet declares both schemes and a dark palette under the browser\'s preference', () => {
  const css = read('pages.css');
  assert.match(css, /color-scheme:\s*light dark\s*;/);
  assert.match(css, /@media \(prefers-color-scheme: dark\)/);
  const light = css.slice(0, css.indexOf('@media'));
  const dark = css.slice(css.indexOf('@media'));
  for (const name of ['--page', '--surface', '--border', '--text', '--muted', '--accent', '--on-accent', '--warn']) {
    assert.ok(light.includes(`${name}:`), `${name} has a light value`);
    assert.ok(dark.includes(`${name}:`), `${name} has a dark value`);
  }
});

for (const page of pages) {
  test(`${page} takes both schemes from the shared stylesheet and pins neither`, () => {
    const html = read(page);
    const link = /<link rel="stylesheet" href="([^"]+)">/.exec(html);
    assert.ok(link, 'links a stylesheet');
    assert.equal(link[1], 'pages.css');
    assert.ok(existsSync(new URL(link[1], import.meta.url)), 'the stylesheet is there');
    assert.doesNotMatch(html, /color-scheme:\s*(dark|light)\s*[;}]/, 'no single scheme in the page');
    assert.doesNotMatch(html, /#101820/, 'the dark-only background is gone');
  });
}
