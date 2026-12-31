import { mount } from 'svelte';
import '@fontsource/manrope/400.css';
import '@fontsource/manrope/500.css';
import '@fontsource/manrope/600.css';
import '@fontsource/manrope/700.css';
import '@fontsource/unbounded/400.css';
import '@fontsource/unbounded/500.css';
import '@fontsource/unbounded/600.css';
import '@fontsource/unbounded/700.css';
import './lib/styles/silk-tokens.css';
import './app.css';
import App from './App.svelte';

if (typeof document !== 'undefined') {
  const root = document.documentElement;
  root.dataset.inputModality = 'pointer';

  const setPointer = () => {
    if (root.dataset.inputModality !== 'pointer') {
      root.dataset.inputModality = 'pointer';
    }
  };

  const setKeyboard = (e: KeyboardEvent) => {
    if (
      e.key === 'Tab' ||
      e.key.startsWith('Arrow') ||
      e.key === 'Home' ||
      e.key === 'End' ||
      e.key === 'PageUp' ||
      e.key === 'PageDown'
    ) {
      if (root.dataset.inputModality !== 'keyboard') {
        root.dataset.inputModality = 'keyboard';
      }
    }
  };

  window.addEventListener('pointerdown', setPointer, { capture: true, passive: true });
  window.addEventListener('mousedown', setPointer, { capture: true, passive: true });
  window.addEventListener('touchstart', setPointer, { capture: true, passive: true });
  window.addEventListener('keydown', setKeyboard, { capture: true, passive: true });
}

const app = mount(App, {
  target: document.getElementById('app')!,
});

export default app;
