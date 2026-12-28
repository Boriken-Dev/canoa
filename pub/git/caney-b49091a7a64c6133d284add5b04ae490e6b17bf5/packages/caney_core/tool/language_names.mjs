// Writes lib/src/language_table.dart from the CLDR data in Node's ICU: node tool/language_names.mjs
// Then: dart format lib/src/language_table.dart
import { writeFileSync } from 'node:fs';

const iso6391 = (
  'aa ab ae af ak am an ar as av ay az ba be bg bh bi bm bn bo br bs ca ce ch co cr cs cu cv cy da de dv dz ee el en ' +
  'eo es et eu fa ff fi fj fo fr fy ga gd gl gn gu gv ha he hi ho hr ht hu hy hz ia id ie ig ii ik io is it iu ja jv ' +
  'ka kg ki kj kk kl km kn ko kr ks ku kv kw ky la lb lg li ln lo lt lu lv mg mh mi mk ml mn mr ms mt my na nb nd ne ' +
  'ng nl nn no nr nv ny oc oj om or os pa pi pl ps pt qu rm rn ro ru rw sa sc sd se sg si sk sl sm sn so sq sr ss st ' +
  'su sv sw ta te tg th ti tk tl tn to tr ts tt tw ty ug uk ur uz ve vi vo wa wo xh yi yo za zh zu'
).split(' ');
// ISO 639-2 and 639-3 codes with no two-letter one, as films and sound tracks carry them.
const more = 'ase ast arz brx ceb chr ckb doi dsb fil gsw haw hmn hsb kab kok mai mni mul nds sat sgn und yue zxx'.split(' ');
const variants = (
  'de-AT de-CH en-AU en-CA en-GB en-US es-419 es-ES es-MX fa-AF fr-CA fr-CH nl-BE pt-BR pt-PT sr-Latn sw-CD ' +
  'zh-Hans zh-Hant'
).split(' ');

const display = (language) => new Intl.DisplayNames([language], { type: 'language', fallback: 'none' });
const english = display('en');
const spanish = display('es');

// What has no name in ICU's data, or one of another language's: written by hand, from CLDR's names and ISO 639.
const byHand = {
  arz: ['Egyptian Arabic', 'árabe egipcio', ''],
  ase: ['American Sign Language', 'lengua de señas americana', ''],
  sgn: ['Sign language', 'lengua de señas', ''],
  und: ['Unknown language', 'idioma desconocido', ''],
  bh: ['Bihari', 'bihari', ''],
  no: ['Norwegian', 'noruego', 'Norsk'],
  tl: ['Tagalog', 'tagalo', 'Tagalog'],
  tw: ['Twi', 'twi', 'Twi'],
};

// A list of languages starts each name with a capital where its script has them.
const titled = (name, code) =>
  /^[\p{Script=Latin}\p{Script=Cyrillic}\p{Script=Greek}\p{Script=Armenian}]/u.test(name)
    ? name[0].toLocaleUpperCase(code) + name.slice(1)
    : name;

const own = (code) => {
  if (Intl.DisplayNames.supportedLocalesOf([code]).length === 0) return '';
  const name = display(code).of(code);
  return name ? titled(name, code) : '';
};

const rows = {};
const missing = [];
for (const code of [...iso6391, ...more, ...variants]) {
  const names = byHand[code] ?? [english.of(code), spanish.of(code), own(code)];
  if (!names[0] || !names[1]) missing.push(code);
  rows[code] = names.map((name) => name ?? '').join('|');
}
if (missing.length) console.error(`no English or Spanish name: ${missing.join(' ')}`);

// Every other code CLDR reads as one of these: both forms of ISO 639-2, 639-3, and codes no longer used.
const aliases = {};
const letters = 'abcdefghijklmnopqrstuvwxyz';
const candidates = [];
for (const a of letters) {
  for (const b of letters) {
    candidates.push(a + b);
    for (const c of letters) candidates.push(a + b + c);
  }
}
for (const code of candidates) {
  if (code in rows) continue;
  const read = new Intl.Locale(code);
  const meant = read.script ? `${read.language}-${read.script}` : read.language;
  if (meant !== code && meant in rows) aliases[code] = meant;
}

const quoted = (text) => `'${text.replaceAll('\\', '\\\\').replaceAll("'", "\\'").replaceAll('$', '\\$')}'`;
const table = (name, entries) =>
  `const ${name} = <String, String>{\n${Object.entries(entries)
    .sort(([a], [b]) => a.localeCompare(b, 'en'))
    .map(([key, value]) => `  ${quoted(key)}: ${quoted(value)},\n`)
    .join('')}};\n`;

writeFileSync(
  new URL('../lib/src/language_table.dart', import.meta.url),
  '// Written by tool/language_names.mjs; do not edit.\n' +
    `// Names from the Unicode CLDR ${process.versions.cldr}, under the Unicode License v3 ` +
    '(https://www.unicode.org/license.txt).\n\n' +
    "/// `code -> English|Spanish|own`; an empty own name is one CLDR has none of.\n" +
    table('languageRows', rows) +
    '\n/// Codes written another way.\n' +
    table('languageAliases', aliases),
);
console.log(`${Object.keys(rows).length} rows, ${Object.keys(aliases).length} aliases`);
