// What runs inside a page for a machine that drives this browser. A plain script, not a module: the debugger sends a function as its
// source, and without a debugger the whole file is put in the page's isolated world. A function can name nothing outside of itself. Those
// written with `this` are called on an element.
(() => {
  /** The element an element stands for: a text's parent, a label's field. */
  function standsFor() {
    const element = this.nodeType === 1 ? this : this.parentElement;
    return element?.localName === "label" && element.control ? element.control : element;
  }

  /** Where to click an element, in its own frame's view, or why it cannot be clicked now. */
  function clickPoint(force) {
    if (!this.isConnected) return { why: "it is no longer on the page" };
    const style = getComputedStyle(this);
    let boxes = [...this.getClientRects()].filter((box) => box.width > 0 && box.height > 0);
    if (boxes.length === 0) {
      // An element with no box of its own is where its contents are.
      const range = document.createRange();
      range.selectNodeContents(this);
      boxes = [...range.getClientRects()].filter((box) => box.width > 0 && box.height > 0);
    }
    if (boxes.length === 0 || style.visibility === "hidden") return { why: "it is not visible" };
    if (!force && (this.matches(":disabled") || this.closest("[aria-disabled=true]") !== null)) return { why: "it is disabled" };
    const first = this.getClientRects()[0] ?? boxes[0];
    const origin = { left: first.left, top: first.top };
    const root = this.getRootNode();
    const describe = (element) => {
      const name = (element.getAttribute("aria-label") || element.innerText || "").trim().replace(/\s+/g, " ").slice(0, 60);
      return `<${element.localName}${element.id ? ` id="${element.id}"` : ""}${typeof element.className === "string" && element.className ? ` class="${element.className.slice(0, 60)}"` : ""}>${name ? ` "${name}"` : ""}`;
    };
    let covered;
    for (const box of boxes.slice(0, 5)) {
      const left = Math.max(box.left, 0);
      const top = Math.max(box.top, 0);
      const right = Math.min(box.right, innerWidth);
      const bottom = Math.min(box.bottom, innerHeight);
      if (right <= left || bottom <= top) continue;
      for (const [across, down] of [[0.5, 0.5], [0.25, 0.5], [0.75, 0.5], [0.5, 0.25], [0.5, 0.75]]) {
        const x = left + (right - left) * across;
        const y = top + (bottom - top) * down;
        if (force) return { x, y, origin };
        const hit = root.elementFromPoint(x, y);
        if (hit === null) continue;
        for (let at = hit; at !== null && at !== undefined; at = at.parentNode ?? at.host) if (at === this) return { x, y, origin };
        if (hit.closest("label")?.control === this || (style.pointerEvents === "none" && hit.contains(this))) return { x, y, origin };
        covered ??= describe(hit);
      }
    }
    return covered === undefined ? { why: "it is outside of the view" } : { why: `it is covered by ${covered}` };
  }

  /** The element's box in its own frame's view. */
  function boxOf() {
    const box = this.getBoundingClientRect();
    const first = this.getClientRects()[0] ?? box;
    return { x: box.left, y: box.top, width: box.width, height: box.height, origin: { left: first.left, top: first.top } };
  }

  /** What an element is called in an answer. */
  function nameOf() {
    const name = (this.getAttribute("aria-label") || this.labels?.[0]?.innerText || this.getAttribute("placeholder") || (this.localName === "input" ? "" : this.innerText) || this.getAttribute("name") || "")
      .trim().replace(/\s+/g, " ").slice(0, 80);
    return `${this.getAttribute("role") ?? this.localName}${name ? ` "${name}"` : ""}`;
  }

  /** Puts the focus in an element, its caret behind what is there. */
  function focusEnd() {
    this.focus();
    if (typeof this.value === "string" && this.setSelectionRange) {
      try {
        this.setSelectionRange(this.value.length, this.value.length);
      } catch {
        // A field such as a number has no caret to place.
      }
    } else if (this.isContentEditable) {
      getSelection().selectAllChildren(this);
      getSelection().collapseToEnd();
    }
    return document.activeElement !== null && document.activeElement !== document.body;
  }

  /** Makes a field ready to have its contents replaced: "typed" when typing does it now, "done" when it is done, or why not. */
  function readyToFill(text) {
    const kind = this.localName === "input" ? this.type : this.localName;
    if (["checkbox", "radio"].includes(kind)) return { why: "it is a box to tick: use browser_check" };
    if (kind === "file") return { why: "it takes files: use browser_upload" };
    if (kind === "select") return { why: "it is a list of options: use browser_select" };
    if (this.disabled || this.readOnly) return { why: this.disabled ? "it is disabled" : "it cannot be written in" };
    if (["date", "time", "datetime-local", "month", "week", "color", "range"].includes(kind)) {
      this.focus();
      // Past what a framework put on the element itself, so that it hears of the change as it does of a person's.
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set.call(this, text);
      if (this.value !== text) return { why: `a ${kind} field does not take "${text.slice(0, 40)}"` };
      this.dispatchEvent(new Event("input", { bubbles: true, composed: true }));
      this.dispatchEvent(new Event("change", { bubbles: true }));
      return { how: "done" };
    }
    if (kind === "input" || kind === "textarea" || this.localName === "input") {
      this.focus();
      this.select();
      return { how: "typed", empty: this.value === "" };
    }
    if (this.isContentEditable) {
      this.focus();
      getSelection().selectAllChildren(this);
      return { how: "typed", empty: this.textContent === "" };
    }
    return { why: "it is not a field" };
  }

  /** Chooses options of a list by label or value. */
  function chooseOptions(wanted) {
    if (this.localName !== "select") return { why: "it is not a list of options: click it, then the option" };
    if (this.disabled) return { why: "it is disabled" };
    const options = [...this.options];
    const label = (option) => (option.label || option.text).trim().replace(/\s+/g, " ");
    const chosen = [];
    for (const want of wanted) {
      const found = options.find((option) => option.value === want) ?? options.find((option) => label(option) === want.trim().replace(/\s+/g, " "));
      if (found === undefined) return { why: `it has no option "${want}"; it has ${options.slice(0, 50).map((option) => `"${label(option)}"`).join(", ")}${options.length > 50 ? ` and ${options.length - 50} more` : ""}` };
      if (found.disabled) return { why: `its option "${want}" is disabled` };
      chosen.push(found);
    }
    if (!this.multiple && chosen.length !== 1) return { why: "it takes one option" };
    this.focus();
    for (const option of options) option.selected = chosen.includes(option);
    this.dispatchEvent(new Event("input", { bubbles: true, composed: true }));
    this.dispatchEvent(new Event("change", { bubbles: true }));
    return { chosen: chosen.map(label) };
  }

  /** Whether a box, a radio button or a switch is ticked; null for what is none of them. */
  function tickedNow() {
    if (this.localName === "input" && ["checkbox", "radio"].includes(this.type)) return { ticked: this.checked, radio: this.type === "radio", disabled: this.disabled };
    const said = this.getAttribute("aria-checked");
    if (said !== null || ["checkbox", "radio", "switch", "menuitemcheckbox", "menuitemradio"].includes(this.getAttribute("role"))) {
      return { ticked: said === "true", radio: /radio/.test(this.getAttribute("role") ?? ""), disabled: this.getAttribute("aria-disabled") === "true" };
    }
    return null;
  }

  /** A click with no pointer, for a box the page draws itself and hides. */
  function plainClick() {
    this.click();
  }

  /** What a file field took, each file read from to show that it can be. */
  async function takenFiles() {
    return Promise.all([...this.files].map(async (file) => ({
      name: file.name,
      size: file.size,
      readable: await file.slice(0, 1).arrayBuffer().then(() => true, () => false),
    })));
  }

  function isFileField() {
    return this.localName === "input" && this.type === "file";
  }

  /** Elements a page made to be clicked with nothing that says so but the pointer's shape. */
  function pointed() {
    const found = [];
    const seen = document.createTreeWalker(document.body ?? document.documentElement, NodeFilter.SHOW_ELEMENT);
    const native = "a[href],button,input,select,textarea,summary,option,label,[role=button],[role=link],[role=menuitem],[role=tab],[role=option],[role=checkbox]";
    for (let looked = 0; looked < 20000 && found.length < 150 && seen.nextNode(); looked += 1) {
      const element = seen.currentNode;
      if (getComputedStyle(element).cursor !== "pointer" || element.closest(native) !== null) continue;
      if (element.parentElement !== null && getComputedStyle(element.parentElement).cursor === "pointer") continue;
      if (element.getClientRects().length > 0) found.push(element);
    }
    return found;
  }

  /** A value as text, for one that is no plain value. */
  function asText() {
    if (this instanceof Node) return this.outerHTML ?? this.textContent;
    const plain = (_, value) => {
      if (typeof value === "bigint") return `${value}n`;
      if (value instanceof Map) return Object.fromEntries(value);
      if (value instanceof Set) return [...value];
      if (value instanceof Error) return String(value);
      if (value instanceof Node) return `<${value.nodeName.toLowerCase()}>`;
      return value;
    };
    try {
      return JSON.stringify(this, plain, 1) ?? String(this);
    } catch {
      return String(this);
    }
  }

  /** The page's text and address. */
  function textAndAddress() {
    return { url: location.href, title: document.title, text: document.body?.innerText ?? document.documentElement?.textContent ?? "" };
  }

  /** Which of these a frame has now. */
  function present({ text, textGone, selector, selectorGone }) {
    const shown = (wanted) => [...document.querySelectorAll(wanted)].some((element) => element.getClientRects().length > 0 && getComputedStyle(element).visibility !== "hidden");
    const words = text === undefined && textGone === undefined ? "" : (document.body?.innerText ?? "");
    return {
      text: text !== undefined && words.includes(text),
      textGone: textGone !== undefined && words.includes(textGone),
      selector: selector !== undefined && shown(selector),
      selectorGone: selectorGone !== undefined && shown(selectorGone),
    };
  }

  globalThis.canoaPage = Object.freeze({
    standsFor, clickPoint, boxOf, nameOf, focusEnd, readyToFill, chooseOptions, tickedNow, plainClick, takenFiles, isFileField, pointed, asText, textAndAddress, present,
  });
})();
