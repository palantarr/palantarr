// Games made up here, for the emulator's browser specs: blank ones that a
// core takes and runs, in each shape a game comes in, and none of anyone's.
import { crc32, deflateRawSync } from 'node:zlib';

const SECTOR = 2352;
/** A `.chd`'s frame holds a sector and its subcode; its hunk, 8 frames. */
const SUBCODE = 96;
const PER_HUNK = 8;
const HUNK = (SECTOR + SUBCODE) * PER_HUNK;
/** The bits of a `.chd` map's lengths. */
const LENGTH_BITS = 16;

/** A Game Boy game that does nothing, for ever. */
export function blankGameBoy() {
  const rom = Buffer.alloc(32768);
  rom.set([0x00, 0xc3, 0x50, 0x01], 0x100);
  rom.set([0x18, 0xfe], 0x150);
  return rom;
}

/** A blank Commodore 64 disk. */
export const blankDisk = () => Buffer.alloc(174848);

/** A zip holding `bytes` as `name`. */
export function zipOf(name, bytes) {
  const packed = deflateRawSync(bytes);
  const head = Buffer.alloc(26);
  head.writeUInt16LE(20, 0);
  head.writeUInt16LE(8, 4);
  head.writeUInt32LE(crc32(bytes), 10);
  head.writeUInt32LE(packed.length, 14);
  head.writeUInt32LE(bytes.length, 18);
  head.writeUInt16LE(name.length, 22);
  const local = Buffer.concat([Buffer.from('PK\x03\x04'), head, Buffer.from(name), packed]);
  const central = Buffer.concat([Buffer.from('PK\x01\x02\x14\x00'), head, Buffer.alloc(14), Buffer.from(name)]);
  const end = Buffer.alloc(22);
  end.write('PK\x05\x06');
  end.writeUInt16LE(1, 8);
  end.writeUInt16LE(1, 10);
  end.writeUInt32LE(central.length, 12);
  end.writeUInt32LE(local.length, 16);
  return Buffer.concat([local, central, end]);
}

const bcd = (n) => (Math.floor(n / 10) << 4) | (n % 10);

/** A number as a disc's directory has it: little-endian, then big. */
function both(value) {
  const bytes = Buffer.alloc(8);
  bytes.writeUInt32LE(value, 0);
  bytes.writeUInt32BE(value, 4);
  return bytes;
}

/** A disc's directory entry for `name`, `size` bytes from the sector `at`. */
function entry(name, at, size, flags = 0) {
  const length = 33 + name.length + ((name.length + 1) % 2);
  const bytes = Buffer.alloc(length);
  bytes[0] = length;
  both(at).copy(bytes, 2);
  both(size).copy(bytes, 10);
  bytes[25] = flags;
  bytes[32] = name.length;
  bytes.write(name, 33, 'latin1');
  return bytes;
}

/** A PlayStation program that does nothing, for ever: its header's sector,
 *  and its own. */
function program() {
  const at = 0x80010000;
  const bytes = Buffer.alloc(4096);
  bytes.write('PS-X EXE');
  bytes.writeUInt32LE(at, 0x10);
  bytes.writeUInt32LE(at, 0x18);
  bytes.writeUInt32LE(2048, 0x1c);
  bytes.writeUInt32LE(0x801ffff0, 0x30);
  // Jumps to itself.
  bytes.writeUInt32LE(0x08004000, 2048);
  return bytes;
}

/** The sectors of a PlayStation disc called `title`: `length` of them, with
 *  one program. */
function sectors(title, length) {
  const [volume, root, starts] = [16, 20, 22];
  const exe = program();
  const label = Buffer.concat([Buffer.from(`\x01CD001\x01\0${'PLAYSTATION'.padEnd(32)}${title.padEnd(32)}`, 'latin1'), Buffer.alloc(84), entry('\0', root, 2048, 2)]);
  const files = Buffer.concat([entry('\0', root, 2048, 2), entry('\x01', root, 2048, 2), entry('PSX.EXE;1', starts, exe.length)]);
  const held = new Map([[volume, label], [root, files], [starts, exe.subarray(0, 2048)], [starts + 1, exe.subarray(2048)]]);
  return tracked(held, length, 2, 24);
}

/** `length` raw sectors of a `mode` track, holding `held` by their number,
 *  each `from` where the mode has its data. */
function tracked(held, length, mode, from) {
  return Array.from({ length }, (_, lba) => {
    const sector = Buffer.alloc(SECTOR);
    const at = lba + 150;
    sector.fill(0xff, 1, 11);
    sector.set([bcd(Math.floor(at / 4500)), bcd(Math.floor(at / 75) % 60), bcd(at % 75), mode], 12);
    held.get(lba)?.copy(sector, from);
    return sector;
  });
}

/** A Saturn disc called `title`, as the `.bin` its `.cue` names, whose
 *  program does nothing, for ever. */
export function blankSaturnBin(title) {
  const [volume, root, starts] = [16, 20, 22];
  const [begins, loads] = [0x06002000, 0x06004000];
  // Branches to itself, then its delay slot.
  const still = Buffer.from([0xaf, 0xfe, 0x00, 0x09]);
  const boot = Buffer.alloc(0x1000);
  boot.write(`SEGA SEGASATURN SEGA ENTERPRISESMADE-UP   V1.00020260101CD-1/1  JTUE${' '.repeat(12)}J${' '.repeat(15)}${title.padEnd(112)}`, 'latin1');
  boot.writeUInt32BE(boot.length, 0xe0);
  boot.writeUInt32BE(begins, 0xe8);
  boot.writeUInt32BE(loads, 0xf0);
  still.copy(boot, 0xe00);
  const label = Buffer.concat([Buffer.from(`\x01CD001\x01\0${'SEGA SEGASATURN'.padEnd(32)}${title.padEnd(32)}`, 'latin1'), Buffer.alloc(84), entry('\0', root, 2048, 2)]);
  const files = Buffer.concat([entry('\0', root, 2048, 2), entry('\x01', root, 2048, 2), entry('0.BIN;1', starts, 2048)]);
  const held = new Map([[0, boot.subarray(0, 2048)], [1, boot.subarray(2048)], [volume, label], [root, files], [starts, still]]);
  return Buffer.concat(tracked(held, 600, 1, 16));
}

/** A made-up disc of 600 sectors, as the `.bin` its `.cue` names. */
export const blankBin = (title) => Buffer.concat(sectors(title, 600));

/** The `.cue` of a disc kept as `bin`, its track of `mode`. */
export const cueOf = (bin, mode = 2) => Buffer.from(`FILE "${bin}" BINARY\r\n  TRACK 01 MODE${mode}/2352\r\n    INDEX 01 00:00:00\r\n`);

function crc16(bytes) {
  let crc = 0xffff;
  for (const byte of bytes) {
    crc ^= byte << 8;
    for (let i = 0; i < 8; i++) crc = (crc & 0x8000 ? (crc << 1) ^ 0x1021 : crc << 1) & 0xffff;
  }
  return crc;
}

const big = (size, value) => {
  const bytes = Buffer.alloc(size);
  bytes.writeUIntBE(value, 0, size);
  return bytes;
};

/** The same disc as a `.chd` (version 5, deflated). */
export function blankChd(title) {
  const all = sectors(title, 600);
  const track = Buffer.from(`TRACK:1 TYPE:MODE2_RAW SUBTYPE:NONE FRAMES:${all.length} PREGAP:0 PGTYPE:MODE1 PGSUB:RW POSTGAP:0\0`);
  const meta = Buffer.concat([Buffer.from('CHT2'), big(4, 2 ** 24 + track.length), Buffer.alloc(8), track]);
  const first = 124 + meta.length;
  const hunks = [];
  let at = first;
  for (let i = 0; i < all.length; i += PER_HUNK) {
    const held = all.slice(i, i + PER_HUNK);
    const base = deflateRawSync(Buffer.concat(held));
    const packed = Buffer.concat([Buffer.alloc(1), big(2, base.length), base, deflateRawSync(Buffer.alloc(SUBCODE * PER_HUNK))]);
    const crc = crc16(Buffer.concat(held.flatMap((s) => [s, Buffer.alloc(SUBCODE)])));
    hunks.push({ packed, at, crc });
    at += packed.length;
  }
  // The map: its codes' lengths (one code alone), each hunk's, then each one's length and check.
  const bits = [
    '0100'.repeat(16), '0'.repeat(4 * hunks.length),
    ...hunks.map((h) => h.packed.length.toString(2).padStart(LENGTH_BITS, '0') + h.crc.toString(2).padStart(16, '0')),
  ].join('');
  const map = Buffer.from(bits.match(/.{1,8}/g).map((b) => parseInt(b.padEnd(8, '0'), 2)));
  const plain = Buffer.concat(hunks.map((h) => Buffer.concat([big(1, 0), big(3, h.packed.length), big(6, h.at), big(2, h.crc)])));
  const head = Buffer.alloc(124);
  head.write('MComprHD');
  head.writeUInt32BE(124, 8);
  head.writeUInt32BE(5, 12);
  head.write('cdzl', 16);
  head.writeBigUInt64BE(BigInt(hunks.length * HUNK), 32);
  head.writeBigUInt64BE(BigInt(at), 40);
  head.writeBigUInt64BE(124n, 48);
  head.writeUInt32BE(HUNK, 56);
  head.writeUInt32BE(SECTOR + SUBCODE, 60);
  return Buffer.concat([head, meta, ...hunks.map((h) => h.packed), big(4, map.length), big(6, first), big(2, crc16(plain)), Buffer.from([LENGTH_BITS, 0, 0, 0]), map]);
}
