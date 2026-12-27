// An unpacked extension that loads itself again when its folder holds another build. A build is `build.json`: its id and each file's
// digest. The running code knows its own id from build-id.js, so what the browser kept of an older build is told apart too.
import { fromPermissionsPage } from "./acp-standing.js";
import { BUILD } from "./build-id.js";

const DIGEST = /^[0-9a-f]{64}$/;
const ID = /^[0-9a-f]{32}$/;
const ALARM = "canoa-self-update";
const ASKED = "canoa_self_update";
const ALARM_MINUTES = 1;

const hex = (bytes) => [...new Uint8Array(bytes)].map((byte) => byte.toString(16).padStart(2, "0")).join("");

/**
 * @param build     the id the running code was packaged with; null in a checkout, which never reloads itself
 * @param read      (name) => the bytes of a file in the extension's folder now, or a throw
 * @param busy      () => why it should wait ("" when nothing holds it): an agent at work, a page of the extension open
 * @param asked     { get, set }: the build it last loaded itself again for, kept over the reload
 * @param reload    () => loads the extension again
 */
export function createSelfUpdate({ build, read, busy, asked, reload }) {
  let looking = null;

  async function found() {
    let stamp;
    try {
      stamp = JSON.parse(new TextDecoder().decode(await read("build.json")));
    } catch {
      return null;
    }
    return ID.test(stamp?.build ?? "") && stamp.build !== build && stamp.files !== null && typeof stamp.files === "object" ? stamp : null;
  }

  /** Whether every file is the one the build names: a copy under way is not loaded. */
  async function whole({ files }) {
    const names = Object.keys(files);
    if (!names.includes("manifest.json")) return false;
    for (const name of names) {
      if (!DIGEST.test(files[name])) return false;
      try {
        if (hex(await crypto.subtle.digest("SHA-256", await read(name))) !== files[name]) return false;
      } catch {
        return false;
      }
    }
    return true;
  }

  async function look(now) {
    if (build === null) return "checkout";
    const stamp = await found();
    if (stamp === null) return "current";
    // Loaded again for it once and still not running it: the browser kept the old code, and trying again would not end.
    if (!now && (await asked.get()) === stamp.build) return "tried";
    if (!now && (await busy()) !== "") return "waiting";
    if (!(await whole(stamp))) return "copying";
    await asked.set(stamp.build);
    reload();
    return "reloading";
  }

  return {
    /** Looks once, and reloads when there is a whole new build and nothing holds it; `now` is the person asking, whatever is open. */
    look({ now = false } = {}) {
      looking ??= look(now).finally(() => { looking = null; });
      return looking;
    },
    /** Whether the folder holds another build than the one that runs. */
    async waiting() {
      return build !== null && (await found()) !== null;
    },
  };
}

/** The same on Chrome's APIs: looked at each minute, and from the extension's own page. `busy` says whether an agent is at work. */
export function installSelfUpdate({ busy }) {
  if (BUILD === null) {
    chrome.alarms.clear(ALARM).catch(() => {});
    return;
  }
  const update = createSelfUpdate({
    build: BUILD,
    read: async (name) => {
      const answer = await fetch(chrome.runtime.getURL(name), { cache: "no-store" });
      if (!answer.ok) throw new Error(`${name} is not there`);
      return answer.arrayBuffer();
    },
    busy: async () => {
      if (busy()) return "an agent is at work";
      const open = await chrome.runtime.getContexts({ contextTypes: ["TAB", "SIDE_PANEL", "POPUP"] });
      return open.length > 0 ? "a page of the extension is open" : "";
    },
    asked: {
      get: async () => (await chrome.storage.local.get(ASKED))[ASKED],
      set: (build) => chrome.storage.local.set({ [ASKED]: build }),
    },
    reload: () => chrome.runtime.reload(),
  });
  chrome.alarms.onAlarm.addListener((alarm) => {
    if (alarm.name === ALARM) update.look().catch(() => {});
  });
  chrome.alarms.get(ALARM).then((held) => held ?? chrome.alarms.create(ALARM, { periodInMinutes: ALARM_MINUTES })).catch(() => {});
  update.look().catch(() => {});
  chrome.runtime.onMessage.addListener((message, sender, reply) => {
    if ((message?.type !== "canoa.update.get" && message?.type !== "canoa.update.now") || !fromPermissionsPage(sender, chrome.runtime)) return false;
    const answer = message.type === "canoa.update.now" ? update.look({ now: true }) : update.waiting();
    answer.then((state) => reply({ build: BUILD, state }), (error) => reply({ error: String(error?.message ?? error) }));
    return true;
  });
}
