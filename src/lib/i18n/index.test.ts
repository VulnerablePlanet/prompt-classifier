/**
 * Tests del catálogo i18n (RNF-07).
 *
 * La invariante que importa: `t()` NUNCA devuelve `undefined`. La UI muestra
 * el resultado de `t()` directamente, así que una clave faltante se traduciría
 * en texto roto en pantalla.
 */
import { beforeEach, describe, expect, it } from 'vitest';

import en from './en.json';
import es from './es.json';
import { setLocale, t } from './index';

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

  it('mantiene ES y EN en paridad de claves', () => {
    // Si Rust emite un código nuevo y solo se agrega a un catálogo, el usuario
    // del otro idioma vería la clave cruda. Este test obliga a cerrarlo.
    expect(Object.keys(es).sort()).toEqual(Object.keys(en).sort());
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
      'storage.error',
      'storage.io',
      'app.tauri',
      'unexpected',
      'category.name.empty',
      'category.name.too_long',
      'category.duplicate',
      'category.parent.not_found',
      'category.id.invalid',
      'tag.name.empty',
      'tag.name.too_long',
      'tag.too_many',
      'prompt.id.invalid',
    ];

    for (const code of rustCodes) {
      expect(t(code), `falta la traducción de '${code}'`).not.toBe(code);
    }
  });
});
