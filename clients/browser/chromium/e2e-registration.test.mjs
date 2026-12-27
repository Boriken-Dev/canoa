import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import test from "node:test";

import { isRun, leftBehind, nameOf } from "./e2e/registration.mjs";

test("only an entry named for an end-to-end run whose process has ended is left behind", () => {
  const names = [
    "dev.boriken.canoa", "dev.boriken.canoa.e2e", "dev.boriken.canoa.e2e.p", "dev.boriken.canoa.e2e.p0", "dev.boriken.canoa.e2e.p12x",
    "dev.boriken.canoa.e2e.px.p12", "com.example.p12", "dev.boriken.canoa.e2e.p-12", nameOf(12), nameOf(34),
  ];
  assert.deepEqual(leftBehind(names, (pid) => pid === 34), [nameOf(12)]);
  assert.deepEqual(leftBehind(names, () => true), []);
});

test("a run is a process that is still there", () => {
  assert.equal(isRun(process.pid), true);
  const ended = spawnSync(process.execPath, ["-e", ""], { windowsHide: true });
  assert.equal(isRun(ended.pid), false);
});
