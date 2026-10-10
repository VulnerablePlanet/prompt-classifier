/**
 * Store de búsqueda con Runes (Svelte 5).
 *
 * Mantiendo la regla: la UI no conoce `invoke`; habla con `api` y opera sobre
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

  let debounce: ReturnType<typeof setTimeout> | undefined;

  async function run(): Promise<void> {
    status = 'loading';
    errorCode = null;

    const result = await api.prompt.search({
      text: text || null,
      // Los contadores cruzan la frontera como string (IdString, D-07).
      limit: String(PAGE_SIZE),
      offset: '0',
    });

    if (result.ok) {
      items = result.value.items;
      status = 'idle';
    } else {
      errorCode = result.error.code;
      status = 'error';
    }
  }

  function schedule(): void {
    clearTimeout(debounce);
    // `setTimeout` espera un callback `void`: la promesa se descarta a propósito
    // porque `run` ya encamina su propio error al store (`status`/`errorCode`).
    debounce = setTimeout(() => {
      void run();
    }, DEBOUNCE_MS);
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
    run,
  };
}
