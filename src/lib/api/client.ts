/**
 * Cliente IPC: ÚNICA puerta de salida hacia Rust (D-18).
 *
 * Regla ESLint `no-restricted-imports`: importar `@tauri-apps/api/core` fuera de
 * este archivo es error de lint. Todo pasa por acá.
 */
import {
  commands,
  type AppError,
  type CreateCategoryInput,
  type CreatePromptInput,
  type SearchQuery,
} from './bindings';
import type { Result } from './result';

/** Normaliza cualquier error inesperado a la forma de AppError. */
function normalizeError(error: unknown): AppError {
  if (typeof error === 'object' && error !== null && 'code' in error) {
    return error as AppError;
  }
  return { kind: 'fatal', code: 'unexpected', message: String(error), field: null };
}

/**
 * Convierte la promesa de Tauri en un Result tipado (D-19).
 *
 * El `typedError` que genera tauri-specta vuelve a LANZAR los rechazos que son
 * `Error` (IPC caída, `__TAURI_INTERNALS__` ausente…). Sin el `catch`, esa
 * excepción escapaba del contrato: `save()` dejaba `saving = true` para
 * siempre y la búsqueda se quedaba en `'loading'`.
 */
async function unwrap<T>(
  promise: Promise<{ status: 'ok'; data: T } | { status: 'error'; error: AppError }>,
): Promise<Result<T, AppError>> {
  try {
    const outcome = await promise;
    return outcome.status === 'ok'
      ? { ok: true, value: outcome.data }
      : { ok: false, error: normalizeError(outcome.error) };
  } catch (error) {
    return { ok: false, error: normalizeError(error) };
  }
}

export const api = {
  prompt: {
    /** CU-01: guarda un prompt nuevo (versión 1 + FTS en una transacción). */
    create: (input: CreatePromptInput) => unwrap(commands.promptCreate(input)),

    /** CU-03: búsqueda FTS5 con ranking y resaltado. */
    search: (query: SearchQuery) => unwrap(commands.promptSearch(query)),
  },

  category: {
    /** RF-03: crea una categoría dentro de un árbol (RN-10). */
    create: (input: CreateCategoryInput) => unwrap(commands.categoryCreate(input)),

    /** RF-03: lista el árbol completo ordenado por camino. */
    list: () => unwrap(commands.categoryList()),
  },

  tag: {
    /** RF-04: vocabulario ordenado por uso, para sugerencias. */
    list: () => unwrap(commands.tagList()),
  },
} as const;
