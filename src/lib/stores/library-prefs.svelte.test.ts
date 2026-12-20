// @vitest-environment jsdom
import { beforeEach, describe, expect, it, vi } from 'vitest';

import { createLibraryPrefsStore, MAX_RECENT, MAX_SAVED_SEARCHES } from './library-prefs.svelte';

const SAVED_KEY = 'promptvault.library.savedSearches';
const RECENT_KEY = 'promptvault.library.recent';

describe('preferencias de biblioteca', () => {
  beforeEach(() => {
    localStorage.clear();
  });

  it('arranca vacía', () => {
    const prefs = createLibraryPrefsStore();

    expect(prefs.savedSearches).toEqual([]);
    expect(prefs.recent).toEqual([]);
  });

  it('no guarda una búsqueda sin criterios', () => {
    const prefs = createLibraryPrefsStore();

    expect(
      prefs.saveSearch({
        label: 'Vacía',
        text: '  ',
        categoryId: null,
        favoritesOnly: false,
        trashedOnly: false,
      }),
    ).toBe(false);
    expect(prefs.savedSearches).toEqual([]);
  });

  it('guarda una búsqueda y evita duplicados de criterios', () => {
    const prefs = createLibraryPrefsStore();
    prefs.saveSearch({
      label: 'Rust',
      text: 'rust',
      categoryId: null,
      favoritesOnly: false,
      trashedOnly: false,
    });
    prefs.saveSearch({
      label: 'Favoritos',
      text: '',
      categoryId: null,
      favoritesOnly: true,
      trashedOnly: false,
    });
    prefs.saveSearch({
      label: 'Rust actualizado',
      text: 'rust',
      categoryId: null,
      favoritesOnly: false,
      trashedOnly: false,
    });

    expect(prefs.savedSearches.map((entry) => entry.label)).toEqual([
      'Rust actualizado',
      'Favoritos',
    ]);
  });

  it('limita la cantidad de búsquedas guardadas', () => {
    const prefs = createLibraryPrefsStore();

    for (let index = 0; index < MAX_SAVED_SEARCHES + 3; index += 1) {
      prefs.saveSearch({
        label: `Búsqueda ${index}`,
        text: `consulta ${index}`,
        categoryId: null,
        favoritesOnly: false,
        trashedOnly: false,
      });
    }

    expect(prefs.savedSearches).toHaveLength(MAX_SAVED_SEARCHES);
    expect(prefs.savedSearches[0]?.label).toBe(`Búsqueda ${MAX_SAVED_SEARCHES + 2}`);
  });

  it('elimina una búsqueda guardada por id', () => {
    const prefs = createLibraryPrefsStore();
    prefs.saveSearch({
      label: 'Rust',
      text: 'rust',
      categoryId: null,
      favoritesOnly: false,
      trashedOnly: false,
    });
    const id = prefs.savedSearches[0]?.id;
    expect(id).toBeTruthy();

    prefs.removeSearch(id ?? '');

    expect(prefs.savedSearches).toEqual([]);
  });

  it('registra recientes al frente, sin duplicados y con tope', () => {
    const prefs = createLibraryPrefsStore();
    for (let index = 0; index < MAX_RECENT + 2; index += 1) {
      prefs.recordRecent(`id-${index}`, `Prompt ${index}`);
    }

    expect(prefs.recent).toHaveLength(MAX_RECENT);
    expect(prefs.recent[0]).toEqual({
      id: `id-${MAX_RECENT + 1}`,
      title: `Prompt ${MAX_RECENT + 1}`,
    });

    const existing = prefs.recent[prefs.recent.length - 1];
    expect(existing).toBeTruthy();
    prefs.recordRecent(existing?.id ?? '', 'Título renovado');

    expect(prefs.recent).toHaveLength(MAX_RECENT);
    expect(prefs.recent[0]).toEqual({ id: existing?.id, title: 'Título renovado' });
  });

  it('persiste y restaura búsquedas y recientes entre sesiones', () => {
    const first = createLibraryPrefsStore();
    first.saveSearch({
      label: 'Papelera',
      text: '',
      categoryId: null,
      favoritesOnly: false,
      trashedOnly: true,
    });
    first.recordRecent('7', 'Prompt siete');

    const second = createLibraryPrefsStore();

    expect(second.savedSearches.map((entry) => entry.label)).toEqual(['Papelera']);
    expect(second.savedSearches[0]?.trashedOnly).toBe(true);
    expect(second.recent).toEqual([{ id: '7', title: 'Prompt siete' }]);
  });

  it('ignora almacenamiento corrupto sin romper el arranque', () => {
    localStorage.setItem(SAVED_KEY, '{no-es-json');
    localStorage.setItem(RECENT_KEY, JSON.stringify([{ id: 1 }, { id: 'ok', title: 'Bien' }]));

    const prefs = createLibraryPrefsStore();

    expect(prefs.savedSearches).toEqual([]);
    expect(prefs.recent).toEqual([{ id: 'ok', title: 'Bien' }]);
  });

  it('un almacenamiento bloqueado no rompe las operaciones', () => {
    vi.stubGlobal('localStorage', {
      getItem: () => {
        throw new Error('bloqueado');
      },
      setItem: () => {
        throw new Error('bloqueado');
      },
      clear: () => {
        throw new Error('bloqueado');
      },
    });

    try {
      const prefs = createLibraryPrefsStore();
      expect(() =>
        prefs.saveSearch({
          label: 'Rust',
          text: 'rust',
          categoryId: null,
          favoritesOnly: false,
          trashedOnly: false,
        }),
      ).not.toThrow();
      expect(() => prefs.recordRecent('1', 'Uno')).not.toThrow();
      expect(prefs.savedSearches).toHaveLength(1);
    } finally {
      vi.unstubAllGlobals();
    }
  });
});
