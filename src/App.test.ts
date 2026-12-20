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

type FakeDownloadEvent =
  | { event: 'Started'; data: { contentLength?: number } }
  | { event: 'Progress'; data: { chunkLength: number } }
  | { event: 'Finished' };

interface FakeUpdate {
  version: string;
  currentVersion: string;
  date?: string;
  body?: string;
  downloadAndInstall: (onEvent?: (event: FakeDownloadEvent) => void) => Promise<void>;
  close: () => Promise<void>;
}

const { api, checkApi, relaunchApi, openUrlApi } = vi.hoisted(() => ({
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
  checkApi: vi.fn<(options?: unknown) => Promise<FakeUpdate | null>>(),
  relaunchApi: vi.fn<() => Promise<void>>(),
  openUrlApi: vi.fn<(url: string) => Promise<void>>(),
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
  check: (options?: unknown) => checkApi(options),
}));

vi.mock('@tauri-apps/plugin-process', () => ({
  relaunch: () => relaunchApi(),
}));

vi.mock('@tauri-apps/plugin-opener', () => ({
  openUrl: (url: string) => openUrlApi(url),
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

function fakeUpdate(overrides: Partial<FakeUpdate> = {}): FakeUpdate {
  return {
    version: '0.1.2',
    currentVersion: '0.1.1',
    date: '2026-12-20T00:00:00Z',
    body: 'Correcciones y mejoras',
    downloadAndInstall: vi.fn<FakeUpdate['downloadAndInstall']>().mockResolvedValue(undefined),
    close: vi.fn<() => Promise<void>>().mockResolvedValue(undefined),
    ...overrides,
  };
}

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
    checkApi.mockReset().mockResolvedValue(null);
    relaunchApi.mockReset().mockResolvedValue(undefined);
    openUrlApi.mockReset().mockResolvedValue(undefined);
  });

  afterEach(() => {
    vi.unstubAllEnvs();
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

  describe('actualizaciones', () => {
    it('al iniciar avisa de una versión nueva sin instalarla y permite descartar el aviso', async () => {
      const update = fakeUpdate();
      checkApi.mockResolvedValue(update);
      render(App);
      await waitCategoriesLoaded();

      expect(await screen.findByText('Nueva versión 0.1.2 disponible.')).toBeTruthy();
      expect(update.downloadAndInstall).not.toHaveBeenCalled();

      await fireEvent.click(screen.getByRole('button', { name: 'Ver actualización' }));
      expect(document.activeElement).toBe(screen.getByRole('heading', { name: 'Actualizaciones' }));

      await fireEvent.click(
        screen.getByRole('button', { name: 'Descartar aviso de actualización' }),
      );
      expect(screen.queryByText('Nueva versión 0.1.2 disponible.')).toBeNull();
      expect(screen.getByText('Nueva versión 0.1.2 disponible (actual 0.1.1).')).toBeTruthy();
    });

    it('busca manualmente, descarga con progreso y reinicia solo tras confirmar', async () => {
      localStorage.setItem('promptvault.updates.auto', '0');
      let finishDownload!: () => void;
      const downloadFinished = new Promise<void>((resolve) => {
        finishDownload = resolve;
      });
      const update = fakeUpdate({
        downloadAndInstall: vi.fn<FakeUpdate['downloadAndInstall']>(async (onEvent) => {
          onEvent?.({ event: 'Started', data: { contentLength: 1000 } });
          onEvent?.({ event: 'Progress', data: { chunkLength: 250 } });
          await downloadFinished;
          onEvent?.({ event: 'Finished' });
        }),
      });
      checkApi.mockResolvedValue(update);
      render(App);
      await waitCategoriesLoaded();
      expect(checkApi).not.toHaveBeenCalled();

      await fireEvent.click(screen.getByRole('button', { name: 'Buscar actualizaciones' }));
      await screen.findByText('Nueva versión 0.1.2 disponible (actual 0.1.1).');
      expect(screen.getByText('Correcciones y mejoras')).toBeTruthy();
      expect(update.downloadAndInstall).not.toHaveBeenCalled();

      await fireEvent.click(screen.getByRole('button', { name: 'Descargar e instalar' }));
      const progressbar = await screen.findByRole('progressbar', {
        name: 'Progreso de la descarga',
      });
      expect(progressbar.getAttribute('aria-valuenow')).toBe('25');
      expect(screen.getByText('Descargando actualización… 25%')).toBeTruthy();
      expect(relaunchApi).not.toHaveBeenCalled();

      finishDownload();
      const restartBtn = await screen.findByRole('button', { name: 'Reiniciar ahora' });
      expect(update.downloadAndInstall).toHaveBeenCalledTimes(1);
      expect(relaunchApi).not.toHaveBeenCalled();

      await fireEvent.click(restartBtn);
      await waitFor(() => expect(relaunchApi).toHaveBeenCalledTimes(1));
    });

    it('informa cuando ya está al día y expone errores de comprobación', async () => {
      localStorage.setItem('promptvault.updates.auto', '0');
      render(App);
      await waitCategoriesLoaded();

      await fireEvent.click(screen.getByRole('button', { name: 'Buscar actualizaciones' }));
      await screen.findByText('Ya tienes la última versión disponible.');

      checkApi.mockRejectedValueOnce(new Error('sin conexión'));
      await fireEvent.click(screen.getByRole('button', { name: 'Buscar actualizaciones' }));
      await screen.findByText(
        'No se pudo comprobar si hay actualizaciones. Revisa tu conexión e inténtalo de nuevo.',
      );
      expect(screen.queryByText(/Nueva versión/)).toBeNull();
    });

    it('permite desactivar la búsqueda automática al iniciar', async () => {
      render(App);
      await waitCategoriesLoaded();

      const checkbox = screen.getByRole<HTMLInputElement>('checkbox', {
        name: 'Buscar actualizaciones automáticamente al iniciar',
      });
      expect(checkbox.checked).toBe(true);
      await fireEvent.click(checkbox);
      expect(checkbox.checked).toBe(false);
      expect(localStorage.getItem('promptvault.updates.auto')).toBe('0');
      await waitFor(() => expect(checkApi).toHaveBeenCalledTimes(1));
    });

    it('en Android no ofrece updater y enlaza a GitHub Releases', async () => {
      vi.stubEnv('TAURI_ENV_PLATFORM', 'android');
      render(App);
      await waitCategoriesLoaded();

      expect(checkApi).not.toHaveBeenCalled();
      expect(screen.queryByRole('button', { name: 'Buscar actualizaciones' })).toBeNull();
      expect(screen.queryByRole('checkbox')).toBeNull();
      expect(
        screen.getByText(
          'Las actualizaciones automáticas están disponibles solo en escritorio. En Android, descarga la última versión desde GitHub Releases.',
        ),
      ).toBeTruthy();

      await fireEvent.click(screen.getByRole('button', { name: 'Ver releases en GitHub' }));
      await waitFor(() =>
        expect(openUrlApi).toHaveBeenCalledWith(
          'https://github.com/VulnerablePlanet/prompt-classifier/releases/latest',
        ),
      );
    });
  });
});
