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
  type IdString,
  type PromptListQuery,
  type RecordUsageInput,
  type RestoreVersionInput,
  type SearchQuery,
  type UpdatePromptInput,
  type VaultExportDto,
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
 * excepción escapaba del contrato.
 */
export async function unwrap<T>(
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
  app: {
    /** H-06: estado del arranque (listo o recuperación). */
    status: () => unwrap(commands.appStatus()),

    /** H-06: restaura el último respaldo automático tras un fallo de arranque. */
    restoreBackup: () => unwrap(commands.appRestoreBackup()),
  },

  vault: {
    /** H-10: exporta la bóveda completa a JSON portable. */
    export: () => unwrap(commands.vaultExport()),

    /** H-10: importa un respaldo JSON de forma idempotente. */
    import: (payload: VaultExportDto) => unwrap(commands.vaultImport(payload)),
  },

  prompt: {
    /** CU-01: guarda un prompt nuevo (versión 1 + FTS en una transacción). */
    create: (input: CreatePromptInput) => unwrap(commands.promptCreate(input)),

    /** CU-03: búsqueda FTS5 con ranking y resaltado. */
    search: (query: SearchQuery) => unwrap(commands.promptSearch(query)),

    /** H-02: lista prompts recientes con filtros de categoría, favoritos y papelera. */
    list: (query: PromptListQuery) => unwrap(commands.promptList(query)),

    /** H-02: detalle completo del prompt, cuerpo vigente, tags e historial. */
    get: (id: IdString) => unwrap(commands.promptGet(id)),

    /** RF-06: edita un prompt creando una nueva versión inmutable. */
    update: (input: UpdatePromptInput) => unwrap(commands.promptUpdate(input)),

    /** RF-06: restaura una versión histórica creando una versión nueva. */
    restoreVersion: (input: RestoreVersionInput) => unwrap(commands.promptRestoreVersion(input)),

    /** Alterna favorito. */
    toggleFavorite: (id: IdString) => unwrap(commands.promptToggleFavorite(id)),

    /** Mueve el prompt a la papelera. */
    trash: (id: IdString) => unwrap(commands.promptTrash(id)),

    /** Restaura el prompt desde la papelera. */
    restore: (id: IdString) => unwrap(commands.promptRestore(id)),

    /** Elimina definitivamente el prompt. */
    deletePermanently: (id: IdString) => unwrap(commands.promptDeletePermanently(id)),

    /** RN-12: registra uso idempotente (copiar, abrir, exportar). */
    recordUsage: (input: RecordUsageInput) => unwrap(commands.promptRecordUsage(input)),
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
