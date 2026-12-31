// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import {
  getThemePreference,
  initTheme,
  setThemePreference,
  THEME_STORAGE_KEY,
} from './theme.svelte';

/** `matchMedia` controlable: jsdom no lo implementa. */
function fakeSystem(dark: boolean) {
  const listeners = new Set<() => void>();
  const query = {
    matches: dark,
    addEventListener: (_: string, listener: () => void) => listeners.add(listener),
    removeEventListener: (_: string, listener: () => void) => listeners.delete(listener),
  };
  vi.stubGlobal('matchMedia', () => query);
  return {
    listeners,
    change(next: boolean) {
      query.matches = next;
      listeners.forEach((listener) => listener());
    },
  };
}

const applied = () => document.documentElement.dataset.theme;

describe('preferencia de tema', () => {
  beforeEach(() => {
    localStorage.clear();
  });

  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it('por defecto sigue al sistema, también cuando cambia', () => {
    const system = fakeSystem(true);
    initTheme();
    expect(getThemePreference()).toBe('system');
    expect(applied()).toBe('dark');

    system.change(false);
    expect(applied()).toBe('light');
  });

  it('una elección explícita manda sobre el sistema y se recuerda', () => {
    const system = fakeSystem(false);
    initTheme();
    setThemePreference('dark');
    system.change(false);
    expect(applied()).toBe('dark');
    expect(localStorage.getItem(THEME_STORAGE_KEY)).toBe('dark');

    initTheme();
    expect(getThemePreference()).toBe('dark');
    expect(system.listeners.size).toBe(1);
  });

  it('volver a "Sistema" recupera el tema del dispositivo', () => {
    fakeSystem(true);
    initTheme();
    setThemePreference('light');
    expect(applied()).toBe('light');

    setThemePreference('system');
    expect(applied()).toBe('dark');
  });

  it('ignora un valor guardado inválido', () => {
    fakeSystem(false);
    localStorage.setItem(THEME_STORAGE_KEY, 'sepia');
    initTheme();
    expect(getThemePreference()).toBe('system');
    expect(applied()).toBe('light');
  });

  it('sin acceso al almacenamiento, el tema cambia igual', () => {
    fakeSystem(false);
    vi.stubGlobal('localStorage', {
      getItem: () => {
        throw new Error('bloqueado');
      },
      setItem: () => {
        throw new Error('bloqueado');
      },
    });
    initTheme();
    setThemePreference('dark');
    expect(applied()).toBe('dark');
  });
});
