// Writes src/kinds.js and src/kinds.d.ts from every canoa.*.kinds.json of crates/canoa/include (a kind two documents both describe is
// written once), or with --check says whether they are current (exit 1 if not). guatiao-kind comes from the Node binding of
// Guatiao: GUATIAO_NODE names its folder (bindings/node/guatiao, built).
import path from 'node:path';
import { fileURLToPath } from 'node:url';

import { generateKinds, ownKinds, writeOrCheck } from './kinds_tools.mjs';

const here = path.dirname(fileURLToPath(import.meta.url));
const src = path.resolve(here, '../src');

const written = generateKinds(
  ownKinds().values(),
  'crates/canoa/include/canoa.*.kinds.json',
  'GUATIAO_NODE=<bindings/node/guatiao> node tools/write_kinds.mjs',
);
const current = writeOrCheck(
  Object.fromEntries(Object.entries(written).map(([name, text]) => [path.join(src, name), text])),
  process.argv.includes('--check'),
  (file) => path.basename(file),
);
process.exitCode = current ? 0 : 1;
