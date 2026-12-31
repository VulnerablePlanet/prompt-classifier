/** Store de Comunidad: sesión, marcas optimistas y acciones que piden entrar. */
import { beforeEach, describe, expect, it, vi } from 'vitest';

import type { AppError, CommunityPromptSummaryDto } from '$lib/api/community';

const { prompt, account } = vi.hoisted(() => {
  const fn = () => vi.fn<(...args: unknown[]) => Promise<unknown>>();
  return {
    prompt: {
      list: fn(),
      get: fn(),
      collection: fn(),
      setMark: fn(),
      publish: fn(),
      withdraw: fn(),
      import: fn(),
      recordCopy: fn(),
      report: fn(),
    },
    account: { status: fn(), me: fn(), login: fn(), logout: fn(), delete: fn() },
  };
});
vi.mock('$lib/api/community', () => ({ communityApi: { prompt, account } }));

const { createCommunityStore } = await import('./community.svelte');

const ok = (value: unknown) => Promise.resolve({ ok: true, value });
const err = (code: string) =>
  Promise.resolve({
    ok: false,
    error: { kind: 'network', code, message: code, field: null } satisfies AppError,
  });
const user = { id: 'U', email: 'ana@example.com', emailVerified: true, createdAt: '' };

function item(overrides: Partial<CommunityPromptSummaryDto> = {}): CommunityPromptSummaryDto {
  return {
    id: 'A',
    title: 'Prompt',
    excerpt: 'Texto',
    authorName: 'Usuario X',
    tags: [],
    license: 'MIT',
    copyCount: '0',
    starCount: '4',
    publishedAt: '2026-10-02T12:00:00Z',
    viewer: { saved: false, starred: false, isAuthor: false },
    ...overrides,
  };
}

const page = (items: unknown[], nextCursor: string | null = null) => ok({ items, nextCursor });

function setup() {
  const onToast = vi.fn();
  const onImported = vi.fn();
  return { store: createCommunityStore({ onToast, onImported }), onToast, onImported };
}

async function signedIn(items = [item()]) {
  account.status.mockReturnValue(ok({ authenticated: true }));
  account.me.mockReturnValue(ok(user));
  prompt.list.mockReturnValue(page(items));
  const context = setup();
  await context.store.enter('community');
  return context;
}

describe('store de comunidad', () => {
  beforeEach(() => {
    for (const mock of [...Object.values(prompt), ...Object.values(account)]) mock.mockReset();
    prompt.collection.mockReturnValue(page([]));
  });

  it('no llama a nada hasta entrar en una vista', () => {
    setup();
    expect(account.status).not.toHaveBeenCalled();
    expect(prompt.list).not.toHaveBeenCalled();
  });

  it('muestra la estrella al instante y luego el valor del servidor', async () => {
    const { store } = await signedIn();
    let respond: (value: unknown) => void = () => undefined;
    prompt.setMark.mockReturnValue(new Promise((resolve) => (respond = resolve)));

    store.toggleMark(store.catalog.items[0], 'star');
    expect(store.catalog.items[0]).toMatchObject({ starCount: '5', viewer: { starred: true } });
    // Un doble clic no manda dos peticiones contradictorias.
    store.toggleMark(store.catalog.items[0], 'star');
    expect(prompt.setMark).toHaveBeenCalledTimes(1);
    expect(prompt.setMark).toHaveBeenCalledWith({ id: 'A', mark: 'star', active: true });

    respond({ ok: true, value: { saved: false, starred: true, starCount: '9' } });
    await vi.waitFor(() => expect(store.catalog.items[0].starCount).toBe('9'));
    expect(store.catalog.items[0].viewer?.saved).toBe(false);
  });

  it('deshace la marca y avisa si el servidor falla', async () => {
    const { store, onToast } = await signedIn();
    prompt.setMark.mockReturnValue(err('network.unreachable'));

    store.toggleMark(store.catalog.items[0], 'star');
    await vi.waitFor(() =>
      expect(onToast).toHaveBeenCalledWith({ kind: 'error', key: 'network.unreachable' }),
    );
    expect(store.catalog.items[0]).toMatchObject({ starCount: '4', viewer: { starred: false } });
  });

  it('guardar no toca las estrellas, y la estrella propia no suma', async () => {
    const own = item({ viewer: { saved: false, starred: false, isAuthor: true } });
    const { store } = await signedIn([own]);
    prompt.setMark.mockReturnValue(new Promise(() => undefined));

    store.toggleMark(own, 'save');
    store.toggleMark(own, 'star');
    expect(store.catalog.items[0]).toMatchObject({
      starCount: '4',
      viewer: { saved: true, starred: true, isAuthor: true },
    });
  });

  it('sin sesión pide entrar y después completa la acción pendiente', async () => {
    account.status.mockReturnValue(ok({ authenticated: false }));
    prompt.list.mockReturnValue(page([item({ viewer: null })]));
    const { store } = setup();
    await store.enter('community');

    store.toggleMark(store.catalog.items[0], 'save');
    expect(store.dialog).toEqual({ kind: 'account', mode: 'login' });
    expect(prompt.setMark).not.toHaveBeenCalled();

    account.login.mockReturnValue(ok(user));
    prompt.list.mockReturnValue(page([item()]));
    prompt.setMark.mockReturnValue(ok({ saved: true, starred: false, starCount: '4' }));
    expect(await store.login('ana@example.com', 'x')).toBeNull();
    expect(store.dialog).toBeNull();
    expect(prompt.setMark).toHaveBeenCalledWith({ id: 'A', mark: 'save', active: true });
    await vi.waitFor(() => expect(store.catalog.items[0].viewer?.saved).toBe(true));
  });

  it('cancelar el acceso olvida la acción pendiente', async () => {
    account.status.mockReturnValue(ok({ authenticated: false }));
    prompt.list.mockReturnValue(page([item({ viewer: null })]));
    const { store } = setup();
    await store.enter('community');
    store.toggleMark(store.catalog.items[0], 'save');
    store.closeDialog();
    account.login.mockReturnValue(ok(user));
    await store.login('ana@example.com', 'x');
    expect(prompt.setMark).not.toHaveBeenCalled();
  });

  it('una sesión caducada vuelve al catálogo público en vez de dejarlo roto', async () => {
    account.status.mockReturnValue(ok({ authenticated: true }));
    account.me.mockReturnValue(err('auth.invalid_refresh'));
    prompt.list
      .mockReturnValueOnce(err('auth.invalid_refresh'))
      .mockReturnValue(page([item({ viewer: null })]));
    const { store } = setup();
    await store.enter('community');
    await vi.waitFor(() => expect(store.catalog.status).toBe('ready'));
    expect(store.session).toBe('signedOut');
    expect(store.catalog.items).toHaveLength(1);
  });

  it('sin almacén seguro se puede explorar', async () => {
    account.status.mockReturnValue(err('community.unsupported_platform'));
    prompt.list.mockReturnValue(page([item({ viewer: null })]));
    const { store } = setup();
    await store.enter('community');
    expect(store.catalog.items).toHaveLength(1);
    expect(store.sessionErrorCode).toBe('community.unsupported_platform');
  });

  it('cargar más no duplica elementos repetidos entre páginas', async () => {
    const { store } = await signedIn();
    prompt.list.mockReturnValue(page([item()], 'c1'));
    await store.catalog.load();
    prompt.list.mockReturnValue(page([item(), item({ id: 'B' })]));
    await store.catalog.loadMore();
    expect(store.catalog.items.map((entry) => entry.id)).toEqual(['A', 'B']);
    expect(store.catalog.hasMore).toBe(false);
  });

  it('retirar quita la publicación de todas las listas', async () => {
    const { store } = await signedIn();
    prompt.withdraw.mockReturnValue(ok(null));
    await store.withdraw('A');
    expect(store.catalog.items).toHaveLength(0);
  });

  it('desconectar cierra la sesión del dispositivo y vacía lo cargado', async () => {
    const { store, onToast } = await signedIn();
    account.logout.mockReturnValue(err('community.unsupported_platform'));
    await store.disconnect();
    expect(account.logout).toHaveBeenCalledOnce();
    expect(store.session).toBe('signedOut');
    expect(store.catalog.items).toHaveLength(0);
    expect(onToast).not.toHaveBeenCalled();
  });

  it('importar avisa para refrescar la biblioteca', async () => {
    const { store, onImported } = await signedIn();
    prompt.import.mockReturnValue(ok({}));
    await store.importToLibrary('A');
    expect(onImported).toHaveBeenCalledOnce();
  });
});
