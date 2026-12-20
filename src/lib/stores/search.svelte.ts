/**
 * Store de biblioteca y búsqueda con Runes (Svelte 5).
 *
 * Unifica la búsqueda FTS5 (`api.prompt.search`) con la navegación filtrada
 * (`api.prompt.list`) cuando no hay texto de consulta, operando siempre sobre
 * `Result` sin excepciones (D-19).
 */
import { api } from '$lib/api/client';
import type { SearchHitDto } from '$lib/api/bindings';

/** Debounce del CU-03 para no disparar queries por cada tecla. */
const DEBOUNCE_MS = 200;
/** Límite por página (debe coincidir con DEFAULT_LIMIT en Rust). */
const PAGE_SIZE = 50;

export function createSearchStore() {
  let text = $state('');
  let categoryId = $state<string | null>(null);
  let favoritesOnly = $state(false);
  let trashedOnly = $state(false);

  let items = $state<SearchHitDto[]>([]);
  let status = $state<'idle' | 'loading' | 'error'>('idle');
  let errorCode = $state<string | null>(null);
  let hasMore = $state(false);
  let loadingMore = $state(false);
  let moreErrorCode = $state<string | null>(null);

  /** Parámetros efectivos de las páginas cargadas. */
  let activeQuery: string | null = null;
  let activeCategoryId: string | null = null;
  let activeFavoritesOnly = false;
  let activeTrashedOnly = false;

  let debounce: ReturnType<typeof setTimeout> | undefined;
  let sequence = 0;
  let disposed = false;

  function fetchPage(
    query: string | null,
    catId: string | null,
    favOnly: boolean,
    trashOnly: boolean,
    offset: number,
  ) {
    if (query !== null && query.trim().length > 0 && !trashOnly && !favOnly && catId === null) {
      return api.prompt.search({
        text: query,
        limit: String(PAGE_SIZE),
        offset: String(offset),
      });
    }

    // Si hay texto Y filtros activos (o si no hay texto), usamos `list` cuando
    // el texto está vacío; si hay texto + filtros, `search` sigue siendo el
    // motor FTS5 principal.
    if (query !== null && query.trim().length > 0) {
      return api.prompt.search({
        text: query,
        limit: String(PAGE_SIZE),
        offset: String(offset),
      });
    }

    return api.prompt.list({
      categoryId: catId,
      favoritesOnly: favOnly,
      trashedOnly: trashOnly,
      limit: String(PAGE_SIZE),
      offset: String(offset),
    });
  }

  async function run(): Promise<void> {
    const mine = (sequence += 1);
    status = 'loading';
    errorCode = null;
    moreErrorCode = null;
    loadingMore = false;
    activeQuery = text || null;
    activeCategoryId = categoryId;
    activeFavoritesOnly = favoritesOnly;
    activeTrashedOnly = trashedOnly;

    const result = await fetchPage(
      activeQuery,
      activeCategoryId,
      activeFavoritesOnly,
      activeTrashedOnly,
      0,
    );

    if (mine !== sequence || disposed) {
      return;
    }

    if (result.ok) {
      items = result.value.items;
      hasMore = result.value.hasMore;
      status = 'idle';
    } else {
      items = [];
      hasMore = false;
      errorCode = result.error.code;
      status = 'error';
    }
  }

  async function loadMore(): Promise<void> {
    if (!hasMore || loadingMore || status !== 'idle' || disposed) {
      return;
    }
    const mine = sequence;
    loadingMore = true;
    moreErrorCode = null;

    const result = await fetchPage(
      activeQuery,
      activeCategoryId,
      activeFavoritesOnly,
      activeTrashedOnly,
      items.length,
    );

    if (mine !== sequence || disposed) {
      return;
    }
    loadingMore = false;

    if (result.ok) {
      // eslint-disable-next-line svelte/prefer-svelte-reactivity
      const seen = new Set(items.map((hit) => hit.id));
      items = [...items, ...result.value.items.filter((hit) => !seen.has(hit.id))];
      hasMore = result.value.hasMore;
    } else {
      moreErrorCode = result.error.code;
    }
  }

  function schedule(): void {
    clearTimeout(debounce);
    if (!disposed) {
      status = 'loading';
      errorCode = null;
    }
    debounce = setTimeout(() => {
      void run();
    }, DEBOUNCE_MS);
  }

  /** Aplica una búsqueda guardada de una vez: un solo fetch, sin carrera. */
  function apply(filters: {
    text: string;
    categoryId: string | null;
    favoritesOnly: boolean;
    trashedOnly: boolean;
  }): void {
    clearTimeout(debounce);
    text = filters.text;
    categoryId = filters.categoryId;
    favoritesOnly = filters.favoritesOnly;
    trashedOnly = filters.trashedOnly;
    void run();
  }

  function dispose(): void {
    disposed = true;
    clearTimeout(debounce);
  }

  return {
    get text(): string {
      return text;
    },
    set text(next: string) {
      text = next;
      schedule();
    },
    get categoryId(): string | null {
      return categoryId;
    },
    set categoryId(next: string | null) {
      categoryId = next;
      void run();
    },
    get favoritesOnly(): boolean {
      return favoritesOnly;
    },
    set favoritesOnly(next: boolean) {
      favoritesOnly = next;
      void run();
    },
    get trashedOnly(): boolean {
      return trashedOnly;
    },
    set trashedOnly(next: boolean) {
      trashedOnly = next;
      void run();
    },
    get items(): SearchHitDto[] {
      return items;
    },
    get status(): 'idle' | 'loading' | 'error' {
      return status;
    },
    get errorCode(): string | null {
      return errorCode;
    },
    get hasResults(): boolean {
      return items.length > 0;
    },
    get hasMore(): boolean {
      return hasMore;
    },
    get loadingMore(): boolean {
      return loadingMore;
    },
    get moreErrorCode(): string | null {
      return moreErrorCode;
    },
    run,
    apply,
    loadMore,
    dispose,
  };
}
