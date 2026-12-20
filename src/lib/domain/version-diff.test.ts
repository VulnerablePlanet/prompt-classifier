import { describe, expect, it } from 'vitest';

import { diffLines, diffStats, versionKindKey } from './version-diff';

describe('diffLines', () => {
  it('mantiene iguales y marca eliminadas y agregadas en orden', () => {
    const lines = diffLines('a\nb\nc', 'a\nx\nc');

    expect(lines).toEqual([
      { type: 'same', text: 'a' },
      { type: 'removed', text: 'b' },
      { type: 'added', text: 'x' },
      { type: 'same', text: 'c' },
    ]);
  });

  it('textos vacíos se tratan sin líneas fantasma', () => {
    expect(diffLines('', 'nuevo')).toEqual([{ type: 'added', text: 'nuevo' }]);
    expect(diffLines('viejo', '')).toEqual([{ type: 'removed', text: 'viejo' }]);
    expect(diffLines('', '')).toEqual([]);
  });

  it('resuelve prefijo y sufijo comunes con cambios en el medio', () => {
    const lines = diffLines('a\nb\nc\nd', 'a\nb\nx\nd');

    expect(lines).toEqual([
      { type: 'same', text: 'a' },
      { type: 'same', text: 'b' },
      { type: 'removed', text: 'c' },
      { type: 'added', text: 'x' },
      { type: 'same', text: 'd' },
    ]);
  });

  it('agregar líneas al final no marca todo el texto como cambiado', () => {
    const lines = diffLines('uno\ndos', 'uno\ndos\ntres');

    expect(lines).toEqual([
      { type: 'same', text: 'uno' },
      { type: 'same', text: 'dos' },
      { type: 'added', text: 'tres' },
    ]);
  });

  it('soporta textos grandes idénticos sin degradar el proceso', () => {
    const large = Array.from({ length: 5000 }, (_, index) => `línea ${index}`).join('\n');

    const lines = diffLines(large, large);

    expect(lines).toHaveLength(5000);
    expect(lines.every((line) => line.type === 'same')).toBe(true);
  });
});

describe('diffStats', () => {
  it('cuenta agregadas y eliminadas, ignorando iguales', () => {
    const stats = diffStats([
      { type: 'same', text: 'a' },
      { type: 'removed', text: 'b' },
      { type: 'added', text: 'x' },
      { type: 'added', text: 'y' },
    ]);

    expect(stats).toEqual({ added: 2, removed: 1 });
  });
});

describe('versionKindKey', () => {
  it('mapea los tipos de cambio del núcleo a claves i18n', () => {
    expect(versionKindKey('initial')).toBe('version.kind.initial');
    expect(versionKindKey('edit')).toBe('version.kind.edit');
    expect(versionKindKey('restore')).toBe('version.kind.restore');
    expect(versionKindKey('import')).toBe('version.kind.import');
  });

  it('un tipo desconocido no inventa una clave', () => {
    expect(versionKindKey('otro')).toBeNull();
  });
});
