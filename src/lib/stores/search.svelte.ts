/**
 * Store de búsqueda con Runes (Svelte 5).
 *
 * Manteniendo la regla: la UI no conoce `invoke`; habla con `api` y opera sobre
 * valores `Result`, nunca excepciones.
 */
import { api } from '$lib/api/client';
import type { SearchHitDto } from '$lib/api/bindings';

/** Debounce del CU-03 para no disparar queries por cada tecla. */
const DEBOUNCE_MS = 200;
/** Límite por página (debe coincidir con DEFAULT_LIMIT en Rust). */
const PAGE_SIZE = 50;

export function createSearchStore() {
  let text = $state('');
  let items = $state<SearchHitDto[]>([]);
  let status = $state<'idle' | 'loading' | 'error'>('idle');
  let errorCode = $state<string | null>(null);
  /** El backend avisa si hay más páginas después de las cargadas. */
  let hasMore = $state(false);
  /** Estado de "cargar más", separado del de la búsqueda: los resultados ya
   * mostrados siguen siendo válidos mientras llega la página siguiente. */
  let loadingMore = $state(false);
  let moreErrorCode = $state<string | null>(null);

  /** Consulta de las páginas cargadas: `loadMore` pagina ESA consulta, no el
   * texto que el usuario pueda estar escribiendo. */
  let activeQuery: string | null = null;

  let debounce: ReturnType<typeof setTimeout> | undefined;

  /**
   * Secuencia monótona de búsquedas. Cada `run()` toma un número; cuando la
   * respuesta llega, solo gana si sigue siendo la última.
   *
   * Sin esto hay una carrera: si la consulta de "rust" tarda 400 ms y la de
   * "rust async" tarda 50 ms, la lenta resuelve después y pisa los resultados
   * con los de una búsqueda que el usuario ya dejó atrás.
   */
  let sequence = 0;

  /** `true` tras `dispose()`: el store ya no debe escribir nada. */
  let disposed = false;

  async function run(): Promise<void> {
    const mine = (sequence += 1);
    status = 'loading';
    errorCode = null;
    moreErrorCode = null;
    loadingMore = false;
    activeQuery = text || null;

    const result = await api.prompt.search({
      text: activeQuery,
      // Los contadores cruzan la frontera como string (IdString, D-07).
      limit: String(PAGE_SIZE),
      offset: '0',
    });

    // Respuesta obsoleta (arrancó otra búsqueda después) o store liberado.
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

  /**
   * Trae la página siguiente de la consulta vigente y la agrega al final.
   *
   * Comparte el secuenciador con `run()` sin avanzarlo: si arranca otra
   * búsqueda mientras la página viaja, la respuesta se descarta.
   */
  async function loadMore(): Promise<void> {
    if (!hasMore || loadingMore || status !== 'idle' || disposed) {
      return;
    }
    const mine = sequence;
    loadingMore = true;
    moreErrorCode = null;

    const result = await api.prompt.search({
      text: activeQuery,
      limit: String(PAGE_SIZE),
      offset: String(items.length),
    });

    if (mine !== sequence || disposed) {
      return;
    }
    loadingMore = false;

    if (result.ok) {
      // Si se guardó un prompt entre páginas, el desplazamiento corre y un
      // resultado puede repetirse: duplicar la clave rompería el `#each`.
      // Conjunto local y efímero, no estado: no necesita ser reactivo.
      // eslint-disable-next-line svelte/prefer-svelte-reactivity
      const seen = new Set(items.map((hit) => hit.id));
      items = [...items, ...result.value.items.filter((hit) => !seen.has(hit.id))];
      hasMore = result.value.hasMore;
    } else {
      // Las páginas ya cargadas siguen siendo válidas: el error es local.
      moreErrorCode = result.error.code;
    }
  }

  function schedule(): void {
    clearTimeout(debounce);
    // La búsqueda ya está pedida aunque el debounce no haya vencido: la UI
    // muestra "buscando" en vez de un "sin resultados" que aún no es cierto.
    if (!disposed) {
      status = 'loading';
      errorCode = null;
    }
    // `setTimeout` espera un callback `void`: la promesa se descarta a propósito
    // porque `run` ya encamina su propio error al store (`status`/`errorCode`).
    debounce = setTimeout(() => {
      void run();
    }, DEBOUNCE_MS);
  }

  /**
   * Libera el timer pendiente y bloquea nuevas escrituras. La UI lo invoca al
   * desmontarse: sin esto, un debounce en vuelo escribiría sobre runes ya
   * desmontados y mantendría vivo el store entero.
   */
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
    loadMore,
    dispose,
  };
}
