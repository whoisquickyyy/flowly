// Планировщик DJ-переходов по мотивам Inzx / BitChord TransitionPlanner:
// - отсекает подкасты, аудиокниги, live-записи и короткие треки (< 45с)
// - считает длину перехода по битам (до 16 битов, 4–12 сек)
// - учитывает совместимость темпа (включая 2x/0.5x) и тональности Camelot
// - избегает наложения вокала на вокал (muffle/sweep вместо прямого бленда)
// - пропускает тихие вступления (incomingCueSec) по данным trackAnalyzer

import { camelotCompatibility, getTrackAudioFeatures } from './camelot';
import { getStoredTrackAnalysis } from './trackAnalyzer';
import type { CrossfadeCurve, MixPreset, Track } from './types';

export interface TransitionPlan {
  preset: MixPreset;
  curve: CrossfadeCurve;
  sec: number;
  incomingCueSec: number;
  beatmatch: boolean;
  bpmOut: number;
  bpmIn: number;
  reason: string;
}

const SPOKEN_RE = /\b(podcast|episode|audiobook|concert|подкаст|аудиокнига|выпуск|интервью)\b/i;
const LIVE_RE =
  /[(\[]\s*(?:[^)\]]*\s)?live(?:\s+(?:at|from|in|on|version|session|recording|performance|edit)\b[^)\]]*)?\s*[)\]]|[-–—]\s*live(?:\s+(?:at|from|in|on|version|session|recording|performance|edit)\b.*)?\s*$|^\s*live\s*(?::|\s(?:at|from|in|on)\b)/i;

const MIN_SMART_DURATION_SEC = 45;
const MAX_BEATS = 16;

export function isSpokenOrLive(track: Track): boolean {
  const hay = `${track.title} ${track.album ?? ''} ${track.genre ?? ''}`;
  if (SPOKEN_RE.test(hay)) return true;
  if (LIVE_RE.test(track.title) || LIVE_RE.test(track.album ?? '')) return true;
  return false;
}

function tempoRatioCompatible(bpmOut: number, bpmIn: number): boolean {
  if (!bpmOut || !bpmIn) return false;
  const ratios = [bpmOut / bpmIn, bpmOut / (bpmIn * 2), (bpmOut * 2) / bpmIn];
  return ratios.some((r) => r >= 0.88 && r <= 1.12);
}

function beatQuantizedSeconds(bpm: number, baseSec: number): number {
  const safeBpm = Math.max(55, Math.min(200, bpm || 120));
  const beatSec = 60 / safeBpm;
  const maxByBeats = MAX_BEATS * beatSec;
  const minSec = safeBpm >= 115 ? 6 : 4;
  const target = Math.max(minSec, Math.min(12, Math.min(maxByBeats, baseSec + 2)));
  return Math.round(target * 10) / 10;
}

export function planAutoTransition(
  outgoing: Track,
  incoming: Track,
  baseSec: number,
): TransitionPlan {
  const fA = getTrackAudioFeatures(outgoing);
  const fB = getTrackAudioFeatures(incoming);
  const aOut = getStoredTrackAnalysis(outgoing.id);
  const aIn = getStoredTrackAnalysis(incoming.id);

  const bpmOut = aOut && aOut.bpm > 0 ? aOut.bpm : fA.bpm;
  const bpmIn = aIn && aIn.bpm > 0 ? aIn.bpm : fB.bpm;
  const incomingCueSec = aIn ? aIn.headCueSec : 0;

  // 1. Несводимый контент: подкасты, лайвы, короткие треки (< 45с)
  if (
    isSpokenOrLive(outgoing) ||
    isSpokenOrLive(incoming) ||
    (outgoing.duration > 0 && outgoing.duration < MIN_SMART_DURATION_SEC) ||
    (incoming.duration > 0 && incoming.duration < MIN_SMART_DURATION_SEC)
  ) {
    return {
      preset: 'fade',
      curve: 'equal-power',
      sec: Math.min(2.5, Math.max(1.5, baseSec)),
      incomingCueSec: 0,
      beatmatch: false,
      bpmOut,
      bpmIn,
      reason: 'spoken-or-short',
    };
  }

  const compat = camelotCompatibility(fA.camelot, fB.camelot);
  const tempoOk = tempoRatioCompatible(bpmOut, bpmIn);
  const vocalClash = (aOut?.tailVocal ?? 0.25) > 0.52 && (aIn?.headVocal ?? 0.25) > 0.52;
  const sec = beatQuantizedSeconds(bpmOut, baseSec);

  // 2. Если есть конфликт тональности или наложение вокала на вокал — прячем вокал фильтром
  if (compat <= 0.35 || vocalClash) {
    return {
      preset: 'muffle',
      curve: 'equal-power',
      sec: Math.min(sec, Math.max(4, baseSec)),
      incomingCueSec,
      beatmatch: tempoOk && !vocalClash,
      bpmOut,
      bpmIn,
      reason: vocalClash ? 'vocal-clash-muffle' : 'key-clash-muffle',
    };
  }

  // 3. Совместимый темп (в т.ч. 2x/0.5x) и гармония → полный beatmatch-бленд по битам
  if (tempoOk) {
    return {
      preset: 'fade',
      curve: 'equal-power',
      sec,
      incomingCueSec,
      beatmatch: true,
      bpmOut,
      bpmIn,
      reason: 'beatmatch-blend',
    };
  }

  // 4. Другой темп, но дружелюбная тональность → фильтр-свип (Rise)
  return {
    preset: 'rise',
    curve: 's-curve',
    sec: Math.min(sec, Math.max(4, baseSec)),
    incomingCueSec,
    beatmatch: false,
    bpmOut,
    bpmIn,
    reason: 'harmonic-rise',
  };
}
