// "Let agents on NAME drive this browser": the machines a person gave the whole browser to, by the key each proved. It is no grant: no
// navigation, restart or update ends it, only the person does. Read at every call. No chrome.* here, so it can be tested alone.

const PEER = /^sha256:[0-9a-f]{64}$/;

/**
 * @param load () => what was stored: { [peer]: { since } }, or undefined
 * @param save (machines) => stores it
 * @param onOff (peers) => ends what the agents of these machines are doing, at once
 */
export function createFullControl({ load, save, onOff = () => {}, now = Date.now }) {
  let machines = Object.create(null);
  let changes = Promise.resolve();
  const ready = Promise.resolve(load()).then((stored) => {
    for (const [peer, entry] of Object.entries(stored ?? {})) if (PEER.test(peer)) machines[peer] = { since: Number(entry?.since) || 0 };
  });
  ready.catch(() => {});

  const write = () => {
    const copy = { ...machines };
    changes = changes.then(() => save(copy), () => save(copy));
    return changes;
  };

  function off(peers) {
    const held = peers.filter((peer) => machines[peer] !== undefined);
    // First here, where every call looks, and only then on disk.
    for (const peer of held) delete machines[peer];
    if (held.length > 0) onOff(held);
    return held;
  }

  return {
    ready,
    /** Whether agents of the machine with this key drive the browser. */
    allows: (peer) => typeof peer === "string" && machines[peer] !== undefined,
    machines: () => ({ ...machines }),
    async set(peer, on) {
      if (typeof peer !== "string" || !PEER.test(peer)) throw new Error("That is no paired machine");
      await ready;
      if (on) machines[peer] ??= { since: now() };
      else off([peer]);
      await write();
    },
    /** The person's stop: off for every machine, before this returns. */
    stop() {
      const held = off(Object.keys(machines));
      return ready.then(() => {
        off(Object.keys(machines));
        return write();
      }).then(() => held);
    },
  };
}
