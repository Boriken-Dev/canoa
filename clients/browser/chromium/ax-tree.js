// A page's accessibility tree, as the browser computes it, written as lines an agent reads: `- button "Save" [ref=e12] [disabled]`.
// No chrome.* here, so it can be tested alone.

const ACTED_ON = new Set([
  "button", "link", "textbox", "searchbox", "combobox", "checkbox", "radio", "switch", "slider", "spinbutton", "menuitem", "menuitemcheckbox",
  "menuitemradio", "option", "tab", "treeitem", "listbox", "DisclosureTriangle", "ColorWell", "Date", "DateTime", "InputTime", "PopUpButton",
]);
/** What is named to be looked at or scrolled, and not acted on. */
const NAMED = new Set(["image", "img", "Canvas", "Video", "Audio", "Iframe", "IframePresentational", "dialog", "alertdialog", "table", "grid", "figure", "form", "region", "article", "scrollbar"]);
/** What only holds other things: left out, its contents kept. */
const HOLDS = new Set(["generic", "none", "presentation", "GenericContainer", "Ignored", "Section", "LayoutTable", "LayoutTableRow", "LayoutTableCell", "RootWebArea", "rootWebArea", "LabelText", "paragraph"]);
const LEFT_OUT = new Set(["InlineTextBox", "LineBreak", "ListMarker"]);
const CALLED = { StaticText: "text", image: "img", Iframe: "iframe", IframePresentational: "iframe", Canvas: "canvas", Video: "video", Audio: "audio", DisclosureTriangle: "disclosure", PopUpButton: "combobox" };

const TEXT = "- text: ";

const tidy = (text, max) => {
  const plain = String(text ?? "").replace(/\s+/g, " ").trim();
  return plain.length > max ? `${plain.slice(0, max)}…` : plain;
};

/** The states worth saying, as `[checked]` or `[level=2]`. */
function states(node) {
  const said = [];
  for (const { name, value } of node.properties ?? []) {
    const is = value?.value;
    if (["disabled", "required", "readonly", "multiselectable", "modal", "focused", "busy"].includes(name)) {
      if (is === true) said.push(`[${name}]`);
    } else if (["checked", "pressed"].includes(name)) {
      if (is === "true" || is === true) said.push(`[${name}]`);
      else if (is === "mixed") said.push(`[${name}=mixed]`);
      else said.push(`[not ${name}]`);
    } else if (name === "selected") {
      if (is === true) said.push("[selected]");
    } else if (name === "expanded") {
      said.push(is === true ? "[expanded]" : "[collapsed]");
    } else if (name === "invalid") {
      if (is !== undefined && is !== "false" && is !== false) said.push("[invalid]");
    } else if (name === "level") {
      said.push(`[level=${is}]`);
    }
  }
  return said;
}

const property = (node, name) => node.properties?.find((entry) => entry.name === name)?.value?.value;

/**
 * The lines of one tree.
 *
 * @param nodes Accessibility.AXNode[], the root first
 * @param refOf (backendNodeId) => the reference an agent names the node by
 * @param clickable the backend node ids of elements only the pointer's shape says can be clicked
 * @param framed (backendNodeId) => the lines of the page in that frame, or undefined
 * @param from the backend node id to begin at, for a part of the page
 * @returns [{ depth, text, acted }]
 */
export function linesOf(nodes, { refOf, clickable = new Set(), framed = () => undefined, from }) {
  const byId = new Map(nodes.map((node) => [node.nodeId, node]));
  const lines = [];
  const visit = (node, depth, above) => {
    if (node === undefined) return;
    const children = (at, inside) => {
      for (const id of node.childIds ?? []) visit(byId.get(id), at, inside);
    };
    const role = node.role?.value ?? "generic";
    if (LEFT_OUT.has(role)) return;
    const click = clickable.has(node.backendDOMNodeId);
    const focusable = property(node, "focusable") === true;
    if (node.ignored && !click) {
      children(depth, above);
      return;
    }
    const name = tidy(node.name?.value, 300);
    if (role === "StaticText") {
      // The words a named element is called by are not said twice.
      if (name !== "" && !above.includes(name)) lines.push({ depth, text: TEXT + name, acted: false });
      return;
    }
    const acted = ACTED_ON.has(role) || click || (focusable && role !== "RootWebArea" && role !== "Iframe");
    const holds = HOLDS.has(role) || node.ignored;
    if (holds && !acted) {
      children(depth, above);
      return;
    }
    const url = role === "link" ? property(node, "url") : undefined;
    const value = node.value?.value;
    const said = [
      `- ${node.ignored ? "generic" : CALLED[role] ?? role}`,
      ...(name === "" ? [] : [JSON.stringify(name)]),
      ...((acted || NAMED.has(role)) && node.backendDOMNodeId !== undefined ? [`[ref=${refOf(node.backendDOMNodeId)}]`] : []),
      ...(click && holds ? ["[clickable]"] : []),
      ...states(node),
      ...(typeof url === "string" ? [`→ ${tidy(url, 200)}`] : []),
    ].join(" ");
    lines.push({ depth, text: value === undefined || value === "" || tidy(value, 300) === name ? said : `${said}: ${tidy(value, 300)}`, acted });
    const inner = framed(node.backendDOMNodeId);
    if (inner !== undefined) {
      for (const line of inner) lines.push({ ...line, depth: line.depth + depth + 1 });
      return;
    }
    // A field's own text is its value.
    if (["textbox", "searchbox"].includes(role) && value !== undefined && value !== "") return;
    const at = lines.length;
    children(depth + 1, name === "" ? above : name);
    // Something with no name that holds only words is known by them.
    if (holds && name === "" && lines.length > at && lines.slice(at).every((line) => line.text.startsWith(TEXT))) {
      const words = lines.splice(at).map((line) => line.text.slice(TEXT.length)).join(" ");
      lines[at - 1].text += `: ${tidy(words, 300)}`;
    }
  };
  const start = from === undefined ? nodes[0] : nodes.find((node) => node.backendDOMNodeId === from);
  visit(start, 0, "");
  return lines;
}

/** Only the lines that hold `find`, with what each is in. */
export function holding(lines, find) {
  const wanted = find.toLowerCase();
  const kept = new Set();
  const above = [];
  for (const [index, line] of lines.entries()) {
    above.length = Math.min(above.length, line.depth);
    above[line.depth] = index;
    if (line.text.toLowerCase().includes(wanted)) for (const held of above) if (held !== undefined) kept.add(held);
  }
  return lines.filter((_, index) => kept.has(index));
}

/** The text from `offset` on, at most `max` characters of it, saying what was left out. */
export function bounded(text, { max = 30_000, offset = 0 } = {}, more = "") {
  const rest = text.slice(offset);
  if (rest.length <= max) return offset === 0 ? rest : `(from character ${offset})\n${rest}`;
  // At a line's end where there is one near.
  const line = rest.lastIndexOf("\n", max);
  const end = line > max * 0.8 ? line : max;
  return `${offset === 0 ? "" : `(from character ${offset})\n`}${rest.slice(0, end)}\n… cut: ${rest.length - end} of ${text.length} characters are not shown. Go on with offset ${offset + end}${more}.`;
}

export const write = (lines) => lines.map(({ depth, text }) => `${"  ".repeat(depth)}${text}`).join("\n");
