/**
 * i18n mínimo (RNF-07). Las claves son los códigos estables de error de Rust
 * más cadenas de UI; el fallback siempre es la clave misma (nunca se rompe).
 */
import es from './es.json';
import en from './en.json';

const catalogs: Record<Locale, Record<string, string>> = { es, en };

export type Locale = 'es' | 'en';

let locale: Locale = 'es';

export function setLocale(next: Locale): void {
  locale = next;
}

export function getLocale(): Locale {
  return locale;
}

/** Traduce una clave. Si no existe, devuelve la clave (legible y rastreable). */
export function t(key: string, vars?: Record<string, string | number>): string {
  const catalog = catalogs[locale];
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
  let formatter = dateFormatters.get(locale);
  if (!formatter) {
    formatter = new Intl.DateTimeFormat(locale, { dateStyle: 'medium' });
    dateFormatters.set(locale, formatter);
  }
  return formatter.format(date);
}
