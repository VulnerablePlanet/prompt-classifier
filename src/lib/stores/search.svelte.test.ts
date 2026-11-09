/**
 * Tests del store de búsqueda (CU-03).
 *
 * El caso central es la carrera: dos búsquedas en vuelo, la lenta de una
 * consulta vieja resolviendo después de la rápida de la nueva. Sin el
 * secuenciador, la vieja pisa los resultados y el usuario ve datos de una
 * búsqueda que ya dejó atrás.
 */
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import type { SearchHitDto } from '$lib/api/bindings';

const { searchApi } = vi.hoisted(() => ({
  searchApi: vi.fn<(query: unknown) => Promise<unknown>>(),
}));

vi.mock('$lib/api/client', () => ({
  api: {
    prompt: { search: (query: unknown) => searchApi(query) },
    category: { list: vi.fn() },
    tag: { list: vi.fn() },
  },
}));

const { createSearchStore } = await import('./search.svelte');

type Resultado = { ok: true; value: unknown } | { ok: false; error: unknown };

/** Promesa pendiente con `resolve` manual, para controlar el orden de llegada. */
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
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it('descarta la respuesta de una búsqueda obsoleta', async () => {
    const store = createSearchStore();
    const lenta = diferido();
    const rapida = diferido();
    searchApi.mockReturnValueOnce(lenta.promesa).mockReturnValueOnce(rapida.promesa);

    const primera = store.run();
    const segunda = store.run();

    // Llega primero la respuesta de la búsqueda MÁS NUEVA.
    rapida.resolver(exito(['nuevo']));
    await segunda;

    // Y después la de la vieja: no debe pisar nada.
    lenta.resolver(exito(['viejo']));
    await primera;

    expect(store.items.map((h) => h.title)).toEqual(['nuevo']);
    expect(store.status).toBe('idle');
  });

  it('un error obsoleto no ensucia el estado de la búsqueda vigente', async () => {
    const store = createSearchStore();
    const lenta = diferido();
    const rapida = diferido();
    searchApi.mockReturnValueOnce(lenta.promesa).mockReturnValueOnce(rapida.promesa);

    const primera = store.run();
    const segunda = store.run();

    rapida.resolver(exito(['nuevo']));
    await segunda;

    lenta.resolver(errorStorage());
    await primera;

    expect(store.status).toBe('idle');
    expect(store.errorCode).toBeNull();
  });

  it('sí propaga el error de la búsqueda vigente', async () => {
    const store = createSearchStore();
    searchApi.mockResolvedValueOnce(errorStorage());

    await store.run();

    expect(store.status).toBe('error');
    expect(store.errorCode).toBe('storage.error');
  });

  it('dispose impide que una búsqueda en vuelo escriba', async () => {
    const store = createSearchStore();
    const pendiente = diferido();
    searchApi.mockReturnValueOnce(pendiente.promesa);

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

    // Nada se dispara mientras el usuario sigue escribiendo, pero el store ya
    // se reporta ocupado para que la UI no anuncie "sin resultados".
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

  it('manda los contadores como texto y la consulta vacía como null', async () => {
    const store = createSearchStore();
    searchApi.mockResolvedValue(exito([]));

    await store.run();

    expect(searchApi).toHaveBeenCalledWith({
      text: null,
      limit: '50',
      offset: '0',
    });
  });

  describe('paginación', () => {
    it('loadMore no corre mientras hay una búsqueda pendiente', async () => {
      const store = createSearchStore();
      searchApi.mockResolvedValueOnce(exito(['a', 'b'], true));
      store.text = 'rust';
      await store.run();
      // El usuario sigue escribiendo: una página de "rust" ya no le sirve.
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
      await store.run();

      expect(store.hasMore).toBe(true);
      await store.loadMore();

      expect(searchApi).toHaveBeenLastCalledWith({ text: null, limit: '50', offset: '2' });
      expect(store.items.map((h) => h.title)).toEqual(['a', 'b', 'c']);
      expect(store.hasMore).toBe(false);
      expect(store.loadingMore).toBe(false);
    });

    it('no pide más páginas si el backend dice que no hay', async () => {
      const store = createSearchStore();
      searchApi.mockResolvedValueOnce(exito(['a'], false));
      await store.run();

      await store.loadMore();

      expect(searchApi).toHaveBeenCalledTimes(1);
    });

    it('un error al paginar conserva lo cargado y se reporta aparte', async () => {
      const store = createSearchStore();
      searchApi.mockResolvedValueOnce(exito(['a'], true)).mockResolvedValueOnce(errorStorage());
      await store.run();

      await store.loadMore();

      expect(store.items.map((h) => h.title)).toEqual(['a']);
      expect(store.status).toBe('idle');
      expect(store.moreErrorCode).toBe('storage.error');
      expect(store.hasMore).toBe(true);
    });

    it('una búsqueda nueva descarta la página que estaba en vuelo', async () => {
      const store = createSearchStore();
      const pagina = diferido();
      searchApi
        .mockResolvedValueOnce(exito(['a'], true))
        .mockReturnValueOnce(pagina.promesa)
        .mockResolvedValueOnce(exito(['nuevo'], false));
      await store.run();

      const enVuelo = store.loadMore();
      await store.run();
      pagina.resolver(exito(['vieja'], false));
      await enVuelo;

      expect(store.items.map((h) => h.title)).toEqual(['nuevo']);
    });
  });
});
