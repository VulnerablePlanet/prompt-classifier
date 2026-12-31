/**
 * i18n mínimo (RNF-07). Las claves son los códigos estables de error de Rust
 * más cadenas de UI; el fallback siempre es la clave misma (nunca se rompe).
 */
import { COMMUNITY_BUILD } from '$lib/config/features';
import communityEn from './community.en.json';
import communityEs from './community.es.json';
import en from './en.json';
import es from './es.json';
import { locale } from './locale.svelte';

// Los textos de Comunidad solo viajan en su build (ADR-039).
const catalogs: Record<Locale, Record<string, string>> = COMMUNITY_BUILD
  ? { es: { ...es, ...communityEs }, en: { ...en, ...communityEn } }
  : { es, en };

export type Locale = 'es' | 'en';

/** Idiomas disponibles con su nombre en el propio idioma (endónimo). */
export const LOCALES: readonly { code: Locale; name: string }[] = [
  { code: 'es', name: 'Español' },
  { code: 'en', name: 'English' },
];

/** Clave de la preferencia de idioma: dato local del dispositivo (RNF-02). */
const STORAGE_KEY = 'promptvault.locale';

function isLocale(value: unknown): value is Locale {
  return LOCALES.some((entry) => entry.code === value);
}

/**
 * Cambia el idioma de la UI en caliente: todo `t()` en pantalla se repinta.
 * También sincroniza `<html lang>` (lectores de pantalla, separación silábica)
 * y recuerda la elección en el dispositivo.
 */
export function setLocale(next: Locale): void {
  locale.current = next;
  if (typeof document !== 'undefined') {
    document.documentElement.lang = next;
  }
  try {
    globalThis.localStorage?.setItem(STORAGE_KEY, next);
  } catch {
    // Almacenamiento bloqueado o lleno: la preferencia no persiste, la UI sí cambia.
  }
}

export function getLocale(): Locale {
  return locale.current;
}

/** Restaura el idioma guardado; si no hay uno válido, se queda en español. */
export function initLocale(): void {
  let stored: unknown = null;
  try {
    stored = globalThis.localStorage?.getItem(STORAGE_KEY) ?? null;
  } catch {
    stored = null;
  }
  setLocale(isLocale(stored) ? stored : locale.current);
}

/** Traduce una clave. Si no existe, devuelve la clave (legible y rastreable). */
export function t(key: string, vars?: Record<string, string | number>): string {
  const catalog = catalogs[locale.current];
  const fallback = catalogs.en;
  const template = catalog[key] ?? fallback[key] ?? key;
  if (!vars) return template;
  return template.replace(/\{(\w+)\}/g, (_match: string, name: string) => String(vars[name] ?? ''));
}

/**
 * Traduce con plural: elige `<base>_one` cuando `count` es 1 y `<base>_many`
 * en el resto de casos, e interpola `{count}`. ES y EN solo distinguen esas dos
 * formas; si se agrega un idioma con más, este es el único punto a cambiar.
 *
 * Acepta `string` porque los contadores cruzan la frontera IPC como texto (D-07).
 */
export function tc(base: string, count: number | string): string {
  const value = Number(count);
  return t(value === 1 ? `${base}_one` : `${base}_many`, { count: value });
}

/** Formateadores cacheados por idioma: crear un `Intl.DateTimeFormat` es caro. */
const dateFormatters = new Map<Locale, Intl.DateTimeFormat>();

/**
 * Fecha corta en el idioma de la app (no en el del sistema). Devuelve la
 * entrada sin tocar si no es una fecha válida, para no pintar "Invalid Date".
 */
export function formatDate(iso: string): string {
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return iso;
  const current = locale.current;
  let formatter = dateFormatters.get(current);
  if (!formatter) {
    formatter = new Intl.DateTimeFormat(current, { dateStyle: 'medium' });
    dateFormatters.set(current, formatter);
  }
  return formatter.format(date);
}
