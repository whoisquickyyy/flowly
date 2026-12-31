export interface CoverPalette {
  primary: string;
  secondary: string;
  tertiary: string;
  quaternary: string;
  quinary: string;
}

function colorDist(a: [number, number, number], b: [number, number, number]): number {
  return Math.hypot(a[0] - b[0], a[1] - b[1], a[2] - b[2]);
}

function rgbToHex(r: number, g: number, b: number): string {
  return (
    '#' +
    [r, g, b]
      .map((v) => Math.max(0, Math.min(255, Math.round(v))).toString(16).padStart(2, '0'))
      .join('')
  );
}

function saturation(r: number, g: number, b: number): number {
  const max = Math.max(r, g, b) / 255;
  const min = Math.min(r, g, b) / 255;
  if (max === min) return 0;
  const l = (max + min) / 2;
  return (max - min) / (1 - Math.abs(2 * l - 1));
}

function luminance(r: number, g: number, b: number): number {
  return (0.299 * r + 0.587 * g + 0.114 * b) / 255;
}

function boostVibrant(r: number, g: number, b: number): [number, number, number] {
  const lum = luminance(r, g, b);
  if (lum < 0.28) {
    const factor = 0.36 / Math.max(0.08, lum);
    return [
      Math.min(255, r * factor),
      Math.min(255, g * factor),
      Math.min(255, b * factor),
    ];
  }
  return [r, g, b];
}

export async function extractCoverPalette(
  artworkUrl: string,
  fallbackHex: string,
  proxyPort: number
): Promise<CoverPalette> {
  const fallback: CoverPalette = {
    primary: fallbackHex,
    secondary: '#a855f7',
    tertiary: '#3b82f6',
    quaternary: '#ec4899',
    quinary: '#10b981',
  };

  if (!artworkUrl) return fallback;

  const src =
    proxyPort > 0 && artworkUrl.startsWith('http')
      ? `http://127.0.0.1:${proxyPort}/proxy?source=image&url=${encodeURIComponent(artworkUrl)}`
      : artworkUrl;

  return new Promise((resolve) => {
    const img = new Image();
    img.crossOrigin = 'anonymous';

    img.onload = () => {
      try {
        const canvas = document.createElement('canvas');
        const size = 24;
        canvas.width = size;
        canvas.height = size;
        const ctx = canvas.getContext('2d');
        if (!ctx) return resolve(fallback);

        ctx.drawImage(img, 0, 0, size, size);
        const data = ctx.getImageData(0, 0, size, size).data;

        const buckets = new Map<string, { r: number; g: number; b: number; score: number; count: number }>();

        for (let i = 0; i < data.length; i += 4) {
          const r = data[i];
          const g = data[i + 1];
          const b = data[i + 2];
          const a = data[i + 3];
          if (a < 128) continue;

          const lum = luminance(r, g, b);
          if (lum < 0.08 || lum > 0.92) continue;

          const sat = saturation(r, g, b);
          const qr = Math.round(r / 32) * 32;
          const qg = Math.round(g / 32) * 32;
          const qb = Math.round(b / 32) * 32;
          const key = `${qr},${qg},${qb}`;

          const weight = 1 + sat * 4.5;
          const cur = buckets.get(key);
          if (cur) {
            cur.r += r;
            cur.g += g;
            cur.b += b;
            cur.count += 1;
            cur.score += weight;
          } else {
            buckets.set(key, { r, g, b, count: 1, score: weight });
          }
        }

        const sortedRgb = [...buckets.values()]
          .sort((a, b) => b.score - a.score)
          .map((item) =>
            boostVibrant(item.r / item.count, item.g / item.count, item.b / item.count)
          );

        if (sortedRgb.length === 0) {
          // Second pass for high-contrast B&W / very dark / very bright covers
          for (let i = 0; i < data.length; i += 4) {
            const r = data[i];
            const g = data[i + 1];
            const b = data[i + 2];
            if (data[i + 3] < 128) continue;
            const sat = saturation(r, g, b);
            const qr = Math.round(r / 32) * 32;
            const qg = Math.round(g / 32) * 32;
            const qb = Math.round(b / 32) * 32;
            const key = `${qr},${qg},${qb}`;
            const weight = 1 + sat * 4.5;
            const cur = buckets.get(key);
            if (cur) {
              cur.r += r;
              cur.g += g;
              cur.b += b;
              cur.count += 1;
              cur.score += weight;
            } else {
              buckets.set(key, { r, g, b, count: 1, score: weight });
            }
          }
          const fallbackSorted = [...buckets.values()]
            .sort((a, b) => b.score - a.score)
            .map((item) =>
              boostVibrant(item.r / item.count, item.g / item.count, item.b / item.count)
            );
          if (fallbackSorted.length === 0) return resolve(fallback);
          sortedRgb.push(...fallbackSorted);
        }

        // Выбираем до 5 максимально различных оттенков для богатого Ambient Light
        const picked: [number, number, number][] = [];
        for (const rgb of sortedRgb) {
          if (picked.every((p) => colorDist(p, rgb) >= 44)) {
            picked.push(rgb);
            if (picked.length >= 5) break;
          }
        }
        for (const rgb of sortedRgb) {
          if (picked.length >= 5) break;
          if (!picked.includes(rgb)) picked.push(rgb);
        }

        const hexes = picked.map(([r, g, b]) => rgbToHex(r, g, b));
        resolve({
          primary: hexes[0],
          secondary: hexes[1] ?? hexes[0],
          tertiary: hexes[2] ?? hexes[1] ?? hexes[0],
          quaternary: hexes[3] ?? hexes[2] ?? hexes[0],
          quinary: hexes[4] ?? hexes[1] ?? hexes[0],
        });
      } catch {
        resolve(fallback);
      }
    };

    img.onerror = () => resolve(fallback);
    img.src = src;
  });
}

function parseHexRgb(hex: string): [number, number, number] | null {
  const m = /^#?([0-9a-f]{6})$/i.exec((hex || '').trim());
  if (!m) return null;
  const n = parseInt(m[1], 16);
  return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
}

function rgbToHsl(r: number, g: number, b: number): [number, number, number] {
  const rn = r / 255;
  const gn = g / 255;
  const bn = b / 255;
  const max = Math.max(rn, gn, bn);
  const min = Math.min(rn, gn, bn);
  const l = (max + min) / 2;
  if (max === min) return [0, 0, l];
  const d = max - min;
  const s = l > 0.5 ? d / (2 - max - min) : d / (max + min);
  let h = 0;
  if (max === rn) h = (gn - bn) / d + (gn < bn ? 6 : 0);
  else if (max === gn) h = (bn - rn) / d + 2;
  else h = (rn - gn) / d + 4;
  return [h / 6, s, l];
}

function hslToRgb(h: number, s: number, l: number): [number, number, number] {
  if (s === 0) {
    const v = Math.round(l * 255);
    return [v, v, v];
  }
  const q = l < 0.5 ? l * (1 + s) : l + s - l * s;
  const p = 2 * l - q;
  const hue2rgb = (t: number) => {
    let tn = t;
    if (tn < 0) tn += 1;
    if (tn > 1) tn -= 1;
    if (tn < 1 / 6) return p + (q - p) * 6 * tn;
    if (tn < 1 / 2) return q;
    if (tn < 2 / 3) return p + (q - p) * (2 / 3 - tn) * 6;
    return p;
  };
  return [
    Math.round(hue2rgb(h + 1 / 3) * 255),
    Math.round(hue2rgb(h) * 255),
    Math.round(hue2rgb(h - 1 / 3) * 255),
  ];
}

function relativeLuminance(r: number, g: number, b: number): number {
  const toLin = (c: number) => {
    const s = c / 255;
    return s <= 0.03928 ? s / 12.92 : Math.pow((s + 0.055) / 1.055, 2.4);
  };
  return 0.2126 * toLin(r) + 0.7152 * toLin(g) + 0.0722 * toLin(b);
}

/** Нормализует акцент: не даёт ему быть слишком тёмным или выбеленным */
function srgbToLinear(c: number): number {
  const v = c / 255;
  return v <= 0.04045 ? v / 12.92 : Math.pow((v + 0.055) / 1.055, 2.4);
}

function linearToSrgb(v: number): number {
  const clamped = Math.max(0, Math.min(1, v));
  const s = clamped <= 0.0031308 ? 12.92 * clamped : 1.055 * Math.pow(clamped, 1 / 2.4) - 0.055;
  return Math.round(Math.max(0, Math.min(255, s * 255)));
}

function rgbToOklch(r: number, g: number, b: number): [number, number, number] {
  const lr = srgbToLinear(r);
  const lg = srgbToLinear(g);
  const lb = srgbToLinear(b);
  const l = Math.cbrt(0.4122214708 * lr + 0.5363325363 * lg + 0.0514459929 * lb);
  const m = Math.cbrt(0.2119034982 * lr + 0.6806995451 * lg + 0.1073969566 * lb);
  const s = Math.cbrt(0.0883024619 * lr + 0.2817188376 * lg + 0.6299787005 * lb);
  const L = 0.2104542553 * l + 0.793617785 * m - 0.0040720468 * s;
  const a = 1.9779984951 * l - 2.428592205 * m + 0.4505937099 * s;
  const bk = 0.0259040371 * l + 0.7827717662 * m - 0.808675766 * s;
  const C = Math.hypot(a, bk);
  let H = (Math.atan2(bk, a) * 180) / Math.PI;
  if (H < 0) H += 360;
  return [L, C, H];
}

function oklchToRgb(L: number, C: number, H: number): [number, number, number] {
  const hRad = (H * Math.PI) / 180;
  // Binary-search chroma down if out of sRGB gamut while preserving L and H
  let lo = 0;
  let hi = C;
  let best: [number, number, number] = [0, 0, 0];
  for (let iter = 0; iter < 10; iter++) {
    const mid = iter === 0 ? C : (lo + hi) / 2;
    const a = mid * Math.cos(hRad);
    const bk = mid * Math.sin(hRad);
    const l_ = L + 0.3963377774 * a + 0.2158037573 * bk;
    const m_ = L - 0.1055613458 * a - 0.0638541728 * bk;
    const s_ = L - 0.0894841775 * a - 1.291485548 * bk;
    const l = l_ * l_ * l_;
    const m = m_ * m_ * m_;
    const s = s_ * s_ * s_;
    const r = +4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s;
    const g = -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s;
    const b = -0.0041960863 * l - 0.7034186147 * m + 1.707614701 * s;
    const inGamut = r >= -0.002 && r <= 1.002 && g >= -0.002 && g <= 1.002 && b >= -0.002 && b <= 1.002;
    best = [linearToSrgb(r), linearToSrgb(g), linearToSrgb(b)];
    if (iter === 0 && inGamut) break;
    if (inGamut) lo = mid;
    else hi = mid;
  }
  return best;
}

export function normalizeAccentHex(hex: string): string {
  if (hex.trim().toLowerCase() === '#ffb1a3') return '#ffb1a3';
  const rgb = parseHexRgb(hex);
  if (!rgb) return hex;
  const [L, C, H] = rgbToOklch(rgb[0], rgb[1], rgb[2]);
  // Achromatic / monochrome covers (black, white, grey) keep neutral silver/white without artificial saturation
  if (C <= 0.025) {
    const monoL = Math.max(0.80, Math.min(0.90, L < 0.45 ? 0.84 : L));
    const [r, g, b] = oklchToRgb(monoL, 0, 0);
    return rgbToHex(r, g, b);
  }
  const clampedL = Math.max(0.68, Math.min(0.84, L));
  const clampedC = Math.max(0.065, Math.min(0.165, C));
  const [r, g, b] = oklchToRgb(clampedL, clampedC, H);
  return rgbToHex(r, g, b);
}

/** Контрастный цвет текста поверх заливки --accent (#0b0b0e или #ffffff по WCAG) */
export function getOnAccentColor(hex: string): '#0b0b0e' | '#ffffff' {
  const rgb = parseHexRgb(hex);
  if (!rgb) return '#ffffff';
  const lum = relativeLuminance(rgb[0], rgb[1], rgb[2]);
  return lum > 0.179 ? '#0b0b0e' : '#ffffff';
}

/** Гарантированно читаемый оттенок акцента для текста/ссылок на тёмном стекле */
export function getAccentTextColor(hex: string): string {
  const rgb = parseHexRgb(hex);
  if (!rgb) return hex;
  const [L, C, H] = rgbToOklch(rgb[0], rgb[1], rgb[2]);
  const textL = Math.max(0.76, Math.min(0.88, L));
  const textC = Math.min(0.145, C);
  const [r, g, b] = oklchToRgb(textL, textC, H);
  return rgbToHex(r, g, b);
}

function lerpHexColor(a: string, b: string, t: number): string {
  const ca = parseHexRgb(a);
  const cb = parseHexRgb(b);
  if (!ca || !cb) return t >= 0.5 ? b : a;
  const k = Math.max(0, Math.min(1, t));
  return rgbToHex(
    Math.round(ca[0] + (cb[0] - ca[0]) * k),
    Math.round(ca[1] + (cb[1] - ca[1]) * k),
    Math.round(ca[2] + (cb[2] - ca[2]) * k),
  );
}

/** Плавная RGB-интерполяция палитры обложек для синхронизированного визуального перехода */
export function lerpCoverPalette(a: CoverPalette, b: CoverPalette, t: number): CoverPalette {
  const k = Math.max(0, Math.min(1, t));
  if (k <= 0.001) return a;
  if (k >= 0.999) return b;
  return {
    primary: lerpHexColor(a.primary, b.primary, k),
    secondary: lerpHexColor(a.secondary, b.secondary, k),
    tertiary: lerpHexColor(a.tertiary, b.tertiary, k),
    quaternary: lerpHexColor(a.quaternary, b.quaternary, k),
    quinary: lerpHexColor(a.quinary, b.quinary, k),
  };
}
