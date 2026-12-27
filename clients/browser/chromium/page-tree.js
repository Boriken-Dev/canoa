// The page as lines of roles and names, for a browser whose extension has no debugger to ask for the accessibility tree. A plain script put
// in the page's isolated world, after page-functions.js. It reads roles from tags and attributes, which is less than the browser knows.
(() => {
  if (globalThis.canoaTree !== undefined) return;
  const refs = new Map();
  const refOf = new WeakMap();
  let next = 1;

  const TAGS = {
    a: "link", button: "button", select: "combobox", textarea: "textbox", summary: "disclosure", option: "option", img: "img", nav: "navigation", main: "main",
    form: "form", table: "table", tr: "row", td: "cell", th: "columnheader", ul: "list", ol: "list", li: "listitem", dialog: "dialog", iframe: "iframe", video: "video",
    h1: "heading", h2: "heading", h3: "heading", h4: "heading", h5: "heading", h6: "heading",
  };
  const INPUTS = { checkbox: "checkbox", radio: "radio", range: "slider", number: "spinbutton", search: "searchbox", button: "button", submit: "button", reset: "button", image: "button" };
  const ACTED_ON = "a[href],button,input,select,textarea,summary,[role=button],[role=link],[role=checkbox],[role=radio],[role=switch],[role=tab],[role=menuitem],[role=option],[role=combobox],[role=textbox],[role=slider],[contenteditable=''],[contenteditable=true],[tabindex]";
  const tidy = (text, max) => String(text ?? "").replace(/\s+/g, " ").trim().slice(0, max);

  function roleOf(element) {
    const said = element.getAttribute("role");
    if (said) return said.split(" ")[0];
    if (element.localName === "input") return element.type === "hidden" ? null : INPUTS[element.type] ?? "textbox";
    if (element.isContentEditable && !element.parentElement?.isContentEditable) return "textbox";
    return Object.hasOwn(TAGS, element.localName) ? TAGS[element.localName] : null;
  }

  /** What a label says, without what the field in it holds. */
  function labelOf(element) {
    const label = element.labels?.[0];
    if (label === undefined) return "";
    if (!label.contains(element)) return label.innerText;
    const copy = label.cloneNode(true);
    for (const field of copy.querySelectorAll("select,textarea,input")) field.remove();
    return copy.textContent;
  }

  function nameOf(element, role) {
    const by = (element.getAttribute("aria-labelledby") ?? "").split(/\s+/).filter(Boolean).map((id) => element.getRootNode().getElementById?.(id)?.textContent ?? "").join(" ");
    const own = ["button", "link", "option", "tab", "menuitem", "heading", "disclosure", "checkbox", "radio", "switch"].includes(role) && element.localName !== "input" ? element.innerText : "";
    return tidy(by || element.getAttribute("aria-label") || labelOf(element) || element.getAttribute("alt") || own || element.getAttribute("placeholder")
      || element.getAttribute("title") || (["submit", "button", "reset"].includes(element.type) ? element.value : ""), 300);
  }

  /** The reference an element is named by; `frame` is the browser's number of this frame. */
  function reference(element, frame) {
    let ref = refOf.get(element);
    if (ref === undefined) {
      ref = `f${frame}e${next++}`;
      refOf.set(element, ref);
      refs.set(ref, new WeakRef(element));
    }
    return ref;
  }

  function lines(frame, from) {
    const said = [];
    const visit = (node, depth, above) => {
      if (node.nodeType === Node.TEXT_NODE) {
        const text = tidy(node.data, 300);
        if (text !== "" && !above.includes(text)) said.push({ depth, text: `- text: ${text}`, acted: false });
        return;
      }
      if (node.nodeType !== Node.ELEMENT_NODE || ["script", "style", "noscript", "template", "head"].includes(node.localName)) return;
      const style = getComputedStyle(node);
      if (style.display === "none" || node.getAttribute("aria-hidden") === "true") return;
      const role = roleOf(node);
      const pointer = style.cursor === "pointer" && (node.parentElement === null || getComputedStyle(node.parentElement).cursor !== "pointer");
      const acted = node.matches(ACTED_ON) || (pointer && node.closest("a[href],button,label") === null);
      let at = depth;
      let inside = above;
      if ((role !== null || acted) && style.visibility !== "hidden") {
        const name = nameOf(node, role);
        const states = [];
        const ticked = globalThis.canoaPage.tickedNow.call(node);
        if (ticked !== null) states.push(ticked.ticked ? "[checked]" : "[not checked]");
        if (node.disabled || node.getAttribute("aria-disabled") === "true") states.push("[disabled]");
        if (node.hasAttribute("aria-expanded")) states.push(node.getAttribute("aria-expanded") === "true" ? "[expanded]" : "[collapsed]");
        if (/^h[1-6]$/.test(node.localName)) states.push(`[level=${node.localName[1]}]`);
        if (node.localName === "a" && node.href) states.push(`→ ${node.href.slice(0, 200)}`);
        // A password is the person's: only that there is one.
        const value = node.localName === "select" ? node.selectedOptions[0]?.label : ["textbox", "searchbox", "spinbutton", "slider"].includes(role) ? (node.type === "password" ? "•".repeat(Math.min(node.value.length, 8)) : node.value) : undefined;
        said.push({
          depth, acted,
          text: [`- ${role ?? "generic"}`, ...(name === "" ? [] : [JSON.stringify(name)]), ...(acted || ["img", "dialog", "table", "iframe"].includes(role) ? [`[ref=${reference(node, frame)}]`] : []), ...states].join(" ")
            + (value ? `: ${tidy(value, 300)}` : ""),
        });
        at += 1;
        inside = name || above;
      }
      if (node.localName === "textarea" || node.localName === "select") return;
      const first = said.length;
      for (const child of (node.shadowRoot ?? node).childNodes) visit(child, at, inside);
      // Something with no name that holds only words is known by them.
      const line = said[first - 1];
      if (at > depth && inside === above && said.length > first && said.slice(first).every((held) => held.text.startsWith("- text: "))) {
        line.text += `: ${tidy(said.splice(first).map((held) => held.text.slice(8)).join(" "), 300)}`;
      }
    };
    visit(from ?? document.body ?? document.documentElement, 0, "");
    return said;
  }

  globalThis.canoaTree = Object.freeze({
    lines,
    /** The element a reference or a selector names, or null. */
    find({ ref, selector }) {
      const element = ref === undefined ? document.querySelector(selector) : refs.get(ref)?.deref();
      return element?.isConnected ? element : null;
    },
  });
})();
