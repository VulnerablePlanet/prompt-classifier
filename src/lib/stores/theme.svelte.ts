/**
 * Preferencia de tema (Sistema, Claro u Oscuro).
 *
 * Aquí se resuelve qué tema toca y se publica en `<html data-theme>`; los
 * colores de cada uno viven solo en `app.css`. Es un dato local del
 * dispositivo (RNF-02), igual que el idioma.
 */
export type ThemePreference = 'system' | 'light' | 'dark';

export const THEME_PREFERENCES: readonly ThemePreference[] = ['system', 'light', 'dark'];
export const THEME_STORAGE_KEY = 'promptvault.theme';

const theme = $state<{ preference: ThemePreference }>({ preference: 'system' });

let systemDark: MediaQueryList | undefined;

function isThemePreference(value: unknown): value is ThemePreference {
  return THEME_PREFERENCES.some((entry) => entry === value);
}

function apply(): void {
  if (typeof document === 'undefined') return;
  const { preference } = theme;
  document.documentElement.dataset.theme =
    preference === 'system' ? (systemDark?.matches ? 'dark' : 'light') : preference;
}

export function getThemePreference(): ThemePreference {
  return theme.preference;
}

/** Cambia el tema en caliente y recuerda la elección en el dispositivo. */
export function setThemePreference(next: ThemePreference): void {
  theme.preference = next;
  apply();
  try {
    globalThis.localStorage?.setItem(THEME_STORAGE_KEY, next);
  } catch {
    // Almacenamiento bloqueado o lleno: la preferencia no persiste, el tema sí cambia.
  }
}

/** Restaura la preferencia; sin una válida, sigue al sistema y a sus cambios. */
export function initTheme(): void {
  let stored: unknown = null;
  try {
    stored = globalThis.localStorage?.getItem(THEME_STORAGE_KEY) ?? null;
  } catch {
    stored = null;
  }
  theme.preference = isThemePreference(stored) ? stored : 'system';

  systemDark?.removeEventListener('change', apply);
  systemDark = globalThis.matchMedia?.('(prefers-color-scheme: dark)');
  systemDark?.addEventListener('change', apply);
  apply();
}
