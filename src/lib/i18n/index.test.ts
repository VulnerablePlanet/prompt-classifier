/**
 * Tests del catálogo i18n (RNF-07).
 *
 * La invariante que importa: `t()` NUNCA devuelve `undefined`. La UI muestra
 * el resultado de `t()` directamente, así que una clave faltante se traduciría
 * en texto roto en pantalla.
 */
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import communityEn from './community.en.json';
import communityEs from './community.es.json';
import en from './en.json';
import es from './es.json';
import { formatDate, getLocale, initLocale, setLocale, t, tc } from './index';

describe('i18n', () => {
  beforeEach(() => {
    setLocale('es');
  });

  it('devuelve la traducción del idioma activo', () => {
    expect(t('ui.saved')).toBe(es['ui.saved']);

    setLocale('en');
    expect(t('ui.saved')).toBe(en['ui.saved']);
  });

  it('devuelve la clave misma cuando no existe en ningún catálogo', () => {
    expect(t('clave.inexistente')).toBe('clave.inexistente');
  });

  it('interpola variables en la plantilla', () => {
    expect(t('ui.results_many', { count: 7 })).toBe('7 resultados');
  });

  it('sustituye por cadena vacía una variable no informada', () => {
    expect(t('ui.results_many', {})).toBe(' resultados');
  });

  it('elige la forma singular o plural según el contador', () => {
    expect(tc('ui.results', 1)).toBe('1 resultado');
    expect(tc('ui.results', 0)).toBe('0 resultados');
    expect(tc('ui.results', 7)).toBe('7 resultados');
    // Los contadores llegan como texto desde la frontera IPC (D-07).
    expect(tc('ui.uses', '1')).toBe('1 uso');
    expect(tc('ui.uses', '12')).toBe('12 usos');
  });

  it('formatea fechas en el idioma de la app, no en el del sistema', () => {
    const iso = '2026-10-02T12:00:00Z';
    expect(formatDate(iso)).toBe(
      new Intl.DateTimeFormat('es', { dateStyle: 'medium' }).format(new Date(iso)),
    );

    setLocale('en');
    expect(formatDate(iso)).toBe(
      new Intl.DateTimeFormat('en', { dateStyle: 'medium' }).format(new Date(iso)),
    );
  });

  it('devuelve la entrada intacta si la fecha no es válida', () => {
    expect(formatDate('no-es-fecha')).toBe('no-es-fecha');
  });

  it('mantiene ES y EN en paridad de claves', () => {
    // Si Rust emite un código nuevo y solo se agrega a un catálogo, el usuario
    // del otro idioma vería la clave cruda. Este test obliga a cerrarlo.
    expect(Object.keys(es).sort()).toEqual(Object.keys(en).sort());
    expect(Object.keys(communityEs).sort()).toEqual(Object.keys(communityEn).sort());
  });

  it('cubre todos los códigos de error que Rust puede emitir hoy', () => {
    // Lista explícita (no derivada del código) para que agregar un código en
    // `errors.rs` sin traducirlo rompa este test y no al usuario.
    const rustCodes = [
      'prompt.body.empty',
      'prompt.body.too_large',
      'prompt.title.too_long',
      'category.not_found',
      'category.cycle',
      'category.insert.vanished',
      'storage.error',
      'storage.io',
      'app.tauri',
      'unexpected',
      'migration.path',
      'search.pagination',
      'category.name.empty',
      'category.name.too_long',
      'category.duplicate',
      'category.parent.not_found',
      'category.id.invalid',
      'tag.name.empty',
      'tag.name.too_long',
      'tag.too_many',
      'prompt.id.invalid',
      'sync.state_missing',
      'sync.payload_invalid',
      'validation.invalid',
      'validation.email',
      'validation.password',
      'auth.invalid_token',
      'auth.invalid_credentials',
      'auth.invalid_refresh',
      'auth.unauthorized',
      'auth.email_not_verified',
      'auth.locked',
      'community.not_found',
      'community.forbidden',
      'community.already_published',
      'community.publish_quota',
      'community.secure_storage',
      'community.unsupported_platform',
      'reports.target_not_found',
      'rate_limited',
      'request.too_large',
      'request.unsupported_media_type',
      'service.unavailable',
      'internal',
      'network.unreachable',
      'network.invalid_response',
    ];

    for (const code of rustCodes) {
      expect(t(code), `falta la traducción de '${code}'`).not.toBe(code);
    }
  });

  describe('preferencia de idioma', () => {
    let store: Map<string, string>;

    beforeEach(() => {
      store = new Map();
      vi.stubGlobal('localStorage', {
        getItem: (key: string) => store.get(key) ?? null,
        setItem: (key: string, value: string) => store.set(key, value),
      });
    });

    afterEach(() => {
      vi.unstubAllGlobals();
    });

    it('setLocale recuerda la elección', () => {
      setLocale('en');

      expect(store.get('promptvault.locale')).toBe('en');
    });

    it('initLocale restaura el idioma guardado', () => {
      store.set('promptvault.locale', 'en');

      initLocale();

      expect(getLocale()).toBe('en');
      expect(t('ui.saved')).toBe(en['ui.saved']);
    });

    it('initLocale ignora valores que no son un idioma soportado', () => {
      store.set('promptvault.locale', 'fr');

      initLocale();

      expect(getLocale()).toBe('es');
    });

    it('un almacenamiento bloqueado no rompe el cambio de idioma', () => {
      vi.stubGlobal('localStorage', {
        getItem: () => {
          throw new Error('bloqueado');
        },
        setItem: () => {
          throw new Error('bloqueado');
        },
      });

      expect(() => initLocale()).not.toThrow();
      setLocale('en');
      expect(getLocale()).toBe('en');
    });
  });
});
