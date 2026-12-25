import type { AudioEngineBackend } from './types';
import {
  AUDIO_BACKEND_STORAGE_KEY,
  readStoredPreferredBackend,
  writeStoredPreferredBackend,
} from './audioBackendStorage';

export { AUDIO_BACKEND_STORAGE_KEY, readStoredPreferredBackend };

let preferredBackend = $state<AudioEngineBackend>(readStoredPreferredBackend());
let activeBackend = $state<AudioEngineBackend>(preferredBackend);

export function getPreferredAudioEngineBackend(): AudioEngineBackend {
  return preferredBackend;
}

export function getAudioEngineBackend(): AudioEngineBackend {
  return activeBackend;
}

export function setPreferredAudioEngineBackend(next: AudioEngineBackend): void {
  preferredBackend = next;
  activeBackend = next;
  writeStoredPreferredBackend(next);
}

/// Updates runtime active backend (e.g. temporary rollback) WITHOUT overwriting preferredBackend.
export function setAudioEngineBackendState(next: AudioEngineBackend): void {
  activeBackend = next;
}
