import { describe, expect, it } from 'vitest';

import { parseTags, promptFieldForError } from './prompt-form';

describe('parseTags', () => {
  it('recorta espacios y descarta huecos', () => {
    expect(parseTags(' rust, ,tokio ,')).toEqual(['rust', 'tokio']);
    expect(parseTags('')).toEqual([]);
  });
});

describe('promptFieldForError', () => {
  it.each([
    ['prompt.title.too_long', 'title', 'title'],
    ['prompt.body.empty', 'body', 'body'],
    ['tag.too_many', 'tags', 'tags'],
    // El núcleo informa `field: "name"` para etiquetas y categorías.
    ['tag.name.too_long', 'name', 'tags'],
    ['category.not_found', null, 'category'],
    ['storage.error', null, null],
    ['prompt.id.invalid', 'id', null],
  ])('%s (%s) → %s', (code, field, expected) => {
    expect(promptFieldForError({ code, field })).toBe(expected);
  });
});
