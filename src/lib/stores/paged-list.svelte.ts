/**
 * Lista remota paginada por cursor. Una recarga invalida lo que estuviera en
 * vuelo, y una página repetida nunca duplica elementos.
 */
import type { AppError } from '$lib/api/bindings';
import type { Result } from '$lib/api/result';

interface Page<T> {
  items: T[];
  nextCursor: string | null;
}

export function createPagedList<T extends { id: string }>(
  fetchPage: (cursor: string | null) => Promise<Result<Page<T>, AppError>>,
  onError: (error: AppError) => void = () => undefined,
) {
  let items = $state<T[]>([]);
  let status = $state<'idle' | 'loading' | 'ready' | 'error'>('idle');
  let errorCode = $state<string | null>(null);
  let cursor = $state<string | null>(null);
  let loadingMore = $state(false);
  let moreErrorCode = $state<string | null>(null);
  let sequence = 0;

  async function load(): Promise<void> {
    const current = ++sequence;
    status = 'loading';
    errorCode = null;
    moreErrorCode = null;
    loadingMore = false;
    const res = await fetchPage(null);
    if (current !== sequence) return;
    if (!res.ok) {
      items = [];
      cursor = null;
      errorCode = res.error.code;
      status = 'error';
      onError(res.error);
      return;
    }
    items = res.value.items;
    cursor = res.value.nextCursor;
    status = 'ready';
  }

  async function loadMore(): Promise<void> {
    if (cursor === null || loadingMore || status !== 'ready') return;
    const current = sequence;
    loadingMore = true;
    moreErrorCode = null;
    const res = await fetchPage(cursor);
    if (current !== sequence) return;
    loadingMore = false;
    if (!res.ok) {
      moreErrorCode = res.error.code;
      onError(res.error);
      return;
    }
    const known = items.map((item) => item.id);
    items = [...items, ...res.value.items.filter((item) => !known.includes(item.id))];
    cursor = res.value.nextCursor;
  }

  function reset(): void {
    sequence += 1;
    items = [];
    status = 'idle';
    errorCode = null;
    cursor = null;
    loadingMore = false;
    moreErrorCode = null;
  }

  return {
    get items() {
      return items;
    },
    get status() {
      return status;
    },
    get errorCode() {
      return errorCode;
    },
    get hasMore() {
      return cursor !== null;
    },
    get loadingMore() {
      return loadingMore;
    },
    get moreErrorCode() {
      return moreErrorCode;
    },
    load,
    loadMore,
    reset,
    /** Actualiza los elementos ya cargados sin volver a pedirlos. */
    update(change: (item: T) => T): void {
      items = items.map(change);
    },
    remove(id: string): void {
      items = items.filter((item) => item.id !== id);
    },
  };
}

export type PagedList<T extends { id: string }> = ReturnType<typeof createPagedList<T>>;
