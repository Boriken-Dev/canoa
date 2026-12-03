// DEFLATE, gzip and zlib decoding in plain JavaScript, for an engine with no `zlib` and no `DecompressionStream` (QuickJS): the HTTP client
// decodes a reply's `Content-Encoding` itself, since the host hands it the bytes as the server sent them. It follows RFC 1951's
// canonical-code decoding (as zlib's `puff.c` does): small, and checked against Node's zlib in the tests.
import { ValueError } from './errors.js';

const LENGTH_BASE = [3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131, 163, 195, 227, 258];
const LENGTH_EXTRA = [0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0];
const DIST_BASE = [1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537, 2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577];
const DIST_EXTRA = [0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13, 13];
const ORDER = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];

/** @typedef {{ count: Uint16Array, symbol: Uint16Array }} Huffman */

/**
 * @param {ArrayLike<number>} lengths the code length of each symbol
 * @param {number} n how many symbols
 * @returns {Huffman}
 */
function build(lengths, n) {
  const count = new Uint16Array(16);
  for (let i = 0; i < n; i += 1) count[lengths[i]] += 1;
  const offs = new Uint16Array(16);
  for (let len = 1; len < 15; len += 1) offs[len + 1] = offs[len] + count[len];
  const symbol = new Uint16Array(n);
  for (let i = 0; i < n; i += 1) if (lengths[i] !== 0) symbol[offs[lengths[i]]++] = i;
  return { count, symbol };
}

/** @type {{ literal: Huffman, distance: Huffman } | null} */
let fixed = null;

function fixedTables() {
  if (fixed) return fixed;
  const lengths = new Uint8Array(288);
  lengths.fill(8, 0, 144);
  lengths.fill(9, 144, 256);
  lengths.fill(7, 256, 280);
  lengths.fill(8, 280, 288);
  fixed = { literal: build(lengths, 288), distance: build(new Uint8Array(30).fill(5), 30) };
  return fixed;
}

/**
 * The bytes a raw DEFLATE stream (RFC 1951) holds.
 * @param {Uint8Array} input
 * @param {number} [start] where the stream begins in `input`
 * @returns {{ data: Uint8Array, end: number }} the bytes and where the stream ended in `input`
 */
export function inflateRaw(input, start = 0) {
  let position = start;
  let bitBuffer = 0;
  let bitCount = 0;
  let out = new Uint8Array(Math.max(1024, input.length * 4));
  let length = 0;

  /** @param {number} need */
  const bits = (need) => {
    let value = bitBuffer;
    while (bitCount < need) {
      if (position >= input.length) throw new ValueError('the compressed data ends too soon');
      value |= input[position++] << bitCount;
      bitCount += 8;
    }
    bitBuffer = value >>> need;
    bitCount -= need;
    return value & ((1 << need) - 1);
  };

  /** @param {number} extra */
  const room = (extra) => {
    if (length + extra <= out.length) return;
    let size = out.length * 2;
    while (size < length + extra) size *= 2;
    const grown = new Uint8Array(size);
    grown.set(out.subarray(0, length));
    out = grown;
  };

  /** @param {Huffman} h */
  const decode = (h) => {
    let code = 0;
    let first = 0;
    let index = 0;
    for (let len = 1; len <= 15; len += 1) {
      code |= bits(1);
      const count = h.count[len];
      if (code - count < first) return h.symbol[index + (code - first)];
      index += count;
      first += count;
      first <<= 1;
      code <<= 1;
    }
    throw new ValueError('the compressed data holds a code that is not in its table');
  };

  /**
   * @param {Huffman} literal
   * @param {Huffman} distance
   */
  const codes = (literal, distance) => {
    for (;;) {
      let symbol = decode(literal);
      if (symbol < 256) {
        room(1);
        out[length++] = symbol;
      } else if (symbol === 256) {
        return;
      } else {
        symbol -= 257;
        if (symbol >= 29) throw new ValueError('the compressed data holds a length that does not exist');
        const run = LENGTH_BASE[symbol] + bits(LENGTH_EXTRA[symbol]);
        const d = decode(distance);
        if (d >= 30) throw new ValueError('the compressed data holds a distance that does not exist');
        const back = DIST_BASE[d] + bits(DIST_EXTRA[d]);
        if (back > length) throw new ValueError('the compressed data reaches before its start');
        room(run);
        for (let i = 0; i < run; i += 1) {
          out[length] = out[length - back];
          length += 1;
        }
      }
    }
  };

  let last = 0;
  do {
    last = bits(1);
    const type = bits(2);
    if (type === 0) {
      bitBuffer = 0;
      bitCount = 0;
      if (position + 4 > input.length) throw new ValueError('the compressed data ends too soon');
      const size = input[position] | (input[position + 1] << 8);
      if ((input[position + 2] | (input[position + 3] << 8)) !== (~size & 0xffff)) throw new ValueError('a stored block has a bad length');
      position += 4;
      if (position + size > input.length) throw new ValueError('the compressed data ends too soon');
      room(size);
      out.set(input.subarray(position, position + size), length);
      length += size;
      position += size;
    } else if (type === 1) {
      const tables = fixedTables();
      codes(tables.literal, tables.distance);
    } else if (type === 2) {
      const nlen = bits(5) + 257;
      const ndist = bits(5) + 1;
      const ncode = bits(4) + 4;
      if (nlen > 286 || ndist > 30) throw new ValueError('the compressed data names too many codes');
      const lengths = new Uint8Array(320);
      for (let i = 0; i < ncode; i += 1) lengths[ORDER[i]] = bits(3);
      const lencode = build(lengths, 19);
      const table = new Uint8Array(320);
      let index = 0;
      while (index < nlen + ndist) {
        let symbol = decode(lencode);
        if (symbol < 16) {
          table[index++] = symbol;
        } else {
          let previous = 0;
          let repeat;
          if (symbol === 16) {
            if (index === 0) throw new ValueError('the compressed data repeats a length that is not there');
            previous = table[index - 1];
            repeat = 3 + bits(2);
          } else if (symbol === 17) {
            repeat = 3 + bits(3);
          } else {
            repeat = 11 + bits(7);
          }
          if (index + repeat > nlen + ndist) throw new ValueError('the compressed data holds too many lengths');
          while (repeat-- > 0) table[index++] = previous;
        }
      }
      codes(build(table, nlen), build(table.subarray(nlen), ndist));
    } else {
      throw new ValueError('the compressed data has a block of a type that does not exist');
    }
  } while (!last);
  return { data: out.slice(0, length), end: position };
}

/**
 * The bytes a zlib stream (RFC 1950) holds.
 * @param {Uint8Array} input
 */
export function inflateZlib(input) {
  if (input.length < 2 || (input[0] & 0x0f) !== 8 || ((input[0] << 8) | input[1]) % 31 !== 0) throw new ValueError('not zlib data');
  return inflateRaw(input, input[1] & 0x20 ? 6 : 2).data;
}

/**
 * The bytes a gzip file (RFC 1952) holds; members one after another are joined.
 * @param {Uint8Array} input
 */
export function inflateGzip(input) {
  /** @type {Uint8Array[]} */
  const members = [];
  let at = 0;
  while (at < input.length) {
    if (input[at] !== 0x1f || input[at + 1] !== 0x8b || input[at + 2] !== 8) throw new ValueError('not gzip data');
    const flags = input[at + 3];
    at += 10;
    if (flags & 4) at += 2 + (input[at] | (input[at + 1] << 8));
    if (flags & 8) while (input[at++] !== 0 && at < input.length);
    if (flags & 16) while (input[at++] !== 0 && at < input.length);
    if (flags & 2) at += 2;
    const { data, end } = inflateRaw(input, at);
    members.push(data);
    at = end + 8;
  }
  if (members.length === 1) return members[0];
  const total = members.reduce((n, m) => n + m.length, 0);
  const joined = new Uint8Array(total);
  let used = 0;
  for (const member of members) {
    joined.set(member, used);
    used += member.length;
  }
  return joined;
}

/**
 * The bytes of a body sent with `Content-Encoding: coding`, or `null` when the SDK does not decode that coding (`br`, `zstd`, ...).
 * `deflate` is zlib's wrapper, or the bare stream some servers send.
 * @param {string} coding
 * @param {Uint8Array} body
 * @returns {Uint8Array | null}
 */
export function decodeBody(coding, body) {
  switch (coding.trim().toLowerCase()) {
    case '':
    case 'identity':
      return body;
    case 'gzip':
    case 'x-gzip':
      return inflateGzip(body);
    case 'deflate':
      try {
        return inflateZlib(body);
      } catch {
        return inflateRaw(body).data;
      }
    default:
      return null;
  }
}
