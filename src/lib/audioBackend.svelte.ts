import type { AudioEngineBackend } from './types';

let currentBackend = $state<AudioEngineBackend>('webaudio');

export function getAudioEngineBackend(): AudioEngineBackend {
  return currentBackend;
}

export function setAudioEngineBackendState(next: AudioEngineBackend): void {
  currentBackend = next;
}
