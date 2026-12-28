// The panel's standing link to the control channel of Canoa on this computer, held while the panel listens, so that what the host
// says moved reaches it. No chrome.* here, so it can be tested alone; the worker hands in `dial`, which opens a proven link.

/** The name of the port a page of the extension opens for it. */
export const WATCH_PORT = "canoa.host.watch";

// The only pushes passed on: what a panel shows. The notices of the desktop, which a subscriber is also sent, are not its to show.
const GIVEN = new Set(["asks/changed"]);
const ANSWER_MS = 30_000;

/**
 * Serves one port of the panel's: once the panel says its language, subscribes on a link of its own and answers
 * `{subscribed: true}`, or `{error: {code, message}}` with the host's refusal; then passes on `{push}` for each thing the host says
 * moved, until either end goes.
 *
 * @param port a runtime port of the extension's own page
 * @param dial opens a proven link to `@control`
 */
export function serveWatch(port, { dial, answerMs = ANSWER_MS }) {
  let link;
  let gone = false;
  let asked = false;
  port.onDisconnect.addListener(() => {
    gone = true;
    link?.close();
  });
  const tell = (message) => {
    if (!gone) port.postMessage(message);
  };
  port.onMessage.addListener(async (message) => {
    if (asked) return;
    asked = true;
    const language = typeof message?.language === "string" ? message.language : "";
    try {
      link = await dial();
      if (gone) return link.close();
      let answered;
      let failed;
      const answer = new Promise((resolve, reject) => {
        answered = resolve;
        failed = reject;
      });
      const timer = setTimeout(() => failed(new Error("Canoa did not answer in time")), answerMs);
      link.onMessage((text) => {
        const said = JSON.parse(text);
        if (said.id === 1) answered(said);
        else if (GIVEN.has(said.method)) tell({ push: said });
      });
      // A link that ends takes the port with it, so the panel makes both again.
      link.onClose(() => {
        failed(new Error("the link to Canoa ended"));
        if (!gone) {
          gone = true;
          port.disconnect();
        }
      });
      try {
        await link.send(JSON.stringify({ jsonrpc: "2.0", id: 1, method: "notify/subscribe", params: language ? { language } : {} }));
        const said = await answer;
        if (said.error) {
          tell({ error: { code: said.error.code, message: String(said.error.message ?? "refused") } });
          link.close();
          return;
        }
        tell({ subscribed: true });
      } finally {
        clearTimeout(timer);
      }
    } catch (error) {
      tell({ error: { code: -32000, message: String(error?.message ?? error) } });
      link?.close();
    }
  });
}

/**
 * What the extension's page says where this browser's key, holding `grants`, is not given the asks: that the panel's list is off,
 * and what to set in Canoa. Empty where it is on, or the grants are not known. `control` replaces its default, so the line names
 * every grant it is to hold.
 */
export function asksOffLine(grants) {
  if (!Array.isArray(grants) || grants.includes("services.setup")) return "";
  const control = [...grants, "services.setup"].join(", ");
  return `The side panel's "For you" list is off for this browser. To turn it on in Canoa, open Settings, Advanced, [host.native], set control to ${control}, and restart Canoa.`;
}
