/**
 * Tests del store de vocabulario (RF-03/RF-04).
 *
 * Cubre la etiqueta legible de categorías (el `path` es de ids y no debe
 * llegar a la UI) y que la carga no se duplique cuando se pide en paralelo.
 */
import { beforeEach, describe, expect, it, vi } from 'vitest';

import type { CategoryDto } from '$lib/api/bindings';

const { categoryList, tagList } = vi.hoisted(() => ({
  categoryList: vi.fn<() => Promise<unknown>>(),
  tagList: vi.fn<() => Promise<unknown>>(),
}));

vi.mock('$lib/api/client', () => ({
  api: {
    prompt: { search: vi.fn() },
    category: { list: () => categoryList() },
    tag: { list: () => tagList() },
  },
}));

const { buildCategoryLabels, createTaxonomyStore } = await import('./taxonomy.svelte');

function category(id: string, name: string, path: string): CategoryDto {
  return { id, uuid: id, name, parentId: null, path, sortOrder: '0' };
}

describe('buildCategoryLabels', () => {
  it('compone la jerarquía con nombres, no con ids', () => {
    const labels = buildCategoryLabels([
      category('1', 'Desarrollo', '/1/'),
      category('3', 'Rust', '/1/3/'),
      category('4', 'Async', '/1/3/4/'),
    ]);

    expect(labels['1']).toBe('Desarrollo');
    expect(labels['3']).toBe('Desarrollo › Rust');
    expect(labels['4']).toBe('Desarrollo › Rust › Async');
  });

  it('omite ancestros desconocidos en vez de mostrar su id', () => {
    const labels = buildCategoryLabels([category('7', 'Huérfana', '/99/7/')]);

    expect(labels['7']).toBe('Huérfana');
  });
});

describe('store de vocabulario', () => {
  beforeEach(() => {
    categoryList.mockReset().mockResolvedValue({ ok: true, value: [] });
    tagList.mockReset().mockResolvedValue({ ok: true, value: [] });
  });

  it('las cargas concurrentes comparten una sola petición', async () => {
    const store = createTaxonomyStore();

    await Promise.all([store.load(), store.load()]);

    expect(categoryList).toHaveBeenCalledTimes(1);
    expect(tagList).toHaveBeenCalledTimes(1);
    expect(store.status).toBe('ready');
  });

  it('reload vuelve a pedir el vocabulario', async () => {
    const store = createTaxonomyStore();
    await store.load();

    await store.reload();

    expect(categoryList).toHaveBeenCalledTimes(2);
  });
});
