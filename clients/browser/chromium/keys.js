// Keys as a program names them ("Control+Shift+K", "Enter") and as the browser's input takes them: a US keyboard. No chrome.* here.

const table = (entries) => Object.assign(Object.create(null), entries);

const NAMED = table({
  Enter: ["Enter", 13, "\r"], Tab: ["Tab", 9], Backspace: ["Backspace", 8], Delete: ["Delete", 46], Escape: ["Escape", 27], Insert: ["Insert", 45],
  ArrowLeft: ["ArrowLeft", 37], ArrowUp: ["ArrowUp", 38], ArrowRight: ["ArrowRight", 39], ArrowDown: ["ArrowDown", 40],
  Home: ["Home", 36], End: ["End", 35], PageUp: ["PageUp", 33], PageDown: ["PageDown", 34], CapsLock: ["CapsLock", 20], ContextMenu: ["ContextMenu", 93],
});
for (let n = 1; n <= 12; n += 1) NAMED[`F${n}`] = [`F${n}`, 111 + n];

const SAME = table({
  ctrl: "Control", control: "Control", cmd: "Meta", command: "Meta", meta: "Meta", win: "Meta", super: "Meta", alt: "Alt", option: "Alt", shift: "Shift",
  return: "Enter", esc: "Escape", del: "Delete", up: "ArrowUp", down: "ArrowDown", left: "ArrowLeft", right: "ArrowRight", space: " ", spacebar: " ",
  pgup: "PageUp", pgdn: "PageDown", plus: "+",
});
for (const name of Object.keys(NAMED)) SAME[name.toLowerCase()] = name;

export const MODIFIERS = table({ Alt: 1, Control: 2, Meta: 4, Shift: 8 });
const MODIFIER_KEYS = { Alt: ["AltLeft", 18], Control: ["ControlLeft", 17], Meta: ["MetaLeft", 91], Shift: ["ShiftLeft", 16] };

/** Each key of a US keyboard that writes something but no letter: what it writes, with Shift, its code and its number. */
const WRITES = [
  ["`", "~", "Backquote", 192], ["-", "_", "Minus", 189], ["=", "+", "Equal", 187], ["[", "{", "BracketLeft", 219], ["]", "}", "BracketRight", 221],
  ["\\", "|", "Backslash", 220], [";", ":", "Semicolon", 186], ["'", "\"", "Quote", 222], [",", "<", "Comma", 188], [".", ">", "Period", 190], ["/", "?", "Slash", 191],
  [" ", " ", "Space", 32],
  ...[..."1234567890"].map((digit, index) => [digit, "!@#$%^&*()"[index], `Digit${digit}`, digit.charCodeAt(0)]),
];

/** The key that writes `character` or is called that, or null for a character no key writes. */
export function keyOf(character) {
  if (NAMED[character] !== undefined) {
    const [code, number, text] = NAMED[character];
    return { key: character, code, number, text, shift: false };
  }
  if (/^[a-z]$/i.test(character)) {
    const upper = character.toUpperCase();
    return { key: character, code: `Key${upper}`, number: upper.charCodeAt(0), text: character, shift: character === upper };
  }
  const row = WRITES.find(([plain, shifted]) => plain === character || shifted === character);
  if (row === undefined) return null;
  return { key: character, code: row[2], number: row[3], text: character, shift: row[0] !== character };
}

/** "Control+Shift+K Enter" as chords: the modifiers held and the key. Throws for a name no key has. */
export function parseKeys(keys) {
  const chords = keys.trim() === "" ? [] : keys.trim().split(/\s+/);
  if (chords.length === 0) throw new Error("Name a key, such as Enter or Control+A");
  return chords.map((chord) => {
    // The plus key itself: "+" alone, or behind modifiers as in "Control++".
    const parts = chord === "+" ? ["+"] : chord.endsWith("++") ? [...chord.slice(0, -2).split("+"), "+"] : chord.split("+");
    const names = parts.map((part) => SAME[part.toLowerCase()] ?? part);
    const held = names.slice(0, -1);
    const last = names.at(-1);
    for (const name of held) if (MODIFIERS[name] === undefined) throw new Error(`"${name}" is no modifier: Alt, Control, Meta and Shift are`);
    if (MODIFIERS[last] !== undefined) return { modifiers: held, key: { key: last, code: MODIFIER_KEYS[last][0], number: MODIFIER_KEYS[last][1], shift: false } };
    // With modifiers a letter is the key, however it was written.
    const key = keyOf(held.length > 0 && /^[A-Z]$/i.test(last) ? (held.includes("Shift") ? last.toUpperCase() : last.toLowerCase()) : last);
    if (key === null) throw new Error(`"${last}" is no key this knows`);
    if (key.shift && !held.includes("Shift")) held.push("Shift");
    return { modifiers: held, key };
  });
}

export const maskOf = (modifiers) => modifiers.reduce((mask, name) => mask | MODIFIERS[name], 0);

/** What an Apple computer does for these in a field: there the system, not the page, reads the chord. */
const APPLE = { a: "selectAll", c: "copy", x: "cut", v: "paste", z: "undo" };

/** The input events of one chord, in order. */
export function keyEvents({ modifiers, key }, apple = false) {
  const events = [];
  let mask = 0;
  const press = (type, { key: name, code, number, text }, extra = {}) => events.push({
    type, key: name, code, windowsVirtualKeyCode: number, nativeVirtualKeyCode: number, modifiers: mask, ...(text === undefined ? {} : { text, unmodifiedText: text }), ...extra,
  });
  for (const name of modifiers) {
    mask |= MODIFIERS[name];
    press("rawKeyDown", { key: name, code: MODIFIER_KEYS[name][0], number: MODIFIER_KEYS[name][1] });
  }
  const writes = key.text !== undefined && !modifiers.some((name) => name !== "Shift");
  const command = apple && modifiers.includes("Meta") ? APPLE[key.key.toLowerCase()] : undefined;
  press(writes ? "keyDown" : "rawKeyDown", { ...key, text: writes ? key.text : undefined }, command === undefined ? {} : { commands: [command] });
  press("keyUp", { ...key, text: undefined });
  for (const name of [...modifiers].reverse()) {
    mask &= ~MODIFIERS[name];
    press("keyUp", { key: name, code: MODIFIER_KEYS[name][0], number: MODIFIER_KEYS[name][1] });
  }
  return events;
}
