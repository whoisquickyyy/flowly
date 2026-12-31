import type { QueuedListenEvent } from './listeningTracker';

export interface CloudListeningStats {
  total_seconds: number;
  total_minutes: number;
  day_seconds: number;
  week_seconds: number;
  month_seconds: number;
  total_plays: number;
  legacy_migrated_seconds: number;
  updated_at: string | null;
}

export interface CloudStatsMigrationState {
  completed: boolean;
  migrationId: string;
  legacySeconds: number;
  migratedAt: string | null;
}

export type CloudSyncStatus = 'idle' | 'syncing' | 'synced' | 'offline' | 'error';

export interface CloudStatsTransport {
  ingestEvents: (
    deviceId: string,
    events: QueuedListenEvent[],
  ) => Promise<{
    inserted_count: number;
    added_seconds: number;
    total_seconds: number;
    total_minutes: number;
    total_plays: number;
  } | null>;
  migrateLegacy: (
    migrationId: string,
    deviceId: string,
    legacySeconds: number,
    legacyPlays: number,
  ) => Promise<{
    already_migrated: boolean;
    total_seconds: number;
    total_minutes: number;
    legacy_migrated_seconds: number;
  } | null>;
  fetchStats: (tzOffsetMin: number) => Promise<CloudListeningStats | null>;
}

export interface StorageLike {
  getItem: (key: string) => string | null;
  setItem: (key: string, value: string) => void;
}

const BACKOFF_STEPS_MS = [30_000, 60_000, 120_000, 300_000, 600_000];
const BATCH_MAX = 100;

export function getOrCreateDeviceId(storage?: StorageLike): string {
  const s = storage ?? (typeof localStorage !== 'undefined' ? localStorage : undefined);
  const key = 'flowly_device_id_v1';
  const existing = s?.getItem(key);
  if (existing && existing.trim()) return existing;
  const generated =
    typeof crypto !== 'undefined' && typeof crypto.randomUUID === 'function'
      ? `desktop-${crypto.randomUUID()}`
      : `desktop-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 10)}`;
  s?.setItem(key, generated);
  return generated;
}

export class CloudStatsSync {
  private readonly userId: string;
  private readonly deviceId: string;
  private readonly transport: CloudStatsTransport;
  private readonly storage?: StorageLike;
  private queue: QueuedListenEvent[] = [];
  private migration: CloudStatsMigrationState | null = null;
  private cachedStats: CloudListeningStats | null = null;
  private status: CloudSyncStatus = 'idle';
  private retryCount = 0;
  private nextRetryAtMs = 0;
  private inFlight = false;
  private onStateChange?: () => void;

  constructor(opts: {
    userId: string;
    deviceId: string;
    transport: CloudStatsTransport;
    storage?: StorageLike;
    onStateChange?: () => void;
  }) {
    this.userId = opts.userId;
    this.deviceId = opts.deviceId;
    this.transport = opts.transport;
    this.storage = opts.storage ?? (typeof localStorage !== 'undefined' ? localStorage : undefined);
    this.onStateChange = opts.onStateChange;
    this.loadFromStorage();
  }

  private queueKey(): string {
    return `flowly_cloud_stats_queue_v1:${this.userId}`;
  }

  private migrationKey(): string {
    return `flowly_cloud_stats_migration_v1:${this.userId}`;
  }

  private backupKey(): string {
    return `flowly_legacy_stats_backup_v1:${this.userId}`;
  }

  private cacheKey(): string {
    return `flowly_cloud_stats_cache_v1:${this.userId}`;
  }

  private loadFromStorage(): void {
    if (!this.storage) return;
    try {
      const qRaw = this.storage.getItem(this.queueKey());
      if (qRaw) {
        const parsed = JSON.parse(qRaw);
        if (Array.isArray(parsed)) this.queue = parsed;
      }
    } catch {
      this.queue = [];
    }
    try {
      const mRaw = this.storage.getItem(this.migrationKey());
      if (mRaw) this.migration = JSON.parse(mRaw);
    } catch {
      this.migration = null;
    }
    try {
      const cRaw = this.storage.getItem(this.cacheKey());
      if (cRaw) this.cachedStats = JSON.parse(cRaw);
    } catch {
      this.cachedStats = null;
    }
  }

  private saveQueue(): void {
    try {
      this.storage?.setItem(this.queueKey(), JSON.stringify(this.queue));
    } catch {
      // Ignore storage quota errors
    }
  }

  private saveMigration(): void {
    if (!this.migration) return;
    try {
      this.storage?.setItem(this.migrationKey(), JSON.stringify(this.migration));
    } catch {
      // Ignore
    }
  }

  private saveCache(): void {
    if (!this.cachedStats) return;
    try {
      this.storage?.setItem(this.cacheKey(), JSON.stringify(this.cachedStats));
    } catch {
      // Ignore
    }
  }

  enqueue(event: QueuedListenEvent): void {
    if (event.listened_seconds <= 0) return;
    if (this.queue.some((e) => e.client_event_id === event.client_event_id)) return;
    this.queue.push(event);
    // Cap offline queue at 2000 events (~100 hours) to bound storage
    if (this.queue.length > 2000) {
      this.queue = this.queue.slice(this.queue.length - 2000);
    }
    this.saveQueue();
    this.onStateChange?.();
  }

  getPendingCount(): number {
    return this.queue.length;
  }

  getPendingSeconds(): number {
    return this.queue.reduce((acc, e) => acc + Math.max(0, e.listened_seconds || 0), 0);
  }

  getStatus(): CloudSyncStatus {
    return this.status;
  }

  getCachedStats(): CloudListeningStats | null {
    return this.cachedStats;
  }

  getMigrationState(): CloudStatsMigrationState | null {
    return this.migration;
  }

  async ensureLegacyMigration(legacySeconds: number, legacyPlays: number): Promise<void> {
    if (this.migration?.completed) return;
    const safeSeconds = Math.max(0, Math.round(legacySeconds));
    const safePlays = Math.max(0, Math.round(legacyPlays));

    if (!this.migration) {
      const migrationId = `legacy-${this.userId}-${this.deviceId}`;
      this.migration = {
        completed: false,
        migrationId,
        legacySeconds: safeSeconds,
        migratedAt: null,
      };
      this.saveMigration();
      try {
        this.storage?.setItem(
          this.backupKey(),
          JSON.stringify({
            userId: this.userId,
            migrationId,
            legacySeconds: safeSeconds,
            legacyPlays: safePlays,
            createdAt: new Date().toISOString(),
          }),
        );
      } catch {
        // Ignore
      }
    }

    const res = await this.transport.migrateLegacy(
      this.migration.migrationId,
      this.deviceId,
      this.migration.legacySeconds,
      safePlays,
    );
    if (res) {
      this.migration = {
        ...this.migration,
        completed: true,
        migratedAt: new Date().toISOString(),
      };
      this.saveMigration();
      if (!this.cachedStats) {
        this.cachedStats = {
          total_seconds: res.total_seconds,
          total_minutes: res.total_minutes,
          day_seconds: 0,
          week_seconds: 0,
          month_seconds: 0,
          total_plays: safePlays,
          legacy_migrated_seconds: res.legacy_migrated_seconds,
          updated_at: new Date().toISOString(),
        };
      } else {
        this.cachedStats = {
          ...this.cachedStats,
          total_seconds: Math.max(this.cachedStats.total_seconds, res.total_seconds),
          total_minutes: Math.max(this.cachedStats.total_minutes, res.total_minutes),
          legacy_migrated_seconds: res.legacy_migrated_seconds,
        };
      }
      this.saveCache();
      this.onStateChange?.();
    }
  }

  async flushNow(opts?: { force?: boolean; nowMs?: number }): Promise<boolean> {
    const nowMs = opts?.nowMs ?? Date.now();
    if (this.inFlight) return false;
    if (!opts?.force && nowMs < this.nextRetryAtMs) return false;
    if (this.queue.length === 0) return true;

    this.inFlight = true;
    this.status = 'syncing';
    this.onStateChange?.();

    try {
      while (this.queue.length > 0) {
        const batch = this.queue.slice(0, BATCH_MAX);
        const res = await this.transport.ingestEvents(this.deviceId, batch);
        if (!res) {
          this.retryCount += 1;
          const backoff = BACKOFF_STEPS_MS[Math.min(this.retryCount - 1, BACKOFF_STEPS_MS.length - 1)];
          this.nextRetryAtMs = nowMs + backoff;
          this.status = typeof navigator !== 'undefined' && navigator.onLine === false ? 'offline' : 'error';
          this.onStateChange?.();
          return false;
        }
        this.queue = this.queue.slice(batch.length);
        this.saveQueue();
        const prev = this.cachedStats;
        this.cachedStats = {
          total_seconds: res.total_seconds,
          total_minutes: res.total_minutes,
          day_seconds: (prev?.day_seconds ?? 0) + res.added_seconds,
          week_seconds: (prev?.week_seconds ?? 0) + res.added_seconds,
          month_seconds: (prev?.month_seconds ?? 0) + res.added_seconds,
          total_plays: res.total_plays,
          legacy_migrated_seconds: prev?.legacy_migrated_seconds ?? 0,
          updated_at: new Date().toISOString(),
        };
        this.saveCache();
      }

      this.retryCount = 0;
      this.nextRetryAtMs = 0;
      this.status = 'synced';
      this.onStateChange?.();
      return true;
    } catch {
      this.retryCount += 1;
      const backoff = BACKOFF_STEPS_MS[Math.min(this.retryCount - 1, BACKOFF_STEPS_MS.length - 1)];
      this.nextRetryAtMs = nowMs + backoff;
      this.status = 'error';
      this.onStateChange?.();
      return false;
    } finally {
      this.inFlight = false;
    }
  }

  async refreshStats(tzOffsetMin: number): Promise<CloudListeningStats | null> {
    const stats = await this.transport.fetchStats(tzOffsetMin);
    if (stats) {
      this.cachedStats = stats;
      this.saveCache();
      this.status = this.queue.length === 0 ? 'synced' : this.status;
      this.onStateChange?.();
    }
    return stats;
  }
}
