// Addresses as agents that drive this browser give them, and where such an agent may be. No chrome.* here, so it can be tested alone.

/** An address as a person types one: `example.com` is `https://example.com/`. Throws for what is none. */
export function addressOf(text) {
  const typed = text.trim();
  // "localhost:8080" names a port, not a scheme.
  const whole = /^[a-z][a-z0-9+.-]*:/i.test(typed) && !/^[^/:]+:\d+(\/|$)/.test(typed);
  try {
    return new URL(whole ? typed : `${/^(localhost|127\.|\[::1\]|0\.0\.0\.0)/.test(typed) ? "http" : "https"}://${typed}`).href;
  } catch {
    throw new Error(`"${typed.slice(0, 200)}" is no address`);
  }
}

/**
 * Whether an agent may be on a page at this address: every site, and none of the browser's own pages or an extension's, where the choices
 * about agents are made. Files are the computer's, not a site's: only for an agent that runs on it.
 */
export function mayBeAt(url, { local = true } = {}) {
  let parsed;
  try {
    parsed = new URL(url);
  } catch {
    return url === "";
  }
  if (parsed.protocol === "about:") return ["blank", "srcdoc"].includes(parsed.pathname);
  if (parsed.protocol === "file:") return local;
  // A blob belongs to the page that made it, an extension's included.
  if (parsed.protocol === "blob:") return /^(https?:|null)/.test(parsed.pathname);
  return ["http:", "https:", "data:", "chrome-error:"].includes(parsed.protocol);
}

/** A page that is only there until someone types an address. */
export const isNewTabPage = (url) => /^[a-z]+:\/\/(newtab|new-tab-page|new-tab-page-third-party|startpage|startpageshared)(\/|$)/.test(url) && !/^https?:/.test(url);

/** Only the site of an address: a path or a query can say what a person reads. */
export function siteOf(url) {
  try {
    const { protocol, origin } = new URL(url);
    return /^https?:$/.test(protocol) ? origin : protocol;
  } catch {
    return "";
  }
}
