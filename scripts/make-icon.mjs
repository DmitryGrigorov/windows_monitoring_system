// Generates a 1024×1024 source PNG (Material tonal squircle + gauge) with
// no dependencies, then `tauri icon` derives .ico/.png sizes from it.
import { deflateSync } from "node:zlib";
import { writeFileSync, mkdirSync } from "node:fs";

const S = 1024;
const px = Buffer.alloc(S * S * 4);
const crc = (b) => { let c, t = []; for (let n = 0; n < 256; n++) { c = n; for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1; t[n] = c >>> 0; } let r = 0xffffffff; for (const x of b) r = t[(r ^ x) & 0xff] ^ (r >>> 8); return (r ^ 0xffffffff) >>> 0; };
const chunk = (type, data) => { const l = Buffer.alloc(4); l.writeUInt32BE(data.length); const td = Buffer.concat([Buffer.from(type), data]); const c = Buffer.alloc(4); c.writeUInt32BE(crc(td)); return Buffer.concat([l, td, c]); };
const set = (x, y, r, g, b, a) => { const i = (y * S + x) * 4; const sa = a / 255, da = px[i + 3] / 255, oa = sa + da * (1 - sa); if (!oa) return; px[i] = (r * sa + px[i] * da * (1 - sa)) / oa; px[i + 1] = (g * sa + px[i + 1] * da * (1 - sa)) / oa; px[i + 2] = (b * sa + px[i + 2] * da * (1 - sa)) / oa; px[i + 3] = oa * 255; };
const R = 230, c = S / 2;
for (let y = 0; y < S; y++) for (let x = 0; x < S; x++) {
  const qx = Math.max(Math.abs(x - c) - (c - R - 40), 0), qy = Math.max(Math.abs(y - c) - (c - R - 40), 0);
  const d = Math.hypot(qx, qy) - R; const a = Math.min(Math.max(0.5 - d, 0), 1);
  if (a > 0) { const t = y / S; set(x, y, 30 + 20 * t, 40 + 30 * t, 70 + 40 * t, a * 255); }
  // gauge arc
  const dx = x - c, dy = y - c - 40, rr = Math.hypot(dx, dy), ang = Math.atan2(dy, dx);
  if (rr > 250 && rr < 330 && (ang < -0.35 || ang > Math.PI + 0.35 || (ang < 0 && ang > -Math.PI))) {
    if (ang <= 0 || ang > Math.PI) { const frac = ((ang < 0 ? ang + 2 * Math.PI : ang) - (Math.PI - 0.35)) / (Math.PI + 0.7); const on = frac < 0.68; set(x, y, on ? 158 : 70, on ? 202 : 80, on ? 255 : 100, 255); }
  }
  // needle
  const nx = Math.cos(-0.6), ny = Math.sin(-0.6); const proj = dx * nx + dy * ny; const perp = Math.abs(dx * ny - dy * nx);
  if (proj > -10 && proj < 270 && perp < 22 - proj * 0.05) set(x, y, 255, 216, 138, 255);
  if (rr < 50) set(x, y, 255, 216, 138, 255);
}
const raw = Buffer.alloc(S * (S * 4 + 1));
for (let y = 0; y < S; y++) { raw[y * (S * 4 + 1)] = 0; px.copy(raw, y * (S * 4 + 1) + 1, y * S * 4, (y + 1) * S * 4); }
const ihdr = Buffer.alloc(13); ihdr.writeUInt32BE(S, 0); ihdr.writeUInt32BE(S, 4); ihdr[8] = 8; ihdr[9] = 6;
mkdirSync("src-tauri/icons", { recursive: true });
writeFileSync("src-tauri/icons/source.png", Buffer.concat([Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]), chunk("IHDR", ihdr), chunk("IDAT", deflateSync(raw)), chunk("IEND", Buffer.alloc(0))]));
console.log("icons/source.png written");
