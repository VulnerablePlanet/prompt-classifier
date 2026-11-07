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
import { formatDate, setLocale, t, tc } from './index';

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
