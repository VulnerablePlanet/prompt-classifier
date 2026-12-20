/**
 * Tests del store de actualizaciones (Tauri updater + process + opener).
 *
 * Reglas que protegen al usuario:
 * - la búsqueda automática al iniciar nunca instala nada sin consentimiento;
 * - un fallo de red en segundo plano es silencioso (no molesta ni bloquea);
 * - el progreso de descarga se refleja y el reinicio es explícito;
 * - en Android/iOS el updater no existe y no se llama al plugin.
 */
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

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

const { checkApi, relaunchApi, openUrlApi } = vi.hoisted(() => ({
  checkApi: vi.fn<(options?: unknown) => Promise<FakeUpdate | null>>(),
  relaunchApi: vi.fn<() => Promise<void>>(),
  openUrlApi: vi.fn<(url: string) => Promise<void>>(),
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

const {
  AUTO_CHECK_INTERVAL_MS,
  AUTO_CHECK_STORAGE_KEY,
  LAST_CHECK_STORAGE_KEY,
  RELEASES_URL,
  createUpdateStore,
} = await import('./update.svelte');

function fakeUpdate(overrides: Partial<FakeUpdate> = {}): FakeUpdate {
  return {
    version: '0.1.2',
    currentVersion: '0.1.1',
    date: '2026-12-20T00:00:00Z',
    body: 'Notas de la versión',
    downloadAndInstall: vi.fn<FakeUpdate['downloadAndInstall']>().mockResolvedValue(undefined),
    close: vi.fn<() => Promise<void>>().mockResolvedValue(undefined),
    ...overrides,
  };
}

describe('store de actualizaciones', () => {
  let storage: Map<string, string>;
  let now: number;

  beforeEach(() => {
    storage = new Map();
    now = 1_800_000_000_000;
    vi.stubGlobal('localStorage', {
      getItem: (key: string) => storage.get(key) ?? null,
      setItem: (key: string, value: string) => {
        storage.set(key, value);
      },
    });
    checkApi.mockReset().mockResolvedValue(null);
    relaunchApi.mockReset().mockResolvedValue(undefined);
    openUrlApi.mockReset().mockResolvedValue(undefined);
  });

  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it('en Android/iOS no hay updater: no consulta ni instala y ofrece releases', async () => {
    for (const platform of ['android', 'ios']) {
      const store = createUpdateStore({ platform, now: () => now });
      expect(store.supported).toBe(false);

      await store.startup();
      await store.checkNow();
      await store.install();

      expect(checkApi).not.toHaveBeenCalled();
      expect(store.phase).toBe('idle');
      await store.openReleases();
      expect(openUrlApi).toHaveBeenLastCalledWith(RELEASES_URL);
      store.dispose();
    }
  });

  it('al iniciar notifica una actualización disponible sin instalarla', async () => {
    const update = fakeUpdate();
    checkApi.mockResolvedValue(update);
    const store = createUpdateStore({ platform: 'windows', now: () => now });

    await store.startup();

    expect(checkApi).toHaveBeenCalledTimes(1);
    expect(store.phase).toBe('available');
    expect(store.notice).toEqual({
      version: '0.1.2',
      currentVersion: '0.1.1',
      date: '2026-12-20T00:00:00Z',
      body: 'Notas de la versión',
    });
    expect(store.notify).toBe(true);
    expect(update.downloadAndInstall).not.toHaveBeenCalled();
    expect(storage.get(LAST_CHECK_STORAGE_KEY)).toBe(String(now));
    store.dispose();
  });

  it('respeta la preferencia de no buscar automáticamente al iniciar', async () => {
    storage.set(AUTO_CHECK_STORAGE_KEY, '0');
    const store = createUpdateStore({ platform: 'linux', now: () => now });
    expect(store.autoCheck).toBe(false);

    await store.startup();
    expect(checkApi).not.toHaveBeenCalled();

    store.setAutoCheck(true);
    expect(storage.get(AUTO_CHECK_STORAGE_KEY)).toBe('1');
    await store.startup();
    expect(checkApi).toHaveBeenCalledTimes(1);
    store.dispose();
  });

  it('no repite la búsqueda automática dentro de las 24 h', async () => {
    const store = createUpdateStore({ platform: 'macos', now: () => now });
    await store.startup();
    expect(checkApi).toHaveBeenCalledTimes(1);

    now += AUTO_CHECK_INTERVAL_MS - 1;
    await store.startup();
    expect(checkApi).toHaveBeenCalledTimes(1);

    now += 1;
    await store.startup();
    expect(checkApi).toHaveBeenCalledTimes(2);
    store.dispose();
  });

  it('un error de red en segundo plano es silencioso y no marca la comprobación', async () => {
    checkApi.mockRejectedValue(new Error('sin conexión'));
    const store = createUpdateStore({ platform: 'windows', now: () => now });

    await store.startup();

    expect(store.phase).toBe('error');
    expect(store.errorKey).toBe('ui.update_error_check');
    expect(store.notify).toBe(false);
    expect(storage.has(LAST_CHECK_STORAGE_KEY)).toBe(false);
    store.dispose();
  });

  it('la búsqueda manual informa que ya se está al día', async () => {
    const store = createUpdateStore({ platform: 'windows', now: () => now });

    await store.checkNow();

    expect(checkApi).toHaveBeenCalledTimes(1);
    expect(store.phase).toBe('up-to-date');
    expect(store.notice).toBeNull();
    expect(store.notify).toBe(false);
    expect(storage.get(LAST_CHECK_STORAGE_KEY)).toBe(String(now));
    store.dispose();
  });

  it('la búsqueda manual muestra la actualización en ajustes sin banner de inicio', async () => {
    checkApi.mockResolvedValue(fakeUpdate());
    const store = createUpdateStore({ platform: 'windows', now: () => now });

    await store.checkNow();

    expect(store.phase).toBe('available');
    expect(store.notice?.version).toBe('0.1.2');
    expect(store.notify).toBe(false);
    store.dispose();
  });

  it('la búsqueda manual expone el error de comprobación', async () => {
    checkApi.mockRejectedValue(new Error('sin conexión'));
    const store = createUpdateStore({ platform: 'windows', now: () => now });

    await store.checkNow();

    expect(store.phase).toBe('error');
    expect(store.errorKey).toBe('ui.update_error_check');
    store.dispose();
  });

  it('no lanza dos comprobaciones simultáneas', async () => {
    let resolveCheck!: (value: FakeUpdate | null) => void;
    const pending = new Promise<FakeUpdate | null>((resolve) => {
      resolveCheck = resolve;
    });
    checkApi.mockReturnValue(pending);
    const store = createUpdateStore({ platform: 'windows', now: () => now });

    const first = store.checkNow();
    const second = store.checkNow();
    expect(checkApi).toHaveBeenCalledTimes(1);

    resolveCheck(null);
    await Promise.all([first, second]);
    expect(store.phase).toBe('up-to-date');
    store.dispose();
  });

  it('descarga con progreso, instala y queda a la espera de reinicio explícito', async () => {
    const update = fakeUpdate();
    update.downloadAndInstall = vi.fn<FakeUpdate['downloadAndInstall']>((onEvent) => {
      onEvent?.({ event: 'Started', data: { contentLength: 1000 } });
      onEvent?.({ event: 'Progress', data: { chunkLength: 250 } });
      expect(store.phase).toBe('downloading');
      expect(store.progress).toEqual({ downloaded: 250, total: 1000, percent: 25 });
      onEvent?.({ event: 'Progress', data: { chunkLength: 750 } });
      expect(store.progress).toEqual({ downloaded: 1000, total: 1000, percent: 100 });
      onEvent?.({ event: 'Finished' });
      expect(store.phase).toBe('installing');
      return Promise.resolve();
    });
    checkApi.mockResolvedValue(update);
    const store = createUpdateStore({ platform: 'windows', now: () => now });
    await store.checkNow();

    await store.install();

    expect(update.downloadAndInstall).toHaveBeenCalledTimes(1);
    expect(store.phase).toBe('restart');
    expect(store.progress.percent).toBe(100);
    expect(relaunchApi).not.toHaveBeenCalled();

    await store.restart();
    expect(relaunchApi).toHaveBeenCalledTimes(1);
    store.dispose();
  });

  it('si el tamaño total es desconocido no inventa porcentaje', async () => {
    const update = fakeUpdate();
    update.downloadAndInstall = vi.fn<FakeUpdate['downloadAndInstall']>((onEvent) => {
      onEvent?.({ event: 'Started', data: {} });
      onEvent?.({ event: 'Progress', data: { chunkLength: 120 } });
      expect(store.phase).toBe('downloading');
      expect(store.progress).toEqual({ downloaded: 120, total: null, percent: null });
      onEvent?.({ event: 'Finished' });
      return Promise.resolve();
    });
    checkApi.mockResolvedValue(update);
    const store = createUpdateStore({ platform: 'linux', now: () => now });
    await store.checkNow();

    await store.install();

    expect(store.phase).toBe('restart');
    expect(store.progress.percent).toBeNull();
    store.dispose();
  });

  it('un fallo de descarga o instalación permite reintentar', async () => {
    const update = fakeUpdate();
    update.downloadAndInstall = vi
      .fn<FakeUpdate['downloadAndInstall']>()
      .mockRejectedValueOnce(new Error('boom'))
      .mockResolvedValueOnce(undefined);
    checkApi.mockResolvedValue(update);
    const store = createUpdateStore({ platform: 'windows', now: () => now });
    await store.checkNow();

    await store.install();
    expect(store.phase).toBe('error');
    expect(store.errorKey).toBe('ui.update_error_install');
    expect(store.notice?.version).toBe('0.1.2');

    await store.install();
    expect(store.phase).toBe('restart');
    expect(store.errorKey).toBeNull();
    store.dispose();
  });

  it('si falla el reinicio lo informa y permite reintentarlo', async () => {
    checkApi.mockResolvedValue(fakeUpdate());
    const store = createUpdateStore({ platform: 'windows', now: () => now });
    await store.checkNow();
    await store.install();
    relaunchApi.mockRejectedValueOnce(new Error('no reinicia'));

    await store.restart();
    expect(store.phase).toBe('restart');
    expect(store.errorKey).toBe('ui.update_error_restart');

    await store.restart();
    expect(store.errorKey).toBeNull();
    expect(relaunchApi).toHaveBeenCalledTimes(2);
    store.dispose();
  });

  it('descartar el aviso oculta el banner pero conserva la actualización en ajustes', async () => {
    checkApi.mockResolvedValue(fakeUpdate());
    const store = createUpdateStore({ platform: 'windows', now: () => now });
    await store.startup();
    expect(store.notify).toBe(true);

    store.dismissNotice();

    expect(store.notify).toBe(false);
    expect(store.notice?.version).toBe('0.1.2');
    expect(store.phase).toBe('available');
    store.dispose();
  });

  it('no consulta ni descarta la actualización mientras descarga o instala', async () => {
    let finishDownload!: () => void;
    const downloadFinished = new Promise<void>((resolve) => {
      finishDownload = resolve;
    });
    let emit!: (event: FakeDownloadEvent) => void;
    const update = fakeUpdate();
    update.downloadAndInstall = vi.fn<FakeUpdate['downloadAndInstall']>(async (onEvent) => {
      emit = onEvent!;
      await downloadFinished;
    });
    checkApi.mockResolvedValue(update);
    const store = createUpdateStore({ platform: 'windows', now: () => now });
    await store.checkNow();

    const installing = store.install();
    emit({ event: 'Started', data: { contentLength: 100 } });
    expect(store.phase).toBe('downloading');

    await store.checkNow();
    await store.startup();
    expect(checkApi).toHaveBeenCalledTimes(1);
    expect(store.phase).toBe('downloading');
    expect(update.close).not.toHaveBeenCalled();

    finishDownload();
    await installing;
    expect(store.phase).toBe('restart');
    store.dispose();
  });

  it('dispose cierra la actualización pendiente', async () => {
    const update = fakeUpdate();
    checkApi.mockResolvedValue(update);
    const store = createUpdateStore({ platform: 'windows', now: () => now });
    await store.checkNow();

    store.dispose();

    expect(update.close).toHaveBeenCalledTimes(1);
  });

  it('dispose durante una comprobación en vuelo no escribe ni deja recursos abiertos', async () => {
    let resolveCheck!: (value: FakeUpdate | null) => void;
    const pending = new Promise<FakeUpdate | null>((resolve) => {
      resolveCheck = resolve;
    });
    const update = fakeUpdate();
    checkApi.mockReturnValue(pending);
    const store = createUpdateStore({ platform: 'windows', now: () => now });

    const inFlight = store.checkNow();
    store.dispose();
    resolveCheck(update);
    await inFlight;

    expect(store.notice).toBeNull();
    expect(store.notify).toBe(false);
    expect(update.close).toHaveBeenCalledTimes(1);
  });
});
