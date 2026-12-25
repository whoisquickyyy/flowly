import type { AudioEngineBackend } from './types';

export const AUDIO_BACKEND_STORAGE_KEY = 'flowly_audio_engine_backend';

export function readStoredPreferredBackend(
  storage: Pick<Storage, 'getItem'> | null | undefined = typeof localStorage !== 'undefined'
    ? localStorage
    : null,
): AudioEngineBackend {
  try {
    return storage?.getItem(AUDIO_BACKEND_STORAGE_KEY) === 'native' ? 'native' : 'webaudio';
  } catch {
    return 'webaudio';
  }
}

export function writeStoredPreferredBackend(
  next: AudioEngineBackend,
  storage: Pick<Storage, 'setItem'> | null | undefined = typeof localStorage !== 'undefined'
    ? localStorage
    : null,
): void {
  try {
    storage?.setItem(AUDIO_BACKEND_STORAGE_KEY, next);
  } catch {
    // ignore storage quota errors
  }
}
