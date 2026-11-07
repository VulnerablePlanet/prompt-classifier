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

    const result = await api.prompt.search({
      text: text || null,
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
      status = 'idle';
    } else {
      errorCode = result.error.code;
      status = 'error';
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
    run,
    dispose,
  };
}
