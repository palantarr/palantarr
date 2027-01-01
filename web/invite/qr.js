// A QR code of a link, made here: no outside service is told the link, and
// nothing is fetched. ISO/IEC 18004, byte mode, error correction M (a code
// is read with some 15% of it hidden), versions 1 to 10: far more than an
// address needs.

/** By version, from 1: the error correction codewords of a block, and its
 *  blocks' data codewords. */
const BLOCKS = [
  [10, [16]], [16, [28]], [26, [44]], [18, [32, 32]], [24, [43, 43]],
  [16, [27, 27, 27, 27]], [18, [31, 31, 31, 31]], [22, [38, 38, 39, 39]],
  [22, [36, 36, 36, 37, 37]], [26, [43, 43, 43, 43, 44]],
];

/** By version, from 1: the rows (and columns) alignment patterns centre on. */
const ALIGNED = [
  [], [6, 18], [6, 22], [6, 26], [6, 30], [6, 34], [6, 22, 38], [6, 24, 42], [6, 26, 46], [6, 28, 50],
];

/** The light modules around a code, which a reader needs. */
const QUIET = 4;

/** Which modules each mask inverts, by row and column. */
const MASKS = [
  (r, c) => (r + c) % 2 === 0,
  (r) => r % 2 === 0,
  (r, c) => c % 3 === 0,
  (r, c) => (r + c) % 3 === 0,
  (r, c) => (Math.floor(r / 2) + Math.floor(c / 3)) % 2 === 0,
  (r, c) => ((r * c) % 2) + ((r * c) % 3) === 0,
  (r, c) => (((r * c) % 2) + ((r * c) % 3)) % 2 === 0,
  (r, c) => (((r + c) % 2) + ((r * c) % 3)) % 2 === 0,
];

const sum = (a) => a.reduce((x, y) => x + y, 0);

/** `a` times `b` in GF(256), by the code's polynomial. */
function times(a, b) {
  let out = 0;
  for (let i = 7; i >= 0; i -= 1) {
    out = (out << 1) ^ ((out >> 7) * 0x11d);
    if ((b >> i) & 1) out ^= a;
  }
  return out;
}

/** The generator polynomial of `n` error correction codewords, its leading 1
 *  left out. */
function generator(n) {
  const poly = [...Array(n - 1).fill(0), 1];
  let root = 1;
  for (let i = 0; i < n; i += 1) {
    for (let j = 0; j < n; j += 1) poly[j] = times(poly[j], root) ^ (poly[j + 1] || 0);
    root = times(root, 2);
  }
  return poly;
}

/** The `n` Reed-Solomon codewords that go with `data`. */
export function errorCorrection(data, n) {
  const poly = generator(n);
  const left = Array(n).fill(0);
  for (const byte of data) {
    const lead = byte ^ left.shift();
    left.push(0);
    poly.forEach((p, i) => { left[i] ^= times(p, lead); });
  }
  return left;
}

/** `value` with the remainder of its division by `poly` after it, `bits`
 *  long: how the format and version are protected. */
function protectedBits(value, poly, bits) {
  let left = value << bits;
  const top = 32 - Math.clz32(poly);
  while (32 - Math.clz32(left) >= top) left ^= poly << (32 - Math.clz32(left) - top);
  return (value << bits) | left;
}

/** The 15 bits saying a code is error correction M with `mask`. */
export const formatBits = (mask) => protectedBits(mask, 0x537, 10) ^ 0x5412;

/** The 18 bits saying a code's `version` (from 7 on). */
export const versionBits = (version) => protectedBits(version, 0x1f25, 12);

/** The smallest version `bytes` fit in, or null. */
function versionFor(bytes) {
  const at = BLOCKS.findIndex(([, blocks], i) => 4 + (i + 1 > 9 ? 16 : 8) + 8 * bytes.length <= 8 * sum(blocks));
  return at < 0 ? null : at + 1;
}

/** `bytes` as the data codewords of a code of `version`: the mode, the
 *  length, the bytes, and padding to its size. */
export function dataCodewords(bytes, version) {
  const bits = [];
  const put = (value, n) => { for (let i = n - 1; i >= 0; i -= 1) bits.push((value >> i) & 1); };
  const size = sum(BLOCKS[version - 1][1]);
  put(0b0100, 4);
  put(bytes.length, version > 9 ? 16 : 8);
  for (const b of bytes) put(b, 8);
  put(0, Math.min(4, 8 * size - bits.length));
  put(0, (8 - (bits.length % 8)) % 8);
  const out = [];
  for (let i = 0; i < bits.length; i += 8) out.push(parseInt(bits.slice(i, i + 8).join(''), 2));
  for (let pad = 0xec; out.length < size; pad ^= 0xec ^ 0x11) out.push(pad);
  return out;
}

/** `data` in its blocks, each with its error correction, interleaved. */
function interleaved(data, version) {
  const [ecc, sizes] = BLOCKS[version - 1];
  let at = 0;
  const blocks = sizes.map((n) => data.slice(at, at += n));
  const checks = blocks.map((b) => errorCorrection(b, ecc));
  const across = (rows) => Array.from({ length: Math.max(...rows.map((r) => r.length)) })
    .flatMap((_, i) => rows.map((r) => r[i]).filter((b) => b !== undefined));
  return [...across(blocks), ...across(checks)];
}

/** A code's modules being drawn: each true (dark), false, or undefined
 *  while it's free for data. */
class Grid {
  constructor(version) {
    this.version = version;
    this.size = 17 + 4 * version;
    this.rows = Array.from({ length: this.size }, () => Array(this.size));
    this.finders();
    this.alignment();
    this.timing();
    this.versionInfo();
    this.format(0);
  }

  set(r, c, dark) {
    if (r >= 0 && c >= 0 && r < this.size && c < this.size) this.rows[r][c] = !!dark;
  }

  /** The three corner squares, each with its light border. */
  finders() {
    for (const [r, c] of [[3, 3], [3, this.size - 4], [this.size - 4, 3]]) {
      for (let y = -4; y <= 4; y += 1) {
        for (let x = -4; x <= 4; x += 1) {
          const ring = Math.max(Math.abs(x), Math.abs(y));
          this.set(r + y, c + x, ring !== 2 && ring !== 4);
        }
      }
    }
  }

  alignment() {
    const at = ALIGNED[this.version - 1];
    const last = at[at.length - 1];
    for (const r of at) {
      for (const c of at) {
        // Not over the corner squares.
        if ((r === 6 && c === 6) || (r === 6 && c === last) || (r === last && c === 6)) continue;
        for (let y = -2; y <= 2; y += 1) {
          for (let x = -2; x <= 2; x += 1) this.set(r + y, c + x, Math.max(Math.abs(x), Math.abs(y)) !== 1);
        }
      }
    }
  }

  timing() {
    for (let i = 8; i < this.size - 8; i += 1) {
      this.set(6, i, i % 2 === 0);
      this.set(i, 6, i % 2 === 0);
    }
  }

  versionInfo() {
    if (this.version < 7) return;
    const bits = versionBits(this.version);
    for (let i = 0; i < 18; i += 1) {
      const [a, b] = [this.size - 11 + (i % 3), Math.floor(i / 3)];
      this.set(a, b, (bits >> i) & 1);
      this.set(b, a, (bits >> i) & 1);
    }
  }

  /** The error correction level and mask, twice, and the one module that's
   *  always dark. */
  format(mask) {
    const bits = formatBits(mask);
    const bit = (i) => (bits >> i) & 1;
    const n = this.size;
    for (let i = 0; i < 15; i += 1) {
      // Beside the top left square: down its right side, then along below it.
      if (i < 8) this.set(i < 6 ? i : i + 1, 8, bit(i));
      else this.set(8, i === 8 ? 7 : 14 - i, bit(i));
      // Below the top right, and beside the bottom left.
      if (i < 8) this.set(8, n - 1 - i, bit(i));
      else this.set(n - 15 + i, 8, bit(i));
    }
    this.set(n - 8, 8, true);
  }

  /** The free modules in the order data fills them: pairs of columns from
   *  the right, up then down, past the timing column. */
  free() {
    const out = [];
    let up = true;
    for (let right = this.size - 1; right > 0; right -= 2) {
      if (right === 6) right = 5;
      for (let i = 0; i < this.size; i += 1) {
        const r = up ? this.size - 1 - i : i;
        for (const c of [right, right - 1]) if (this.rows[r][c] === undefined) out.push([r, c]);
      }
      up = !up;
    }
    return out;
  }
}

/** How hard a code of `rows` is to read, by the standard's four rules. */
function penalty(rows) {
  const n = rows.length;
  const columns = rows.map((_, c) => rows.map((r) => r[c]));
  let score = 0;
  for (const line of [...rows, ...columns]) {
    const text = line.map((d) => (d ? '1' : '0')).join('');
    for (const [run] of text.matchAll(/0{5,}|1{5,}/g)) score += run.length - 2;
    // What looks like a corner square, light on one side of it.
    for (const like of ['10111010000', '00001011101']) {
      for (let at = text.indexOf(like); at >= 0; at = text.indexOf(like, at + 1)) score += 40;
    }
  }
  for (let r = 1; r < n; r += 1) {
    for (let c = 1; c < n; c += 1) {
      const d = rows[r][c];
      if (d === rows[r - 1][c] && d === rows[r][c - 1] && d === rows[r - 1][c - 1]) score += 3;
    }
  }
  const dark = sum(rows.map((r) => r.filter(Boolean).length));
  return score + 10 * Math.floor(Math.abs((20 * dark) / (n * n) - 10));
}

/** The code of `text`: its rows of modules, true where dark; null when it's
 *  too long for one. */
export function qrRows(text) {
  const bytes = [...new TextEncoder().encode(text)];
  const version = versionFor(bytes);
  if (!version) return null;
  const words = interleaved(dataCodewords(bytes, version), version);
  const free = new Grid(version).free();
  const codes = MASKS.map((inverts, mask) => {
    const grid = new Grid(version);
    free.forEach(([r, c], i) => {
      const dark = ((words[i >> 3] || 0) >> (7 - (i % 8))) & 1;
      grid.set(r, c, !!dark !== inverts(r, c));
    });
    grid.format(mask);
    return grid.rows;
  });
  const scores = codes.map(penalty);
  return codes[scores.indexOf(Math.min(...scores))];
}

/** The code of `text` as an SVG picture, dark on light whatever the theme
 *  (a reader needs it), named `label`; null when it's too long for one. */
export function qrSvg(text, label) {
  const rows = qrRows(text);
  if (!rows) return null;
  const size = rows.length + 2 * QUIET;
  const make = (tag, attrs) => {
    const node = document.createElementNS('http://www.w3.org/2000/svg', tag);
    for (const [k, v] of Object.entries(attrs)) node.setAttribute(k, v);
    return node;
  };
  const dark = rows.flatMap((row, r) => row.map((d, c) => (d ? `M${c + QUIET} ${r + QUIET}h1v1h-1z` : ''))).join('');
  const svg = make('svg', { viewBox: `0 0 ${size} ${size}`, class: 'qr', role: 'img', 'aria-label': label, 'shape-rendering': 'crispEdges' });
  svg.append(make('rect', { width: size, height: size, fill: '#fff' }), make('path', { d: dark, fill: '#000' }));
  return svg;
}
