// The extension loads itself again for a whole new build in its folder, once, and never over someone's work.
import test from "node:test";
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { createSelfUpdate } from "./self-update.js";

const OLD = "1".repeat(32);
const NEW = "2".repeat(32);
const sha = (text) => createHash("sha256").update(text).digest("hex");

function folder({ build = NEW, running = OLD } = {}) {
  const files = { "manifest.json": "{}", "background.js": "new" };
  const kept = { build: undefined };
  const state = { files, kept, holds: "", reloads: 0 };
  state.stamp = { build, files: Object.fromEntries(Object.entries(files).map(([name, text]) => [name, sha(text)])) };
  state.update = createSelfUpdate({
    build: running,
    read: async (name) => {
      const text = name === "build.json" ? JSON.stringify(state.stamp) : files[name];
      if (text === undefined) throw new Error("no such file");
      return new TextEncoder().encode(text);
    },
    busy: async () => state.holds,
    asked: { get: async () => kept.build, set: async (id) => { kept.build = id; } },
    reload: () => { state.reloads += 1; },
  });
  return state;
}

test("a whole new build is loaded, once, and the same build is left alone", async () => {
  const state = folder();
  assert.equal(await state.update.waiting(), true);
  assert.equal(await state.update.look(), "reloading");
  assert.equal(state.kept.build, NEW);
  // The browser went on with the old code: it is not tried for ever.
  assert.equal(await state.update.look(), "tried");
  assert.equal(state.reloads, 1);
  const same = folder({ running: NEW });
  assert.equal(await same.update.look(), "current");
  assert.equal(await same.update.waiting(), false);
  assert.equal(same.reloads, 0);
});

test("a copy under way is waited for", async () => {
  const state = folder();
  state.files["background.js"] = "old";
  assert.equal(await state.update.look(), "copying");
  delete state.files["background.js"];
  assert.equal(await state.update.look(), "copying");
  assert.equal(state.kept.build, undefined, "it is not counted as tried");
  state.files["background.js"] = "new";
  assert.equal(await state.update.look(), "reloading");
});

test("an agent at work or an open page holds it, and the person's own word does not wait", async () => {
  const state = folder();
  state.holds = "a page is open";
  assert.equal(await state.update.look(), "waiting");
  assert.equal(await state.update.look({ now: true }), "reloading");
  assert.equal(state.reloads, 1);
});

test("a checkout, a folder with no stamp and one that says nonsense never reload", async () => {
  const checkout = folder({ running: null });
  assert.equal(await checkout.update.look({ now: true }), "checkout");
  const state = folder();
  for (const stamp of [undefined, null, {}, { build: "x", files: {} }, { build: NEW, files: null }]) {
    state.stamp = stamp;
    assert.equal(await state.update.look(), "current", JSON.stringify(stamp));
  }
  state.stamp = { build: NEW, files: {} };
  assert.equal(await state.update.look(), "copying");
  assert.equal(checkout.reloads + state.reloads, 0);
});
