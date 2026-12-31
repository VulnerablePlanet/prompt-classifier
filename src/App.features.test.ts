// @vitest-environment jsdom
/**
 * Integración de las capacidades de Fase 1 en la app completa: búsquedas
 * guardadas, recientes y aviso de cambios sin guardar. Los contratos base ya
 * están cubiertos por `App.test.ts`, que no se modifica.
 */
import { fireEvent, render, screen, waitFor, within } from '@testing-library/svelte';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import type { CategoryDto, PromptDetailDto, SearchHitDto } from '$lib/api/bindings';
import { setLocale } from '$lib/i18n';

const { api } = vi.hoisted(() => ({
  api: {
    appStatus: vi.fn<() => Promise<unknown>>(),
    appRestoreBackup: vi.fn<() => Promise<unknown>>(),
    vaultExport: vi.fn<() => Promise<unknown>>(),
    vaultImport: vi.fn<(payload: unknown) => Promise<unknown>>(),
    create: vi.fn<(input: unknown) => Promise<unknown>>(),
    search: vi.fn<(query: unknown) => Promise<unknown>>(),
    list: vi.fn<(query: unknown) => Promise<unknown>>(),
    get: vi.fn<(id: string) => Promise<unknown>>(),
    update: vi.fn<(input: unknown) => Promise<unknown>>(),
    restoreVersion: vi.fn<(input: unknown) => Promise<unknown>>(),
    toggleFavorite: vi.fn<(id: string) => Promise<unknown>>(),
    trash: vi.fn<(id: string) => Promise<unknown>>(),
    restore: vi.fn<(id: string) => Promise<unknown>>(),
    deletePermanently: vi.fn<(id: string) => Promise<unknown>>(),
    recordUsage: vi.fn<(input: unknown) => Promise<unknown>>(),
    categoryCreate: vi.fn<(input: unknown) => Promise<unknown>>(),
    categories: vi.fn<() => Promise<unknown>>(),
    tags: vi.fn<() => Promise<unknown>>(),
  },
}));

vi.mock('$lib/api/client', () => ({
  api: {
    app: {
      status: () => api.appStatus(),
      restoreBackup: () => api.appRestoreBackup(),
    },
    vault: {
      export: () => api.vaultExport(),
      import: (payload: unknown) => api.vaultImport(payload),
    },
    prompt: {
      create: (input: unknown) => api.create(input),
      search: (query: unknown) => api.search(query),
      list: (query: unknown) => api.list(query),
      get: (id: string) => api.get(id),
      update: (input: unknown) => api.update(input),
      restoreVersion: (input: unknown) => api.restoreVersion(input),
      toggleFavorite: (id: string) => api.toggleFavorite(id),
      trash: (id: string) => api.trash(id),
      restore: (id: string) => api.restore(id),
      deletePermanently: (id: string) => api.deletePermanently(id),
      recordUsage: (input: unknown) => api.recordUsage(input),
    },
    category: {
      create: (input: unknown) => api.categoryCreate(input),
      list: () => api.categories(),
    },
    tag: { list: () => api.tags() },
  },
}));

vi.mock('@tauri-apps/plugin-updater', () => ({
  check: vi.fn(() => Promise.resolve(null)),
}));

vi.mock('@tauri-apps/plugin-process', () => ({
  relaunch: vi.fn(() => Promise.resolve()),
}));

vi.mock('@tauri-apps/plugin-opener', () => ({
  openUrl: vi.fn(() => Promise.resolve()),
}));

const { default: App } = await import('./App.svelte');

const SAVED_KEY = 'promptvault.library.savedSearches';
const RECENT_KEY = 'promptvault.library.recent';

function category(id: string, name: string, path: string): CategoryDto {
  return { id, uuid: id, name, parentId: null, path, sortOrder: '0' };
}

function hit(id: string): SearchHitDto {
  return {
    id,
    title: `Prompt ${id}`,
    excerpt: [{ text: 'cuerpo', matched: false }],
    isFavorite: false,
    useCount: '0',
    updatedAt: '2026-10-02T12:00:00Z',
  };
}

function detail(id: string): PromptDetailDto {
  return {
    id,
    uuid: `uuid-${id}`,
    title: `Prompt ${id}`,
    body: 'Cuerpo completo del prompt',
    categoryId: null,
    tags: [],
    currentVersionNumber: '1',
    status: 'active',
    isFavorite: false,
    useCount: '0',
    lastUsedAt: null,
    createdAt: '2026-10-02T12:00:00Z',
    updatedAt: '2026-10-02T12:00:00Z',
    versions: [
      {
        versionNumber: '1',
        title: `Prompt ${id}`,
        body: 'Cuerpo completo del prompt',
        bodySize: '26',
        tokenEstimate: '6',
        changeKind: 'initial',
        editorNote: null,
        createdAt: '2026-10-02T12:00:00Z',
      },
    ],
  };
}

const ok = (value: unknown) => Promise.resolve({ ok: true, value });

describe('App — biblioteca de Fase 1', () => {
  beforeEach(() => {
    localStorage.clear();
    setLocale('es');
    api.appStatus
      .mockReset()
      .mockImplementation(() => ok({ ready: true, error: null, hasBackup: false }));
    api.appRestoreBackup
      .mockReset()
      .mockImplementation(() => ok({ ready: true, error: null, hasBackup: false }));
    api.vaultExport.mockReset().mockImplementation(() => ok({}));
    api.vaultImport.mockReset().mockImplementation(() => ok({}));
    api.create.mockReset().mockImplementation(() => ok({ id: '9' }));
    api.search.mockReset().mockImplementation(() => ok({ items: [], hasMore: false }));
    api.list.mockReset().mockImplementation(() => ok({ items: [], hasMore: false }));
    api.get.mockReset().mockImplementation((id) => ok(detail(id)));
    api.update.mockReset().mockImplementation(() => ok({ id: '1' }));
    api.restoreVersion.mockReset().mockImplementation(() => ok({ id: '1' }));
    api.toggleFavorite.mockReset().mockImplementation(() => ok({ id: '1' }));
    api.trash.mockReset().mockImplementation(() => ok({ id: '1' }));
    api.restore.mockReset().mockImplementation(() => ok({ id: '1' }));
    api.deletePermanently.mockReset().mockImplementation(() => ok(null));
    api.recordUsage.mockReset().mockImplementation(() => ok({ id: '1', useCount: '1' }));
    api.categoryCreate.mockReset().mockImplementation(() => ok(category('10', 'Prompts', '/10/')));
    api.categories
      .mockReset()
      .mockImplementation(() =>
        ok([category('1', 'Desarrollo', '/1/'), category('3', 'Rust', '/1/3/')]),
      );
    api.tags.mockReset().mockImplementation(() => ok([{ id: '1', name: 'rust', useCount: '3' }]));
  });

  afterEach(() => {
    setLocale('es');
  });

  it('guarda, aplica y elimina búsquedas sin salir del dispositivo', async () => {
    render(App);
    await waitFor(() =>
      expect(screen.getByRole('status').textContent).toBe('Aún no hay prompts guardados.'),
    );

    const searchbox = screen.getByRole<HTMLInputElement>('searchbox', {
      name: 'Buscar prompts',
    });
    await fireEvent.input(searchbox, { target: { value: 'rust' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Guardar búsqueda' }));

    const stored = JSON.parse(localStorage.getItem(SAVED_KEY) ?? '[]') as {
      label: string;
      text: string;
    }[];
    expect(stored).toHaveLength(1);
    expect(stored[0]).toMatchObject({ label: 'rust', text: 'rust' });

    const group = screen.getByRole('group', { name: 'Búsquedas guardadas' });
    expect(within(group).getByRole('button', { name: 'rust' })).toBeTruthy();

    await fireEvent.input(searchbox, { target: { value: 'otro' } });
    await fireEvent.click(within(group).getByRole('button', { name: 'rust' }));

    await waitFor(() =>
      expect(api.search).toHaveBeenLastCalledWith({ text: 'rust', limit: '50', offset: '0' }),
    );
    expect(searchbox.value).toBe('rust');

    await fireEvent.click(screen.getByRole('button', { name: 'Eliminar búsqueda guardada: rust' }));
    expect(screen.queryByRole('group', { name: 'Búsquedas guardadas' })).toBeNull();
    expect(JSON.parse(localStorage.getItem(SAVED_KEY) ?? '[]')).toEqual([]);
  });

  it('recuerda los prompts abiertos recientemente', async () => {
    api.list.mockImplementation(() => ok({ items: [hit('1')], hasMore: false }));
    render(App);

    await fireEvent.click(await screen.findByRole('button', { name: 'Abrir' }));
    const dialog = await screen.findByRole('dialog', { name: 'Prompt 1' });
    await fireEvent.click(within(dialog).getByRole('button', { name: 'Cerrar detalle' }));

    const recent = await screen.findByRole('group', { name: 'Recientes' });
    expect(within(recent).getByRole('button', { name: 'Prompt 1' })).toBeTruthy();
    expect(JSON.parse(localStorage.getItem(RECENT_KEY) ?? '[]')).toEqual([
      { id: '1', title: 'Prompt 1' },
    ]);
  });

  it('pide confirmación antes de descartar un borrador del editor', async () => {
    api.list.mockImplementation(() => ok({ items: [hit('1')], hasMore: false }));
    render(App);

    const open = await screen.findByRole('button', { name: 'Abrir' });
    const body = screen.getByLabelText<HTMLTextAreaElement>('Prompt');
    await fireEvent.input(body, { target: { value: 'borrador sin guardar' } });

    await fireEvent.click(open);
    expect(await screen.findByRole('heading', { name: 'Tienes cambios sin guardar' })).toBeTruthy();
    expect(api.get).not.toHaveBeenCalled();

    await fireEvent.click(screen.getByRole('button', { name: 'Seguir editando' }));
    expect(screen.queryByRole('heading', { name: 'Tienes cambios sin guardar' })).toBeNull();
    expect(body.value).toBe('borrador sin guardar');

    await fireEvent.click(open);
    await fireEvent.click(await screen.findByRole('button', { name: 'Descartar y abrir' }));

    await waitFor(() => expect(api.get).toHaveBeenCalledWith('1'));
    await screen.findByRole('dialog', { name: 'Prompt 1' });
    await waitFor(() => expect(body.value).toBe(''));
  });

  describe('protección del trabajo y diálogos', () => {
    async function openFirst(): Promise<{ opener: HTMLElement; dialog: HTMLElement }> {
      api.list.mockImplementation(() => ok({ items: [hit('1')], hasMore: false }));
      render(App);
      const opener = await screen.findByRole('button', { name: 'Abrir' });
      opener.focus();
      await fireEvent.click(opener);
      return { opener, dialog: await screen.findByRole('dialog', { name: 'Prompt 1' }) };
    }

    it('aísla el fondo mientras hay un modal y devuelve el foco al cerrarlo', async () => {
      const { opener } = await openFirst();
      const shell = document.querySelector<HTMLElement>('.shell');
      expect(shell?.inert).toBe(true);
      expect(document.documentElement.style.overflow).toBe('hidden');

      await fireEvent.keyDown(window, { key: 'Escape' });

      await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
      expect(shell?.inert).toBe(false);
      expect(document.documentElement.style.overflow).toBe('');
      await waitFor(() => expect(document.activeElement).toBe(opener));
    });

    it('Escape no descarta una edición sin preguntar', async () => {
      const { dialog } = await openFirst();
      await fireEvent.click(within(dialog).getByRole('button', { name: 'Editar' }));
      const editor = within(dialog).getByLabelText<HTMLTextAreaElement>('Prompt');
      await fireEvent.input(editor, { target: { value: 'edición larga' } });

      await fireEvent.keyDown(window, { key: 'Escape' });
      await screen.findByRole('alertdialog', { name: 'Tienes cambios sin guardar' });

      // El segundo Escape cierra solo la confirmación, que equivale a seguir editando.
      await fireEvent.keyDown(window, { key: 'Escape' });
      await waitFor(() => expect(screen.queryByRole('alertdialog')).toBeNull());
      expect(editor.value).toBe('edición larga');

      await fireEvent.click(within(dialog).getByRole('button', { name: 'Cerrar detalle' }));
      await fireEvent.click(await screen.findByRole('button', { name: 'Descartar cambios' }));
      await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
    });

    it('el gesto "atrás" tampoco pierde una edición', async () => {
      const { dialog } = await openFirst();
      await fireEvent.click(within(dialog).getByRole('button', { name: 'Editar' }));
      await fireEvent.input(within(dialog).getByLabelText('Prompt'), { target: { value: 'x' } });

      window.dispatchEvent(new PopStateEvent('popstate'));

      expect(await screen.findByRole('alertdialog')).toBeTruthy();
      expect(screen.getByRole('dialog', { name: 'Prompt 1' })).toBeTruthy();
    });

    it('cierra sin preguntar si la edición no cambió nada', async () => {
      const { dialog } = await openFirst();
      await fireEvent.click(within(dialog).getByRole('button', { name: 'Editar' }));

      await fireEvent.keyDown(window, { key: 'Escape' });

      await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
      expect(screen.queryByRole('alertdialog')).toBeNull();
    });

    it('eliminar definitivamente exige confirmación y limpia los recientes', async () => {
      api.get.mockImplementation((id) => ok({ ...detail(id), status: 'trashed' }));
      const { dialog } = await openFirst();
      const remove = within(dialog).getByRole('button', { name: 'Eliminar definitivamente' });

      await fireEvent.click(remove);
      const confirm = await screen.findByRole('alertdialog', { name: '¿Eliminar este prompt?' });
      expect(document.activeElement).toBe(
        within(confirm).getByRole('button', { name: 'Cancelar' }),
      );
      await fireEvent.click(within(confirm).getByRole('button', { name: 'Cancelar' }));
      expect(api.deletePermanently).not.toHaveBeenCalled();

      await fireEvent.click(remove);
      await fireEvent.click(await screen.findByRole('button', { name: 'Sí, eliminar' }));
      await waitFor(() => expect(api.deletePermanently).toHaveBeenCalledWith('1'));
      await waitFor(() => expect(localStorage.getItem(RECENT_KEY)).toBe('[]'));
    });

    it('muestra en su campo un error de nombre de etiqueta al editar', async () => {
      api.update.mockImplementation(() =>
        Promise.resolve({
          ok: false,
          error: { kind: 'validation', code: 'tag.name.too_long', message: '', field: 'name' },
        }),
      );
      const { dialog } = await openFirst();
      await fireEvent.click(within(dialog).getByRole('button', { name: 'Editar' }));
      await fireEvent.click(within(dialog).getByRole('button', { name: 'Guardar nueva versión' }));

      await within(dialog).findByText('El nombre de la etiqueta supera el límite.');
      const tags = within(dialog).getByLabelText('Etiquetas');
      expect(tags.getAttribute('aria-invalid')).toBe('true');
      expect(document.activeElement).toBe(tags);
    });
  });

  it('el selector de tema arranca en "Sistema" y aplica la elección', async () => {
    render(App);
    const select = await screen.findByLabelText<HTMLSelectElement>('Tema');
    expect(select.selectedOptions[0]?.textContent).toBe('Sistema');

    await fireEvent.change(select, { target: { value: 'dark' } });

    expect(document.documentElement.dataset.theme).toBe('dark');
    expect(localStorage.getItem('promptvault.theme')).toBe('dark');
  });

  describe('estados de la biblioteca', () => {
    it('un fallo de lectura se puede reintentar', async () => {
      api.list.mockImplementationOnce(() =>
        Promise.resolve({
          ok: false,
          error: { kind: 'storage', code: 'storage.error', message: '', field: null },
        }),
      );
      render(App);

      await fireEvent.click(await screen.findByRole('button', { name: 'Reintentar' }));

      await waitFor(() =>
        expect(screen.getByRole('status').textContent.trim()).toBe('Aún no hay prompts guardados.'),
      );
      expect(screen.queryByRole('button', { name: 'Reintentar' })).toBeNull();
    });

    it('avisa de que la búsqueda por texto no aplica los filtros, y permite limpiarlos', async () => {
      render(App);
      await fireEvent.click(await screen.findByRole('button', { name: 'Solo favoritos' }));
      const searchbox = screen.getByRole<HTMLInputElement>('searchbox');
      expect(screen.queryByText(/recorre toda la biblioteca/)).toBeNull();

      await fireEvent.input(searchbox, { target: { value: 'rust' } });
      expect(screen.getByText(/recorre toda la biblioteca/)).toBeTruthy();

      await fireEvent.click(screen.getByRole('button', { name: 'Limpiar filtros' }));
      expect(searchbox.value).toBe('');
      expect(document.activeElement).toBe(searchbox);
      expect(screen.queryByText(/recorre toda la biblioteca/)).toBeNull();
    });

    it('olvida un reciente que ya no existe', async () => {
      localStorage.setItem(RECENT_KEY, JSON.stringify([{ id: '77', title: 'Fantasma' }]));
      api.get.mockImplementation(() =>
        Promise.resolve({
          ok: false,
          error: { kind: 'notfound', code: 'prompt.not_found', message: '', field: null },
        }),
      );
      render(App);

      await fireEvent.click(await screen.findByRole('button', { name: 'Fantasma' }));

      await waitFor(() => expect(screen.queryByRole('button', { name: 'Fantasma' })).toBeNull());
    });
  });
});
