/**
 * Store del vocabulario (categorías + tags) con Runes (Svelte 5).
 *
 * Carga perezosa una sola vez y cachea; la UI no conoce `invoke` (D-18).
 * Los errores se exponen como código, no como excepción (D-19).
 */
import { api } from '$lib/api/client';
import type { CategoryDto, TagDto } from '$lib/api/bindings';

/** Separador visual de la jerarquía en las etiquetas de categoría. */
const BREADCRUMB_SEPARATOR = ' › ';

/**
 * Traduce el camino materializado de cada categoría (`/1/3/`, D-10) a una
 * etiqueta legible con los NOMBRES de sus ancestros (`Desarrollo › Rust`).
 *
 * El `path` está hecho de ids: mostrarlo tal cual exponía identificadores
 * internos al usuario. Si un ancestro no está en la lista (árbol parcial), su
 * segmento se omite en vez de mostrar el id crudo.
 */
export function buildCategoryLabels(categories: CategoryDto[]): Readonly<Record<string, string>> {
  const names: Record<string, string | undefined> = Object.fromEntries(
    categories.map((category) => [category.id, category.name]),
  );
  const labels: Record<string, string> = {};
  for (const category of categories) {
    const ancestors = category.path
      .split('/')
      .filter((segment) => segment.length > 0 && segment !== category.id)
      .map((id) => names[id])
      .filter((name): name is string => name !== undefined);
    labels[category.id] = [...ancestors, category.name].join(BREADCRUMB_SEPARATOR);
  }
  return labels;
}

export function createTaxonomyStore() {
  let categories = $state<CategoryDto[]>([]);
  let tags = $state<TagDto[]>([]);
  let status = $state<'idle' | 'loading' | 'ready' | 'error'>('idle');
  let errorCode = $state<string | null>(null);
  let loaded = $state(false);
  const labels = $derived(buildCategoryLabels(categories));

  /** Carga en vuelo: llamadas concurrentes a `load()` comparten la misma. */
  let pending: Promise<void> | null = null;

  /**
   * `true` tras `dispose()`. `load()` corre en paralelo con dos llamadas IPC y
   * puede resolver después del desmontaje: sin este flag escribiría sobre runes
   * que ya no existen.
   */
  let disposed = false;

  /** Carga categorías y tags si todavía no se hizo. Idempotente. */
  function load(): Promise<void> {
    if (loaded || disposed) {
      return Promise.resolve();
    }
    pending ??= fetchAll().finally(() => {
      pending = null;
    });
    return pending;
  }

  async function fetchAll(): Promise<void> {
    status = 'loading';
    errorCode = null;

    // Carga en paralelo: son lecturas independientes.
    const [categoryResult, tagResult] = await Promise.all([api.category.list(), api.tag.list()]);

    if (disposed) {
      return;
    }

    if (!categoryResult.ok) {
      errorCode = categoryResult.error.code;
      status = 'error';
      return;
    }

    if (!tagResult.ok) {
      errorCode = tagResult.error.code;
      status = 'error';
      return;
    }

    categories = categoryResult.value;
    tags = tagResult.value;
    status = 'ready';
    loaded = true;
  }

  /** Fuerza una recarga (p. ej. después de crear una categoría). */
  async function reload(): Promise<void> {
    // Si hay una carga en vuelo, puede traer datos anteriores al cambio que
    // motiva la recarga: se espera a que termine y se pide de nuevo.
    if (pending) await pending;
    loaded = false;
    await load();
  }

  /** Impide nuevas cargas y escrituras. La UI lo invoca al desmontarse. */
  function dispose(): void {
    disposed = true;
  }

  return {
    get categories(): CategoryDto[] {
      return categories;
    },
    get tags(): TagDto[] {
      return tags;
    },
    get status(): 'idle' | 'loading' | 'ready' | 'error' {
      return status;
    },
    get errorCode(): string | null {
      return errorCode;
    },
    /** Categorías raíz únicamente (las hijas se anidan por `parentId`). */
    get roots(): CategoryDto[] {
      return categories.filter((category) => category.parentId === null);
    },
    /** Etiqueta legible con la jerarquía completa (`Padre › Hija`), por id. */
    get labels(): Readonly<Record<string, string>> {
      return labels;
    },
    /** Nombres de tags para el autocompletado del formulario. */
    get tagNames(): string[] {
      return tags.map((tag) => tag.name);
    },
    load,
    reload,
    dispose,
  };
}
