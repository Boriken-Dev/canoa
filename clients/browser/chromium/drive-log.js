// What agents that drive this browser did, for the person to read afterwards: when, which program and from where, which tool, on which tab and site, and
// whether it worked. Never what a page held, an address past its site, or what was typed. No chrome.* here.

const PART = 200;
const PARTS = 25;
const PREFIX = "canoa_drive_log_";
const INDEX = `${PREFIX}index`;

/**
 * Kept in parts, so that one more line writes a small one and not the whole log.
 *
 * @param storage chrome.storage.local, or what stands in for it
 */
export function createDriveLog({ storage, now = Date.now }) {
  let changes = Promise.resolve();
  const serial = (work) => {
    const done = changes.then(work, work);
    changes = done.catch(() => {});
    return done;
  };
  const get = async (key, fallback) => (await storage.get(key))[key] ?? fallback;
  const partsOf = async () => get(INDEX, { first: 0, last: 0 });

  return {
    add: ({ who, where, tool, tabId, site, ok }) => serial(async () => {
      const index = await partsOf();
      let part = await get(PREFIX + index.last, []);
      if (part.length >= PART) {
        index.last += 1;
        part = [];
        while (index.last - index.first >= PARTS) {
          await storage.remove(PREFIX + index.first);
          index.first += 1;
        }
        await storage.set({ [INDEX]: index });
      }
      part.push({ at: now(), who, ...(where === undefined ? {} : { where }), tool, ...(tabId === undefined ? {} : { tabId }), site: site ?? "", ok });
      await storage.set({ [PREFIX + index.last]: part });
    }),
    /** The newest first. */
    read: (limit = 1000) => serial(async () => {
      const index = await partsOf();
      const all = [];
      for (let part = index.last; part >= index.first && all.length < limit; part -= 1) all.push(...(await get(PREFIX + part, [])).reverse());
      return all.slice(0, limit);
    }),
    clear: () => serial(async () => {
      const index = await partsOf();
      for (let part = index.first; part <= index.last; part += 1) await storage.remove(PREFIX + part);
      await storage.set({ [INDEX]: { first: 0, last: 0 } });
    }),
  };
}
