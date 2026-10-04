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

/** Traduce una clave. Si no existe, devuelve la clave (legible y rastreable). */
export function t(key: string, vars?: Record<string, string | number>): string {
  const catalog = catalogs[locale];
  const fallback = catalogs.en;
  const template = catalog[key] ?? fallback[key] ?? key;
  if (!vars) return template;
  return template.replace(/\{(\w+)\}/g, (_match: string, name: string) => String(vars[name] ?? ''));
}
