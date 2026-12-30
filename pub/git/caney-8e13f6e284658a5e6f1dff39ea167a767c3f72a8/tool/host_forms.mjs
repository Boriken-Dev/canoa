// Writes lib/src/shell/host_forms.dart: what of a host name a browser changes before it goes there (UTS 46),
// from the Unicode data of the Node that runs it. Run after Node learns a new Unicode: `node tool/host_forms.mjs`.

import { writeFileSync } from 'node:fs';

const changes = /\p{Changes_When_NFKC_Casefolded}/u;
// Never in a name: controls, formats, private use, halves of a pair, spaces, what draws nothing. What no version
// of Unicode has assigned is left to the browser: what is opened is in ASCII, which it takes as it is or refuses.
const never = /[\p{Cc}\p{Cf}\p{Co}\p{Cs}\p{Z}\p{Default_Ignorable_Code_Point}\p{Noncharacter_Code_Point}\ufffc\ufffd]/u;
// Changed by the case folding, and kept by a browser.
const kept = new Set([0xdf, 0x3c2]);

/** Whether all a browser does to `c` is to make it its small letter. */
function capital(c) {
  const small = c.toLowerCase();
  return c !== small && [...small].length === 1 && c.normalize('NFKC') === c && !changes.test(small);
}

const refused = [];
const capitals = [];
const composed = [];
const marks = [];
for (let cp = 0x80; cp <= 0x10ffff; cp++) {
  const c = String.fromCodePoint(cp);
  if (never.test(c)) refused.push(cp);
  else if (changes.test(c) && !kept.has(cp)) (capital(c) ? capitals : refused).push(cp);

  const parts = [...c.normalize('NFD')];
  // Hangul syllables are composed by their numbers, not by a table.
  if (parts.length > 1 && c.normalize('NFC') === c && !(cp >= 0xac00 && cp <= 0xd7a3)) {
    for (let i = 1; i < parts.length; i++) {
      const rest = [...parts.slice(0, i), ...parts.slice(i + 1)].join('').normalize('NFC');
      if ([...rest].length !== 1 || (rest + parts[i]).normalize('NFC') !== c) continue;
      const pair = [rest.codePointAt(0), parts[i].codePointAt(0)];
      if (!composed.some(([a, b]) => a === pair[0] && b === pair[1])) composed.push(pair);
    }
  }
}

// The combining classes, which no API gives: two marks are put in their classes' order by NFD.
const after = (x, y) => `a${x}${y}`.normalize('NFD') !== `a${x}${y}`;
for (let cp = 0x300; cp <= 0x10ffff; cp++) {
  const c = String.fromCodePoint(cp);
  if (!/\p{M}/u.test(c) || c.normalize('NFD') !== c) continue;
  // Above the lowest class there is, or under the highest.
  if (after(c, '\u0334') || after('\u0345', c)) marks.push(c);
}
const classes = [];
for (const mark of marks) {
  let at = 0;
  while (at < classes.length && after(mark, classes[at])) at++;
  if (at === classes.length || !after(classes[at], mark)) classes.splice(at, 0, mark);
}
const rank = (c) => 1 + classes.findIndex((other) => !after(c, other) && !after(other, c));

const hex = (n) => n.toString(16).toUpperCase().padStart(4, '0');
function ranges(points) {
  const out = [];
  for (const cp of points) {
    const last = out[out.length - 1];
    if (last && cp === last[1] + 1) last[1] = cp;
    else out.push([cp, cp]);
  }
  return out;
}
const ranked = [];
for (const mark of marks) {
  const cp = mark.codePointAt(0);
  const r = rank(mark);
  const last = ranked[ranked.length - 1];
  if (last && cp === last[1] + 1 && r === last[2]) last[1] = cp;
  else ranked.push([cp, cp, r]);
}

/** A table as one string in lines of its own, which `dart format` leaves as they are. */
function table(name, says, words) {
  const lines = [''];
  for (const word of words) {
    if (lines[lines.length - 1].length + word.length > 72) lines.push('');
    lines[lines.length - 1] += `${word} `;
  }
  lines[lines.length - 1] = lines[lines.length - 1].trimEnd();
  return `${says}\nconst ${name} =\n${lines.map((line) => `    '${line}'`).join('\n')};\n`;
}
const spans = (points) => ranges(points).map(([first, last]) => `${hex(first)}-${hex(last)}`);

const out = [
  `// Written by tool/host_forms.mjs from Unicode ${process.versions.unicode}: do not edit.\n`,
  table('refusedRanges', '/// First and last: a browser drops these from a name, maps them to other letters or refuses them.', spans(refused)),
  table('capitalRanges', '/// First and last: capitals a browser makes small, and does nothing else to.', spans(capitals)),
  table('composedPairs', '/// A letter and what follows it, which a browser makes one.', composed.map(([a, b]) => `${hex(a)}+${hex(b)}`)),
  table('classRanges', "/// First, last and the rank of the combining class of marks: a browser puts them in their classes' order.",
    ranked.map(([first, last, r]) => `${hex(first)}-${hex(last)}:${hex(r)}`)),
].join('\n');
writeFileSync(new URL('../lib/src/shell/host_forms.dart', import.meta.url), out, 'utf8');
console.log(`${refused.length} refused, ${capitals.length} capitals, ${composed.length} pairs, ${marks.length} marks`);
