/**
 * Preferencias locales de la biblioteca: búsquedas guardadas y prompts
 * recientes (Fase 1).
 *
 * Viven solo en `localStorage` del dispositivo (RNF-02): no se sincronizan ni
 * salen a la red en modo local. Todo parseo es defensivo: un almacenamiento
 * corrupto o bloqueado nunca rompe el arranque de la app.
 */
import type { IdString } from '$lib/api/bindings';

export interface SavedSearch {
  id: string;
  label: string;
  text: string;
  categoryId: IdString | null;
  favoritesOnly: boolean;
  trashedOnly: boolean;
}

export interface RecentPrompt {
  id: IdString;
  title: string;
}

export interface SaveSearchInput {
  label: string;
  text: string;
  categoryId: IdString | null;
  favoritesOnly: boolean;
  trashedOnly: boolean;
}

export const SAVED_SEARCHES_STORAGE_KEY = 'promptvault.library.savedSearches';
export const RECENT_PROMPTS_STORAGE_KEY = 'promptvault.library.recent';
export const MAX_SAVED_SEARCHES = 8;
export const MAX_RECENT = 6;

function readStored(key: string): string | null {
  try {
    return globalThis.localStorage?.getItem(key) ?? null;
  } catch {
    return null;
  }
}

function writeStored(key: string, value: unknown): void {
  try {
    globalThis.localStorage?.setItem(key, JSON.stringify(value));
  } catch {
    // Almacenamiento bloqueado o lleno: la preferencia no persiste, la UI sí.
  }
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null;
}

function isSavedSearch(value: unknown): value is SavedSearch {
  return (
    isRecord(value) &&
    typeof value.id === 'string' &&
    typeof value.label === 'string' &&
    typeof value.text === 'string' &&
    (typeof value.categoryId === 'string' || value.categoryId === null) &&
    typeof value.favoritesOnly === 'boolean' &&
    typeof value.trashedOnly === 'boolean'
  );
}

function isRecentPrompt(value: unknown): value is RecentPrompt {
  return (
    isRecord(value) &&
    typeof value.id === 'string' &&
    value.id.length > 0 &&
    typeof value.title === 'string'
  );
}

function loadList<T>(key: string, guard: (value: unknown) => value is T, limit: number): T[] {
  const raw = readStored(key);
  if (raw === null) return [];
  try {
    const parsed: unknown = JSON.parse(raw);
    if (!Array.isArray(parsed)) return [];
    return parsed.filter(guard).slice(0, limit);
  } catch {
    return [];
  }
}

function newId(): string {
  if (typeof crypto !== 'undefined' && typeof crypto.randomUUID === 'function') {
    return crypto.randomUUID();
  }
  return `saved-${Date.now()}-${Math.random().toString(36).slice(2)}`;
}

function sameCriteria(
  entry: Pick<SavedSearch, 'text' | 'categoryId' | 'favoritesOnly' | 'trashedOnly'>,
  candidate: Pick<SavedSearch, 'text' | 'categoryId' | 'favoritesOnly' | 'trashedOnly'>,
): boolean {
  return (
    entry.text === candidate.text &&
    entry.categoryId === candidate.categoryId &&
    entry.favoritesOnly === candidate.favoritesOnly &&
    entry.trashedOnly === candidate.trashedOnly
  );
}

export function createLibraryPrefsStore() {
  let savedSearches = $state<SavedSearch[]>(
    loadList(SAVED_SEARCHES_STORAGE_KEY, isSavedSearch, MAX_SAVED_SEARCHES),
  );
  let recent = $state<RecentPrompt[]>(
    loadList(RECENT_PROMPTS_STORAGE_KEY, isRecentPrompt, MAX_RECENT),
  );

  /**
   * Guarda la búsqueda actual al frente. Devuelve `false` si no hay criterios
   * (texto, categoría, favoritos o papelera). Si ya existía con los mismos
   * criterios, actualiza su etiqueta y la mueve al frente en vez de duplicarla.
   */
  function saveSearch(input: SaveSearchInput): boolean {
    const text = input.text.trim();
    const criteria = {
      text,
      categoryId: input.categoryId,
      favoritesOnly: input.favoritesOnly,
      trashedOnly: input.trashedOnly,
    };
    if (!text && criteria.categoryId === null && !criteria.favoritesOnly && !criteria.trashedOnly) {
      return false;
    }
    const label = input.label.trim() || text || 'Búsqueda';
    const entry: SavedSearch = { id: newId(), label, ...criteria };
    savedSearches = [
      entry,
      ...savedSearches.filter((existing) => !sameCriteria(existing, criteria)),
    ].slice(0, MAX_SAVED_SEARCHES);
    writeStored(SAVED_SEARCHES_STORAGE_KEY, savedSearches);
    return true;
  }

  function removeSearch(id: string): void {
    savedSearches = savedSearches.filter((entry) => entry.id !== id);
    writeStored(SAVED_SEARCHES_STORAGE_KEY, savedSearches);
  }

  /** Mueve el prompt al frente de recientes (sin duplicados, con tope). */
  function recordRecent(id: IdString, title: string): void {
    if (!id) return;
    const normalizedTitle = title.trim() || id;
    recent = [{ id, title: normalizedTitle }, ...recent.filter((entry) => entry.id !== id)].slice(
      0,
      MAX_RECENT,
    );
    writeStored(RECENT_PROMPTS_STORAGE_KEY, recent);
  }

  /** Olvida un prompt que ya no existe: su acceso directo solo daría error. */
  function forgetRecent(id: IdString): void {
    if (!recent.some((entry) => entry.id === id)) return;
    recent = recent.filter((entry) => entry.id !== id);
    writeStored(RECENT_PROMPTS_STORAGE_KEY, recent);
  }

  return {
    get savedSearches(): SavedSearch[] {
      return savedSearches;
    },
    get recent(): RecentPrompt[] {
      return recent;
    },
    saveSearch,
    removeSearch,
    recordRecent,
    forgetRecent,
  };
}
