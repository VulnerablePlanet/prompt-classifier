/**
 * Tests del cliente IPC (D-18/D-19).
 *
 * El cliente es la ÚNICA frontera con Rust. Lo que se verifica acá es el
 * contrato de error: el frontend nunca recibe excepciones, solo `Result`.
 */
import { beforeEach, describe, expect, it, vi } from 'vitest';

import type { AppError, CreatePromptInput } from './bindings';

// `bindings` importa `@tauri-apps/api/core`, que no existe fuera de Tauri:
// se reemplaza el módulo entero por un doble que enruta a `invoke`.
const { invoke } = vi.hoisted(() => ({
  invoke: vi.fn<(...args: unknown[]) => Promise<unknown>>(),
}));

vi.mock('./bindings', () => ({
  commands: {
    appStatus: () => invoke('appStatus'),
    appRestoreBackup: () => invoke('appRestoreBackup'),
    vaultExport: () => invoke('vaultExport'),
    vaultImport: (...args: unknown[]) => invoke('vaultImport', ...args),
    promptCreate: (...args: unknown[]) => invoke('promptCreate', ...args),
    promptSearch: (...args: unknown[]) => invoke('promptSearch', ...args),
    promptList: (...args: unknown[]) => invoke('promptList', ...args),
    promptGet: (...args: unknown[]) => invoke('promptGet', ...args),
    promptUpdate: (...args: unknown[]) => invoke('promptUpdate', ...args),
    promptRestoreVersion: (...args: unknown[]) => invoke('promptRestoreVersion', ...args),
    promptToggleFavorite: (...args: unknown[]) => invoke('promptToggleFavorite', ...args),
    promptTrash: (...args: unknown[]) => invoke('promptTrash', ...args),
    promptRestore: (...args: unknown[]) => invoke('promptRestore', ...args),
    promptDeletePermanently: (...args: unknown[]) => invoke('promptDeletePermanently', ...args),
    promptRecordUsage: (...args: unknown[]) => invoke('promptRecordUsage', ...args),
    categoryCreate: (...args: unknown[]) => invoke('categoryCreate', ...args),
    categoryList: () => invoke('categoryList'),
    tagList: () => invoke('tagList'),
  },
}));

const { api } = await import('./client');

const appError: AppError = {
  kind: 'validation',
  code: 'prompt.body.empty',
  message: 'El cuerpo del prompt no puede estar vacío.',
  field: 'body',
};

function promptInput(): CreatePromptInput {
  return { title: null, body: 'hola', tags: [], categoryId: null, source: 'editor' };
}

describe('cliente IPC', () => {
  beforeEach(() => {
    invoke.mockReset();
  });

  it('envuelve un payload exitoso en Result.ok', async () => {
    invoke.mockResolvedValueOnce({ status: 'ok', data: { id: '7' } });

    const result = await api.prompt.create(promptInput());

    expect(result).toEqual({ ok: true, value: { id: '7' } });
  });

  it('mapea un AppError de Rust a Result.error sin alterarlo', async () => {
    invoke.mockResolvedValueOnce({ status: 'error', error: appError });

    const result = await api.prompt.create(promptInput());

    expect(result).toEqual({ ok: false, error: appError });
  });

  it('normaliza un error sin forma AppError a "unexpected"', async () => {
    invoke.mockResolvedValueOnce({ status: 'error', error: 'boom' });

    const result = await api.tag.list();

    expect(result).toEqual({
      ok: false,
      error: { kind: 'fatal', code: 'unexpected', message: 'boom', field: null },
    });
  });

  it('convierte un rechazo de la IPC en Result.error en vez de lanzar', async () => {
    invoke.mockRejectedValueOnce(new Error('IPC caída'));

    const result = await api.prompt.search({ text: 'x', limit: '50', offset: '0' });

    expect(result).toEqual({
      ok: false,
      error: { kind: 'fatal', code: 'unexpected', message: 'Error: IPC caída', field: null },
    });
  });

  it('reenvía la entrada al comando Rust sin transformarla', async () => {
    invoke.mockResolvedValueOnce({ status: 'ok', data: { id: '1' } });
    const input = promptInput();

    await api.prompt.create(input);

    expect(invoke).toHaveBeenCalledWith('promptCreate', input);
  });

  it('conserva el offset como texto (D-07), sin parsear en el cliente', async () => {
    invoke.mockResolvedValueOnce({ status: 'ok', data: { items: [], hasMore: false } });

    await api.prompt.search({ text: 'rust', limit: '50', offset: '0' });

    expect(invoke).toHaveBeenCalledWith('promptSearch', {
      text: 'rust',
      limit: '50',
      offset: '0',
    });
  });
});
