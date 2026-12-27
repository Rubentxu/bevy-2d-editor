/**
 * Minimal PWA icon generator (TASK-529). The repo shipped no icons,
 * so the installable manifest needs declared minimums: a 192px `any`
 * icon and a 512px `any maskable` icon.
 *
 * Drawing (deliberately simple, deterministic, no dependencies): a
 * full-bleed dark background (maskable-safe: no transparency at the
 * edges), a light rounded-square "viewport" stroke inside the
 * maskable safe zone, and a filled diamond at the centre. Encoded
 * as RGB PNG with filter-0 scanlines via node:zlib.
 *
 *   node scripts/generate-pwa-icons.mjs
 */
import { deflateSync } from "node:zlib";
import { mkdirSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const scriptDir = dirname(fileURLToPath(import.meta.url));
const outDir = resolve(scriptDir, "..", "public", "pwa");

const BG = [26, 26, 46]; // #1a1a2e, matches index.html body background
const STROKE = [232, 232, 242]; // #e8e8f2
const DIAMOND = [251, 191, 36]; // #fbbf24

const CRC_TABLE = (() => {
  const table = new Uint32Array(256);
  for (let n = 0; n < 256; n += 1) {
    let c = n;
    for (let k = 0; k < 8; k += 1) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
    table[n] = c >>> 0;
  }
  return table;
})();

function crc32(buf) {
  let c = 0xffffffff;
  for (let i = 0; i < buf.length; i += 1) {
    c = CRC_TABLE[(c ^ buf[i]) & 0xff] ^ (c >>> 8);
  }
  return (c ^ 0xffffffff) >>> 0;
}

function chunk(type, data) {
  const typeBuf = Buffer.from(type, "ascii");
  const len = Buffer.alloc(4);
  len.writeUInt32BE(data.length, 0);
  const crc = Buffer.alloc(4);
  crc.writeUInt32BE(crc32(Buffer.concat([typeBuf, data])), 0);
  return Buffer.concat([len, typeBuf, data, crc]);
}

function roundedRectSdf(x, y, inset, radius, size) {
  const half = size / 2;
  const c = half - inset - radius;
  const qx = Math.abs(x - half) - c;
  const qy = Math.abs(y - half) - c;
  const ax = Math.max(qx, 0);
  const ay = Math.max(qy, 0);
  return Math.hypot(ax, ay) + Math.min(Math.max(qx, qy), 0) - radius;
}

function renderPng(size) {
  const raw = Buffer.alloc(size * (1 + size * 3));
  const inset = size * 0.12;
  const radius = size * 0.09;
  const strokeWidth = Math.max(3, Math.round(size * 0.03));
  const diamondR = size * 0.16;
  let offset = 0;
  for (let y = 0; y < size; y += 1) {
    raw[offset] = 0; // filter: none
    offset += 1;
    for (let x = 0; x < size; x += 1) {
      const cx = x + 0.5;
      const cy = y + 0.5;
      let rgb = BG;
      const sdf = roundedRectSdf(cx, cy, inset, radius, size);
      if (sdf > -strokeWidth && sdf <= 0) rgb = STROKE;
      const manhattan = Math.abs(cx - size / 2) + Math.abs(cy - size / 2);
      if (manhattan <= diamondR) rgb = DIAMOND;
      raw[offset] = rgb[0];
      raw[offset + 1] = rgb[1];
      raw[offset + 2] = rgb[2];
      offset += 3;
    }
  }
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(size, 0);
  ihdr.writeUInt32BE(size, 4);
  ihdr[8] = 8; // bit depth
  ihdr[9] = 2; // colour type: truecolour RGB
  const png = Buffer.concat([
    Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
    chunk("IHDR", ihdr),
    chunk("IDAT", deflateSync(raw, { level: 9 })),
    chunk("IEND", Buffer.alloc(0)),
  ]);
  return png;
}

mkdirSync(outDir, { recursive: true });
for (const size of [192, 512]) {
  const file = join(outDir, `icon-${size}.png`);
  const png = renderPng(size);
  writeFileSync(file, png);
  console.log(`pwa icon ${size}x${size}: ${file} (${png.length} bytes)`);
}
