import type { Track } from './types';

export interface QueuedListenEvent {
  client_event_id: string;
  track_id: string | null;
  track_title: string | null;
  artist_name: string | null;
  source: string | null;
  listened_seconds: number;
  played_at: string;
}

export interface TrackerTickInput {
  track: Track | null;
  positionSec: number;
  isPlaying: boolean;
  isBuffering?: boolean;
  isSeeking?: boolean;
  nowMs?: number;
}

export interface ListeningTrackerCallbacks {
  deviceId: string;
  onSegmentReady: (event: QueuedListenEvent) => void;
  onLocalRecordReady?: (track: Track, creditedSec: number) => void;
}

/**
 * Tracks actual playback time across both Native Rust and WebAudio backends.
 * Excludes pause, buffering (delta <= 0), seeking (jumps > 2.5s or < 0),
 * and prevents AutoMix double-counting by maintaining a single active session.
 */
export class ListeningTracker {
  private activeTrack: Track | null = null;
  private lastPositionSec = 0;
  private wasPlaying = false;
  private segmentSeconds = 0;
  private sessionSeconds = 0;
  private localRecorded = false;
  private eventSeq = 0;
  private readonly deviceId: string;
  private readonly onSegmentReady: (event: QueuedListenEvent) => void;
  private readonly onLocalRecordReady?: (track: Track, creditedSec: number) => void;

  constructor(callbacks: ListeningTrackerCallbacks) {
    this.deviceId = callbacks.deviceId;
    this.onSegmentReady = callbacks.onSegmentReady;
    this.onLocalRecordReady = callbacks.onLocalRecordReady;
  }

  get currentSegmentSeconds(): number {
    return Math.floor(this.segmentSeconds);
  }

  get currentSessionSeconds(): number {
    return Math.floor(this.sessionSeconds);
  }

  resetTrackSession(nowMs = Date.now()): void {
    this.flush(nowMs);
    this.segmentSeconds = 0;
    this.sessionSeconds = 0;
    this.localRecorded = false;
    this.lastPositionSec = 0;
  }

  update(input: TrackerTickInput): void {
    const nowMs = input.nowMs ?? Date.now();
    const nextTrack = input.track;
    const pos = Number.isFinite(input.positionSec) ? Math.max(0, input.positionSec) : 0;

    if (nextTrack?.id !== this.activeTrack?.id) {
      this.flush(nowMs);
      this.activeTrack = nextTrack;
      this.lastPositionSec = pos;
      this.wasPlaying = Boolean(input.isPlaying && !input.isBuffering && !input.isSeeking);
      this.segmentSeconds = 0;
      this.sessionSeconds = 0;
      this.localRecorded = false;
      return;
    }

    if (!this.activeTrack || !input.isPlaying || input.isBuffering || input.isSeeking) {
      if (this.wasPlaying && !input.isPlaying) {
        this.flush(nowMs);
      }
      this.wasPlaying = false;
      this.lastPositionSec = pos;
      return;
    }

    this.wasPlaying = true;
    const delta = pos - this.lastPositionSec;
    this.lastPositionSec = pos;

    // Ignore buffering stalls (delta <= 0) and seek jumps (> 2.5s)
    if (delta <= 0 || delta > 2.5) {
      return;
    }

    this.segmentSeconds += delta;
    this.sessionSeconds += delta;

    if (!this.localRecorded && this.onLocalRecordReady) {
      const dur = this.activeTrack.duration || 60;
      const threshold = Math.min(25, Math.max(8, Math.floor(dur * 0.35)));
      if (this.sessionSeconds >= threshold) {
        this.localRecorded = true;
        const creditedSec = this.activeTrack.duration > 0
          ? this.activeTrack.duration
          : Math.round(this.sessionSeconds);
        this.onLocalRecordReady(this.activeTrack, creditedSec);
      }
    }

    // Flush in 15s chunks to localStorage so even hard crashes lose <15s (independent of beforeunload)
    if (this.segmentSeconds >= 15) {
      this.flush(nowMs);
    }
  }

  flush(nowMs = Date.now()): void {
    const wholeSec = Math.floor(this.segmentSeconds);
    if (!this.activeTrack || wholeSec < 1) return;

    this.segmentSeconds -= wholeSec;
    this.eventSeq += 1;
    this.onSegmentReady({
      client_event_id: `${this.deviceId}:${nowMs}:${this.eventSeq}`,
      track_id: this.activeTrack.id || null,
      track_title: this.activeTrack.title || null,
      artist_name: this.activeTrack.artist || null,
      source: this.activeTrack.source || null,
      listened_seconds: Math.min(7200, wholeSec),
      played_at: new Date(nowMs).toISOString(),
    });
  }
}
