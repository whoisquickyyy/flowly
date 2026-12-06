import type { Track } from './types';

function loadImageCors(src: string): Promise<HTMLImageElement | null> {
  return new Promise((resolve) => {
    if (!src) {
      resolve(null);
      return;
    }
    const img = new Image();
    img.crossOrigin = 'anonymous';
    img.onload = () => resolve(img);
    img.onerror = () => resolve(null);
    img.src = src;
  });
}

function roundRect(
  ctx: CanvasRenderingContext2D,
  x: number,
  y: number,
  w: number,
  h: number,
  r: number,
) {
  ctx.beginPath();
  ctx.roundRect(x, y, w, h, r);
}

function fitText(ctx: CanvasRenderingContext2D, text: string, maxWidth: number): string {
  if (ctx.measureText(text).width <= maxWidth) return text;
  let s = text;
  while (s.length > 1 && ctx.measureText(`${s}…`).width > maxWidth) {
    s = s.slice(0, -1);
  }
  return `${s}…`;
}

export async function extractCoverAccent(artworkUrl: string): Promise<string | null> {
  const img = await loadImageCors(artworkUrl);
  if (!img) return null;
  try {
    const c = document.createElement('canvas');
    c.width = 16;
    c.height = 16;
    const ctx = c.getContext('2d');
    if (!ctx) return null;
    ctx.drawImage(img, 0, 0, 16, 16);
    const data = ctx.getImageData(0, 0, 16, 16).data;
    let bestScore = -1;
    let bestR = 255;
    let bestG = 59;
    let bestB = 92;
    for (let i = 0; i < data.length; i += 4) {
      const r = data[i];
      const g = data[i + 1];
      const b = data[i + 2];
      const max = Math.max(r, g, b);
      const min = Math.min(r, g, b);
      const sat = max === 0 ? 0 : (max - min) / max;
      const lum = (0.299 * r + 0.587 * g + 0.114 * b) / 255;
      if (lum < 0.18 || lum > 0.88) continue;
      const score = sat * 2.2 + (1 - Math.abs(lum - 0.55));
      if (score > bestScore) {
        bestScore = score;
        bestR = r;
        bestG = g;
        bestB = b;
      }
    }
    if (bestScore < 0) return null;
    return `#${bestR.toString(16).padStart(2, '0')}${bestG.toString(16).padStart(2, '0')}${bestB.toString(16).padStart(2, '0')}`;
  } catch {
    return null;
  }
}

export async function shareTrackCardPng(
  track: Track,
  accentColor = '#ff3b5c',
): Promise<'copied' | 'downloaded'> {
  const w = 960;
  const h = 480;
  const canvas = document.createElement('canvas');
  canvas.width = w;
  canvas.height = h;
  const ctx = canvas.getContext('2d');
  if (!ctx) throw new Error('Canvas unavailable');

  // Фон
  const bg = ctx.createLinearGradient(0, 0, w, h);
  bg.addColorStop(0, '#0e1017');
  bg.addColorStop(0.55, '#171925');
  bg.addColorStop(1, '#10121a');
  ctx.fillStyle = bg;
  ctx.fillRect(0, 0, w, h);

  // Мягкое свечение акцента
  const glow = ctx.createRadialGradient(210, 240, 20, 210, 240, 340);
  glow.addColorStop(0, `${accentColor}44`);
  glow.addColorStop(1, 'transparent');
  ctx.fillStyle = glow;
  ctx.fillRect(0, 0, w, h);

  // Карточка обложки
  const artSize = 320;
  const artX = 64;
  const artY = 80;
  const img = await loadImageCors(track.artwork);
  ctx.save();
  roundRect(ctx, artX, artY, artSize, artSize, 26);
  ctx.clip();
  if (img) {
    ctx.drawImage(img, artX, artY, artSize, artSize);
  } else {
    ctx.fillStyle = '#232635';
    ctx.fillRect(artX, artY, artSize, artSize);
  }
  ctx.restore();

  // Текстовый блок справа
  const tx = 430;
  const maxW = w - tx - 56;

  ctx.fillStyle = accentColor;
  ctx.font = '700 16px Inter, Segoe UI, sans-serif';
  ctx.fillText('NOW PLAYING · FLOWLY', tx, 130);

  ctx.fillStyle = '#ffffff';
  ctx.font = '800 44px Inter, Segoe UI, sans-serif';
  ctx.fillText(fitText(ctx, track.title, maxW), tx, 205);

  ctx.fillStyle = 'rgba(255,255,255,0.82)';
  ctx.font = '600 28px Inter, Segoe UI, sans-serif';
  ctx.fillText(fitText(ctx, track.artist, maxW), tx, 258);

  const metaParts = [track.album, track.releaseYear ? String(track.releaseYear) : '', track.genre].filter(Boolean);
  if (metaParts.length > 0) {
    ctx.fillStyle = 'rgba(255,255,255,0.52)';
    ctx.font = '500 19px Inter, Segoe UI, sans-serif';
    ctx.fillText(fitText(ctx, metaParts.join(' · '), maxW), tx, 304);
  }

  // Декоративная звуковая волна внизу справа
  for (let i = 0; i < 28; i++) {
    const bh = 10 + Math.abs(Math.sin(i * 0.55)) * 34;
    const bx = tx + i * 15;
    const by = 385 - bh;
    ctx.fillStyle = i < 16 ? accentColor : 'rgba(255,255,255,0.2)';
    roundRect(ctx, bx, by, 7, bh, 3.5);
    ctx.fill();
  }

  const blob = await new Promise<Blob | null>((res) => canvas.toBlob(res, 'image/png'));
  if (!blob) throw new Error('PNG export failed');

  try {
    if (navigator.clipboard && 'write' in navigator.clipboard && typeof ClipboardItem !== 'undefined') {
      await navigator.clipboard.write([new ClipboardItem({ 'image/png': blob })]);
      return 'copied';
    }
  } catch {
    // fallback download
  }

  const url = URL.createObjectURL(blob);
  const a = document.createElement('a');
  a.href = url;
  a.download = `${track.artist} - ${track.title}.png`.replace(/[\\/:*?"<>|]/g, '_');
  document.body.appendChild(a);
  a.click();
  a.remove();
  URL.revokeObjectURL(url);
  return 'downloaded';
}
