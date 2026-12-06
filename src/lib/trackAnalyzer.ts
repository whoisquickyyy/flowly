// Лёгкий Web Audio анализатор треков (в стиле BitChord / Inzx):
// определяет реальный BPM по onset-энергии, тихое вступление (headCueSec)
// и долю вокального диапазона (300–3400 Гц) в начале и конце трека,
// чтобы планировщик переходов не накладывал вокал на вокал.

export interface TrackAudioAnalysis {
  trackId: string;
  bpm: number;
  headCueSec: number;
  headVocal: number; // 0..1
  tailVocal: number; // 0..1
  analyzedAt: number;
}

const CACHE_KEY = 'flowly_track_analysis_v1';
let memCache: Record<string, TrackAudioAnalysis> | null = null;
const inFlight = new Map<string, Promise<TrackAudioAnalysis | null>>();

function loadCache(): Record<string, TrackAudioAnalysis> {
  if (memCache) return memCache;
  try {
    if (typeof localStorage !== 'undefined') {
      const raw = localStorage.getItem(CACHE_KEY);
      if (raw) {
        const parsed = JSON.parse(raw) as Record<string, TrackAudioAnalysis>;
        if (parsed && typeof parsed === 'object') {
          memCache = parsed;
          return memCache;
        }
      }
    }
  } catch {
    // ignore
  }
  memCache = {};
  return memCache;
}

function saveToCache(entry: TrackAudioAnalysis) {
  const cache = loadCache();
  cache[entry.trackId] = entry;
  const keys = Object.keys(cache);
  if (keys.length > 260) {
    delete cache[keys[0]];
  }
  try {
    if (typeof localStorage !== 'undefined') {
      localStorage.setItem(CACHE_KEY, JSON.stringify(cache));
    }
  } catch {
    // ignore
  }
}

export function getStoredTrackAnalysis(trackId: string): TrackAudioAnalysis | null {
  return loadCache()[trackId] ?? null;
}

function estimateBpmFromSamples(mono: Float32Array, sampleRate: number): number {
  const hop = Math.max(256, Math.round(sampleRate * 0.01)); // 10 мс
  // Берём окно из середины трека (до 45 сек), чтобы избежать тихого интро
  const maxFrames = Math.min(mono.length, sampleRate * 45);
  const startOffset = mono.length > sampleRate * 60 ? Math.floor(mono.length * 0.25) : 0;
  const endOffset = Math.min(mono.length, startOffset + maxFrames);
  const numHops = Math.floor((endOffset - startOffset) / hop);
  if (numHops < 200) return 0;

  const energies = new Float32Array(numHops);
  for (let i = 0; i < numHops; i++) {
    let sum = 0;
    const base = startOffset + i * hop;
    for (let j = 0; j < hop; j++) {
      const s = mono[base + j];
      sum += s * s;
    }
    energies[i] = Math.sqrt(sum / hop);
  }

  // Положительная производная энергии (onset flux)
  const flux = new Float32Array(numHops);
  for (let i = 1; i < numHops; i++) {
    const d = energies[i] - energies[i - 1];
    flux[i] = d > 0 ? d : 0;
  }

  const hopRate = sampleRate / hop; // ~100 Гц
  const minLag = Math.floor((60 / 185) * hopRate);
  const maxLag = Math.ceil((60 / 65) * hopRate);

  let bestLag = 0;
  let bestCorr = -1;
  for (let lag = minLag; lag <= maxLag; lag++) {
    let corr = 0;
    for (let i = 0; i < numHops - lag; i++) {
      corr += flux[i] * flux[i + lag];
    }
    if (corr > bestCorr) {
      bestCorr = corr;
      bestLag = lag;
    }
  }

  if (bestLag <= 0) return 0;
  let bpm = (60 * hopRate) / bestLag;
  while (bpm < 72) bpm *= 2;
  while (bpm > 175) bpm /= 2;
  return Math.round(bpm);
}

function findHeadCueSec(mono: Float32Array, sampleRate: number): number {
  const step = Math.round(sampleRate * 0.1); // 100 мс
  const maxCheck = Math.min(mono.length, sampleRate * 16);
  for (let offset = 0; offset + step <= maxCheck; offset += step) {
    let sum = 0;
    for (let j = 0; j < step; j++) {
      const s = mono[offset + j];
      sum += s * s;
    }
    const rms = Math.sqrt(sum / step);
    if (rms >= 0.025) {
      const sec = offset / sampleRate;
      // Не пропускаем, если трек сразу начинается с музыки (< 0.4s)
      return sec > 0.45 ? Math.round(sec * 10) / 10 : 0;
    }
  }
  return 0;
}

// Простая 1-pole оценка энергии вокальной середины (300–3400 Гц) против общей энергии
function estimateVocalBandRatio(
  mono: Float32Array,
  sampleRate: number,
  startSec: number,
  durSec: number,
): number {
  const start = Math.max(0, Math.floor(startSec * sampleRate));
  const end = Math.min(mono.length, start + Math.floor(durSec * sampleRate));
  if (end - start < sampleRate) return 0.25;

  const dt = 1 / sampleRate;
  const rcHp = 1 / (2 * Math.PI * 300);
  const aHp = rcHp / (rcHp + dt);
  const rcLp = 1 / (2 * Math.PI * 3400);
  const aLp = dt / (rcLp + dt);

  let hpPrevIn = 0;
  let hpPrevOut = 0;
  let lpPrev = 0;
  let totalSq = 0;
  let vocalSq = 0;

  // Сэмплируем каждый 2-й отсчёт для скорости
  for (let i = start; i < end; i += 2) {
    const x = mono[i];
    const hp = aHp * (hpPrevOut + x - hpPrevIn);
    hpPrevIn = x;
    hpPrevOut = hp;
    const bp = lpPrev + aLp * (hp - lpPrev);
    lpPrev = bp;

    totalSq += x * x;
    vocalSq += bp * bp;
  }

  if (totalSq < 1e-6) return 0;
  const ratio = Math.sqrt(vocalSq / totalSq);
  return Math.max(0, Math.min(1, ratio));
}

export async function analyzeTrackAudio(
  trackId: string,
  streamUrl: string,
): Promise<TrackAudioAnalysis | null> {
  if (!trackId || !streamUrl || typeof window === 'undefined') return null;
  const cached = getStoredTrackAnalysis(trackId);
  if (cached) return cached;

  const existing = inFlight.get(trackId);
  if (existing) return existing;

  const task = (async () => {
    try {
      const controller = new AbortController();
      const timer = setTimeout(() => controller.abort(), 8000);
      const res = await fetch(streamUrl, { signal: controller.signal });
      clearTimeout(timer);
      if (!res.ok) return null;

      const buf = await res.arrayBuffer();
      const AudioCtx = window.AudioContext || (window as unknown as { webkitAudioContext: typeof AudioContext }).webkitAudioContext;
      if (!AudioCtx) return null;
      const ctx = new AudioCtx();
      try {
        const audioBuf = await ctx.decodeAudioData(buf);
        const mono = audioBuf.getChannelData(0);
        const sr = audioBuf.sampleRate;
        const durSec = audioBuf.duration;

        const bpm = estimateBpmFromSamples(mono, sr);
        const headCueSec = findHeadCueSec(mono, sr);
        const headVocal = estimateVocalBandRatio(mono, sr, headCueSec, 12);
        const tailVocal = estimateVocalBandRatio(mono, sr, Math.max(0, durSec - 14), 12);

        // Заодно сохраняем предрасчитанный ReplayGain в кэш нормализации (если ещё не сохранён),
        // чтобы при следующем/предзагруженном запуске громкость сразу стояла ровно с 0:00
        try {
          if (typeof localStorage !== 'undefined') {
            const normKey = 'flowly_track_norm_db_v1';
            const rawNorm = localStorage.getItem(normKey);
            const normMap = rawNorm ? (JSON.parse(rawNorm) as Record<string, number>) : {};
            if (typeof normMap[trackId] !== 'number') {
              const step = Math.max(1, Math.floor(sr * 0.2));
              const frameDbs: number[] = [];
              for (let off = 0; off + step <= mono.length; off += step * 5) {
                let sq = 0;
                for (let j = 0; j < step; j++) {
                  const v = mono[off + j];
                  sq += v * v;
                }
                const r = Math.sqrt(sq / step);
                if (r >= 0.015) frameDbs.push(20 * Math.log10(r));
              }
              if (frameDbs.length >= 4) {
                frameDbs.sort((a, b) => a - b);
                const refDb = frameDbs[Math.floor(frameDbs.length * 0.7)];
                const gainDb = Math.max(-9, Math.min(7, -14.5 - refDb));
                normMap[trackId] = Math.round(gainDb * 10) / 10;
                localStorage.setItem(normKey, JSON.stringify(normMap));
              }
            }
          }
        } catch {
          // ignore
        }

        const result: TrackAudioAnalysis = {
          trackId,
          bpm,
          headCueSec,
          headVocal: Math.round(headVocal * 100) / 100,
          tailVocal: Math.round(tailVocal * 100) / 100,
          analyzedAt: Date.now(),
        };
        saveToCache(result);
        return result;
      } finally {
        void ctx.close().catch(() => {});
      }
    } catch {
      return null;
    } finally {
      inFlight.delete(trackId);
    }
  })();

  inFlight.set(trackId, task);
  return task;
}
