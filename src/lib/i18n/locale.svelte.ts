/**
 * Idioma activo como estado reactivo (Svelte 5).
 *
 * Vive aparte porque solo los módulos `.svelte.ts` admiten runes. La
 * reactividad de Svelte se rastrea en tiempo de ejecución: cualquier plantilla
 * o `$derived` que llame a `t()` lee `locale.current` y se repinta al cambiar.
 */
import type { Locale } from './index';

export const locale = $state<{ current: Locale }>({ current: 'es' });
