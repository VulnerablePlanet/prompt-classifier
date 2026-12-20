import { describe, expect, it } from 'vitest';

import { compilePrompt, extractVariables } from './variables';

describe('variables de plantilla', () => {
  it('extrae variables únicas en orden de aparición', () => {
    expect(extractVariables('Hola {{tema}}, explica {{ publico }} sobre {{tema}}.')).toEqual([
      'tema',
      'publico',
    ]);
  });

  it('admite nombres unicode, dígitos, guiones y puntos', () => {
    expect(extractVariables('{{público}} {{tema_1}} {{tono-formal}} {{a.b}}')).toEqual([
      'público',
      'tema_1',
      'tono-formal',
      'a.b',
    ]);
  });

  it('ignora llaves simples, nombres inválidos y saltos de línea', () => {
    expect(extractVariables('{tema} {{}} {{1mal}} {{a\nb}} texto')).toEqual([]);
  });

  it('sin cuerpo no hay variables', () => {
    expect(extractVariables('')).toEqual([]);
  });
});

describe('compilePrompt', () => {
  it('sustituye las variables informadas y respeta las que faltan', () => {
    const template = 'Eres {{rol}} sobre {{tema}}.';
    expect(compilePrompt(template, { rol: 'arquitecto' })).toBe('Eres arquitecto sobre {{tema}}.');
  });

  it('un valor vacío informado sí reemplaza la variable', () => {
    expect(compilePrompt('A={{a}}; B={{b}}', { a: '', b: 'dos' })).toBe('A=; B=dos');
  });

  it('no interpreta caracteres especiales del reemplazo', () => {
    expect(compilePrompt('{{x}}', { x: '$$ $& $1' })).toBe('$$ $& $1');
  });

  it('reemplaza todas las apariciones y normaliza espacios del marcador', () => {
    expect(compilePrompt('{{ nombre }} y {{nombre}}', { nombre: 'Ana' })).toBe('Ana y Ana');
  });
});
