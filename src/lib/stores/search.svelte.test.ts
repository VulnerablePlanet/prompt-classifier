/**
 * Tests del store de biblioteca y búsqueda (CU-03 / H-02).
 *
 * El caso central es la carrera: dos consultas en vuelo, la lenta de una
 * consulta vieja resolviendo después de la rápida de la nueva.
 */
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import type { SearchHitDto } from '$lib/api/bindings';

const { searchApi, listApi } = vi.hoisted(() => ({
  searchApi: vi.fn<(query: unknown) => Promise<unknown>>(),
  listApi: vi.fn<(query: unknown) => Promise<unknown>>(),
}));

vi.mock('$lib/api/client', () => ({
  api: {
    prompt: {
      search: (query: unknown) => searchApi(query),
      list: (query: unknown) => listApi(query),
    },
    category: { list: vi.fn() },
    tag: { list: vi.fn() },
  },
}));

const { createSearchStore } = await import('./search.svelte');

type Resultado = { ok: true; value: unknown } | { ok: false; error: unknown };

function diferido() {
  let resolver!: (valor: Resultado) => void;
  const promesa = new Promise<Resultado>((resolve) => {
    resolver = resolve;
  });
  return { promesa, resolver };
}

function exito(titulos: string[], hasMore = false): Resultado {
  return {
    ok: true,
    value: {
      items: titulos.map(hit),
      hasMore,
    },
  };
}

function hit(title: string): SearchHitDto {
  return {
    id: title,
    title,
    excerpt: [],
    isFavorite: false,
    useCount: '0',
    updatedAt: '2026-01-01T00:00:00.000Z',
  };
}

function errorStorage(): Resultado {
  return {
    ok: false,
    error: { kind: 'storage', code: 'storage.error', message: 'sin base', field: null },
  };
}

describe('store de búsqueda', () => {
  beforeEach(() => {
    searchApi.mockReset();
    listApi.mockReset().mockResolvedValue(exito([]));
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it('descarta la respuesta de una búsqueda obsoleta', async () => {
    const store = createSearchStore();
    const lenta = diferido();
    const rapida = diferido();
    searchApi.mockReturnValueOnce(lenta.promesa).mockReturnValueOnce(rapida.promesa);
    store.text = 'rust';

    const primera = store.run();
    const segunda = store.run();

    rapida.resolver(exito(['nuevo']));
    await segunda;

    lenta.resolver(exito(['viejo']));
    await primera;

    expect(store.items.map((h) => h.title)).toEqual(['nuevo']);
    expect(store.status).toBe('idle');
    store.dispose();
  });

  it('un error obsoleto no ensucia el estado de la búsqueda vigente', async () => {
    const store = createSearchStore();
    const lenta = diferido();
    const rapida = diferido();
    searchApi.mockReturnValueOnce(lenta.promesa).mockReturnValueOnce(rapida.promesa);
    store.text = 'rust';

    const primera = store.run();
    const segunda = store.run();

    rapida.resolver(exito(['nuevo']));
    await segunda;

    lenta.resolver(errorStorage());
    await primera;

    expect(store.status).toBe('idle');
    expect(store.errorCode).toBeNull();
    store.dispose();
  });

  it('sí propaga el error de la búsqueda vigente', async () => {
    const store = createSearchStore();
    searchApi.mockResolvedValueOnce(errorStorage());
    store.text = 'rust';

    await store.run();

    expect(store.status).toBe('error');
    expect(store.errorCode).toBe('storage.error');
    store.dispose();
  });

  it('dispose impide que una búsqueda en vuelo escriba', async () => {
    const store = createSearchStore();
    const pendiente = diferido();
    searchApi.mockReturnValueOnce(pendiente.promesa);
    store.text = 'rust';

    const enVuelo = store.run();
    store.dispose();
    pendiente.resolver(exito(['tarde']));
    await enVuelo;

    expect(store.items).toEqual([]);
  });

  it('el debounce agrupa las teclas en una sola búsqueda', async () => {
    vi.useFakeTimers();
    const store = createSearchStore();
    searchApi.mockResolvedValue(exito([]));

    store.text = 'r';
    store.text = 'ru';
    store.text = 'rus';

    expect(searchApi).not.toHaveBeenCalled();
    expect(store.status).toBe('loading');

    await vi.advanceTimersByTimeAsync(200);

    expect(searchApi).toHaveBeenCalledTimes(1);
    expect(searchApi).toHaveBeenCalledWith(expect.objectContaining({ text: 'rus' }));
  });

  it('dispose cancela el debounce pendiente', async () => {
    vi.useFakeTimers();
    const store = createSearchStore();
    searchApi.mockResolvedValue(exito([]));

    store.text = 'rust';
    store.dispose();
    await vi.advanceTimersByTimeAsync(500);

    expect(searchApi).not.toHaveBeenCalled();
  });

  it('manda los contadores como texto cuando consulta texto FTS5', async () => {
    const store = createSearchStore();
    searchApi.mockResolvedValue(exito([]));
    store.text = 'rust';

    await store.run();

    expect(searchApi).toHaveBeenCalledWith({
      text: 'rust',
      limit: '50',
      offset: '0',
    });
    store.dispose();
  });

  it('lista la biblioteca con filtros cuando no hay texto de búsqueda', async () => {
    listApi.mockResolvedValue(exito(['uno']));
    const store = createSearchStore();

    store.categoryId = '3';
    await Promise.resolve();
    await Promise.resolve();

    expect(listApi).toHaveBeenCalledWith({
      categoryId: '3',
      favoritesOnly: false,
      trashedOnly: false,
      limit: '50',
      offset: '0',
    });
    expect(store.items.map((item) => item.title)).toEqual(['uno']);
  });

  describe('paginación', () => {
    it('loadMore no corre mientras hay una búsqueda pendiente', async () => {
      const store = createSearchStore();
      searchApi.mockResolvedValueOnce(exito(['a', 'b'], true));
      store.text = 'rust';
      await store.run();
      store.text = 'rust async';
      await store.loadMore();
      expect(searchApi).toHaveBeenCalledTimes(1);

      store.dispose();
    });

    it('agrega la página, actualiza hasMore y descarta duplicados', async () => {
      const store = createSearchStore();
      searchApi
        .mockResolvedValueOnce(exito(['a', 'b'], true))
        .mockResolvedValueOnce(exito(['b', 'c'], false));
      store.text = 'rust';
      await store.run();

      expect(store.hasMore).toBe(true);
      await store.loadMore();

      expect(searchApi).toHaveBeenLastCalledWith({ text: 'rust', limit: '50', offset: '2' });
      expect(store.items.map((h) => h.title)).toEqual(['a', 'b', 'c']);
      expect(store.hasMore).toBe(false);
      expect(store.loadingMore).toBe(false);
      store.dispose();
    });

    it('no pide más páginas si el backend dice que no hay', async () => {
      const store = createSearchStore();
      searchApi.mockResolvedValueOnce(exito(['a'], false));
      store.text = 'rust';
      await store.run();

      await store.loadMore();

      expect(searchApi).toHaveBeenCalledTimes(1);
      store.dispose();
    });

    it('un error al paginar conserva lo cargado y se reporta aparte', async () => {
      const store = createSearchStore();
      searchApi.mockResolvedValueOnce(exito(['a'], true)).mockResolvedValueOnce(errorStorage());
      store.text = 'rust';
      await store.run();

      await store.loadMore();

      expect(store.items.map((h) => h.title)).toEqual(['a']);
      expect(store.status).toBe('idle');
      expect(store.moreErrorCode).toBe('storage.error');
      expect(store.hasMore).toBe(true);
      store.dispose();
    });

    it('una búsqueda nueva descarta la página que estaba en vuelo', async () => {
      const store = createSearchStore();
      const pagina = diferido();
      searchApi
        .mockResolvedValueOnce(exito(['a'], true))
        .mockReturnValueOnce(pagina.promesa)
        .mockResolvedValueOnce(exito(['nuevo'], false));
      store.text = 'rust';
      await store.run();

      const enVuelo = store.loadMore();
      await store.run();
      pagina.resolver(exito(['vieja'], false));
      await enVuelo;

      expect(store.items.map((h) => h.title)).toEqual(['nuevo']);
      store.dispose();
    });
  });

  describe('refresco tras una acción', () => {
    const pagina = (desde: number, cuantos: number, hasMore: boolean) =>
      exito(
        Array.from({ length: cuantos }, (_, i) => `p${desde + i}`),
        hasMore,
      );

    it('conserva las páginas cargadas sin pasar por "loading"', async () => {
      const store = createSearchStore();
      listApi
        .mockResolvedValueOnce(pagina(0, 50, true))
        .mockResolvedValueOnce(pagina(50, 50, true))
        .mockResolvedValueOnce(pagina(0, 100, true));
      await store.run();
      await store.loadMore();

      const enVuelo = store.refresh();
      expect(store.status).toBe('idle');
      expect(store.items).toHaveLength(100);
      await enVuelo;

      expect(store.items).toHaveLength(100);
      expect(store.hasMore).toBe(true);
      expect(listApi).toHaveBeenLastCalledWith(
        expect.objectContaining({ limit: '100', offset: '0' }),
      );
      store.dispose();
    });

    it('trocea por encima del máximo del núcleo (200)', async () => {
      const store = createSearchStore();
      listApi.mockResolvedValueOnce(pagina(0, 50, true));
      await store.run();
      for (let desde = 50; desde < 250; desde += 50) {
        listApi.mockResolvedValueOnce(pagina(desde, 50, true));
        await store.loadMore();
      }
      listApi
        .mockResolvedValueOnce(pagina(0, 200, true))
        .mockResolvedValueOnce(pagina(200, 49, false));

      await store.refresh();

      expect(listApi).toHaveBeenNthCalledWith(
        6,
        expect.objectContaining({ limit: '200', offset: '0' }),
      );
      expect(listApi).toHaveBeenNthCalledWith(
        7,
        expect.objectContaining({ limit: '50', offset: '200' }),
      );
      expect(store.items).toHaveLength(249);
      expect(store.hasMore).toBe(false);
      store.dispose();
    });

    it('una búsqueda nueva descarta el refresco en vuelo', async () => {
      const store = createSearchStore();
      const lento = diferido();
      listApi.mockResolvedValueOnce(exito(['a'])).mockReturnValueOnce(lento.promesa);
      await store.run();
      const enVuelo = store.refresh();
      searchApi.mockResolvedValueOnce(exito(['nuevo']));
      store.text = 'rust';
      await store.run();

      lento.resolver(exito(['viejo']));
      await enVuelo;

      expect(store.items.map((h) => h.title)).toEqual(['nuevo']);
      store.dispose();
    });

    it('si falla, expone el código de error', async () => {
      const store = createSearchStore();
      listApi.mockResolvedValueOnce(exito(['a'])).mockResolvedValueOnce(errorStorage());
      await store.run();

      await store.refresh();

      expect(store.status).toBe('error');
      expect(store.errorCode).toBe('storage.error');
      store.dispose();
    });
  });
});
