export interface PrevDecisionInput {
  positionSec: number;
  lastPrevPressAtMs: number;
  nowMs: number;
  hasPreviousTrack: boolean;
  doublePressWindowMs?: number;
  restartThresholdSec?: number;
}

export type PrevAction = 'restart' | 'previous';

/**
 * Decides whether pressing "Previous" restarts the current track or switches
 * to the previous track:
 * - No previous track -> always restart current track.
 * - Fast double-press (within doublePressWindowMs) -> previous track.
 * - Position > 3s -> restart current track.
 * - Position <= 3s -> previous track.
 */
export function decidePrevAction({
  positionSec,
  lastPrevPressAtMs,
  nowMs,
  hasPreviousTrack,
  doublePressWindowMs = 1500,
  restartThresholdSec = 3,
}: PrevDecisionInput): PrevAction {
  if (!hasPreviousTrack) return 'restart';
  if (lastPrevPressAtMs > 0 && nowMs - lastPrevPressAtMs >= 0 && nowMs - lastPrevPressAtMs <= doublePressWindowMs) {
    return 'previous';
  }
  if (Number.isFinite(positionSec) && positionSec > restartThresholdSec) {
    return 'restart';
  }
  return 'previous';
}
