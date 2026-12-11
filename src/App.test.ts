// @vitest-environment jsdom
/**
 * Tests de integración de la pantalla principal contra un `api` simulado.
 *
 * Verifican lo que el usuario percibe (etiquetas accesibles, errores en línea,
 * recuperación de arranque, CRUD de prompts, creación de categorías, respaldo
 * JSON, paginación e idioma) y que el contrato enviado a Rust no cambie.
 */
import { fireEvent, render, screen, waitFor, within } from '@testing-library/svelte';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import type { CategoryDto, PromptDetailDto, SearchHitDto } from '$lib/api/bindings';
import { setLocale } from '$lib/i18n';

const api = vi.hoisted(() => ({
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

const { default: App } = await import('./App.svelte');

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
    categoryId: '3',
    tags: ['rust'],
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
const fail = (code: string, field: string | null = null) =>
  Promise.resolve({ ok: false, error: { kind: 'validation', code, message: code, field } });

function body(): HTMLTextAreaElement {
  return screen.getByLabelText<HTMLTextAreaElement>('Prompt');
}

async function type(element: HTMLElement, value: string): Promise<void> {
  await fireEvent.input(element, { target: { value } });
}

async function waitCategoriesLoaded(): Promise<HTMLSelectElement> {
  const select = screen.getByLabelText<HTMLSelectElement>('Categoría');
  await within(select).findByRole('option', { name: 'Desarrollo › Rust' });
  return select;
}

describe('App', () => {
  beforeEach(() => {
    localStorage.clear();
    setLocale('es');
    api.appStatus
      .mockReset()
      .mockImplementation(() => ok({ ready: true, error: null, hasBackup: false }));
    api.appRestoreBackup
      .mockReset()
      .mockImplementation(() => ok({ ready: true, error: null, hasBackup: false }));
    api.vaultExport
      .mockReset()
      .mockImplementation(() =>
        ok({ schemaVersion: 1, exportedAt: '2026-10-02T12:00:00Z', categories: [], prompts: [] }),
      );
    api.vaultImport
      .mockReset()
      .mockImplementation(() =>
        ok({ categoriesCreated: '1', promptsImported: '2', promptsSkipped: '0' }),
      );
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
    api.tags.mockReset().mockImplementation(() =>
      ok([
        { id: '1', name: 'rust', useCount: '3' },
        { id: '2', name: 'tokio', useCount: '1' },
      ]),
    );
  });

  afterEach(() => {
    setLocale('es');
  });

  describe('formulario', () => {
    it('arranca en "Sin categoría" y muestra la jerarquía con nombres', async () => {
      render(App);

      const select = await waitCategoriesLoaded();
      expect(select.selectedOptions[0]?.textContent).toBe('Sin categoría');
    });

    it('un cuerpo vacío se rechaza en línea, sin llamar al backend', async () => {
      render(App);
      await waitCategoriesLoaded();

      await fireEvent.click(screen.getByRole('button', { name: 'Guardar prompt' }));

      expect(screen.getByText('El cuerpo del prompt no puede estar vacío.')).toBeTruthy();
      expect(body().getAttribute('aria-invalid')).toBe('true');
      expect(body().getAttribute('aria-describedby')).toBe('prompt-body-error');
      expect(document.activeElement).toBe(body());
      expect(api.create).not.toHaveBeenCalled();
    });

    it('guarda con el contrato de siempre y limpia el formulario', async () => {
      render(App);
      await waitCategoriesLoaded();

      await type(body(), 'Explica los traits');
      await fireEvent.change(screen.getByLabelText('Categoría'), { target: { value: '3' } });
      await fireEvent.click(screen.getByRole('button', { name: 'rust' }));
      await fireEvent.click(screen.getByRole('button', { name: 'Guardar prompt' }));

      await screen.findByText('Prompt guardado');
      expect(api.create).toHaveBeenCalledWith({
        title: null,
        body: 'Explica los traits',
        tags: ['rust'],
        categoryId: '3',
        source: 'editor',
      });
      expect(body().value).toBe('');
      expect(api.tags).toHaveBeenCalledTimes(2);
    });

    it('permite crear una categoría nueva desde la UI', async () => {
      render(App);
      await waitCategoriesLoaded();

      await fireEvent.click(screen.getByRole('button', { name: '+ Nueva categoría' }));
      await type(screen.getByLabelText('Nombre de la categoría'), 'Prompts');
      await fireEvent.click(screen.getByRole('button', { name: 'Crear categoría' }));

      await screen.findByText('Categoría creada');
      expect(api.categoryCreate).toHaveBeenCalledWith({ name: 'Prompts', parentId: null });
    });

    it('los chips se marcan y desmarcan', async () => {
      render(App);
      const chip = await screen.findByRole('button', { name: 'tokio' });
      const tags = screen.getByLabelText<HTMLInputElement>('Etiquetas');

      await fireEvent.click(chip);
      expect(chip.getAttribute('aria-pressed')).toBe('true');
      expect(tags.value).toBe('tokio');

      await fireEvent.click(chip);
      expect(chip.getAttribute('aria-pressed')).toBe('false');
      expect(tags.value).toBe('');
    });

    it('Ctrl + Enter en el cuerpo guarda', async () => {
      render(App);
      await waitCategoriesLoaded();
      await type(body(), 'atajo');

      await fireEvent.keyDown(body(), { key: 'Enter', ctrlKey: true });

      await waitFor(() => expect(api.create).toHaveBeenCalledTimes(1));
    });

    it('lleva un error del backend con campo al campo correspondiente', async () => {
      api.create.mockImplementation(() => fail('tag.too_many', 'tags'));
      render(App);
      await waitCategoriesLoaded();
      await type(body(), 'x');

      await fireEvent.click(screen.getByRole('button', { name: 'Guardar prompt' }));

      await screen.findByText('Un prompt no puede tener más de 32 etiquetas.');
      expect(screen.getByLabelText('Etiquetas').getAttribute('aria-invalid')).toBe('true');
    });

    it('un error sin campo va a un aviso que solo se cierra a mano', async () => {
      api.create.mockImplementation(() => fail('storage.error'));
      render(App);
      await waitCategoriesLoaded();
      await type(body(), 'x');

      await fireEvent.click(screen.getByRole('button', { name: 'Guardar prompt' }));

      const alert = await screen.findByRole('alert');
      expect(alert.textContent).toContain('No se pudo acceder a la base de datos local.');
      await fireEvent.click(screen.getByRole('button', { name: 'Cerrar aviso' }));
      expect(screen.queryByRole('alert')).toBeNull();
    });
  });

  describe('biblioteca, búsqueda y detalle', () => {
    it('lista la biblioteca al arrancar y luego busca con FTS5', async () => {
      api.list.mockImplementation(() => ok({ items: [], hasMore: false }));
      api.search.mockImplementation(() => ok({ items: [hit('1')], hasMore: false }));
      render(App);

      const status = screen.getByRole('status');
      await waitFor(() => expect(status.textContent).toBe('Aún no hay prompts guardados.'));

      await type(screen.getByRole('searchbox', { name: 'Buscar prompts' }), 'rust');
      expect(status.textContent).toBe('Buscando…');

      await waitFor(() => expect(status.textContent).toBe('1 resultado'));
      expect(screen.getAllByRole('listitem')).toHaveLength(1);
    });

    it('abre el detalle completo, permite editar y enviar a papelera', async () => {
      api.list.mockImplementation(() => ok({ items: [hit('1')], hasMore: false }));
      render(App);

      const openBtn = await screen.findByRole('button', { name: 'Abrir' });
      await fireEvent.click(openBtn);

      const dialog = await screen.findByRole('dialog');
      expect(dialog.textContent).toContain('Cuerpo completo del prompt');

      await fireEvent.click(screen.getByRole('button', { name: 'Editar' }));
      await fireEvent.click(screen.getByRole('button', { name: 'Guardar nueva versión' }));
      await waitFor(() => expect(api.update).toHaveBeenCalledTimes(1));

      const trashBtn = await screen.findByRole('button', { name: 'Mover a papelera' });
      await fireEvent.click(trashBtn);
      await waitFor(() => expect(api.trash).toHaveBeenCalledWith('1'));
    });

    it('"cargar más" pide la página siguiente y la agrega', async () => {
      api.search
        .mockImplementationOnce(() => ok({ items: [hit('1'), hit('2')], hasMore: true }))
        .mockImplementationOnce(() => ok({ items: [hit('3')], hasMore: false }));
      render(App);
      await type(screen.getByRole('searchbox'), 'rust');
      const more = await screen.findByRole('button', { name: 'Cargar más resultados' });
      expect(screen.getByRole('status').textContent).toBe('Mostrando 2 resultados; hay más');

      await fireEvent.click(more);

      await waitFor(() => expect(screen.getAllByRole('listitem')).toHaveLength(3));
      expect(api.search).toHaveBeenLastCalledWith({ text: 'rust', limit: '50', offset: '2' });
      expect(screen.queryByRole('button', { name: 'Cargar más resultados' })).toBeNull();
    });
  });

  describe('recuperación y respaldo', () => {
    it('muestra pantalla de recuperación cuando la base falla al arrancar', async () => {
      api.appStatus.mockImplementation(() =>
        ok({
          ready: false,
          error: {
            kind: 'fatal',
            code: 'migration.checksum_mismatch',
            message: 'alterada',
            field: null,
          },
          hasBackup: true,
        }),
      );
      render(App);

      await screen.findByText('PromptVault necesita recuperación');
      expect(screen.getByText('Las migraciones locales fueron alteradas.')).toBeTruthy();

      await fireEvent.click(screen.getByRole('button', { name: 'Restaurar último respaldo' }));
      await waitFor(() => expect(api.appRestoreBackup).toHaveBeenCalledTimes(1));
    });

    it('importa un respaldo JSON pegado y muestra el resumen', async () => {
      render(App);
      await waitCategoriesLoaded();

      await type(
        screen.getByLabelText('O pega aquí un respaldo JSON'),
        '{"schemaVersion":1,"exportedAt":"2026-01-01T00:00:00Z","categories":[],"prompts":[]}',
      );
      await fireEvent.click(screen.getByRole('button', { name: 'Importar JSON pegado' }));

      await screen.findByText(
        'Importación completada: 2 prompts importados, 0 omitidos, 1 categorías nuevas.',
      );
    });
  });

  describe('idioma', () => {
    it('cambia la UI en caliente, incluidos los errores ya visibles', async () => {
      render(App);
      await waitCategoriesLoaded();
      await fireEvent.click(screen.getByRole('button', { name: 'Guardar prompt' }));

      await fireEvent.change(screen.getByLabelText('Idioma'), { target: { value: 'en' } });

      expect(screen.getByRole('heading', { level: 2, name: 'New prompt' })).toBeTruthy();
      expect(screen.getByText('The prompt body cannot be empty.')).toBeTruthy();
      expect(document.documentElement.lang).toBe('en');
    });
  });
});
