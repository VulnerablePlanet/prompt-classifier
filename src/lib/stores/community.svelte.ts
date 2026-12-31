/**
 * Estado del Modo Comunidad: sesión, catálogo, listas del perfil y diálogos.
 *
 * No abre ninguna conexión hasta que alguien llama a `enter()`, que las vistas
 * solo invocan con el consentimiento dado (ADR-044).
 */
import {
  communityApi,
  type AppError,
  type CommunityCollection,
  type CommunityCollectionItemDto,
  type CommunityMark,
  type CommunityPromptDto,
  type CommunityPromptSummaryDto,
  type CommunityViewerDto,
  type UserDto,
} from '$lib/api/community';
import { createPagedList, type PagedList } from './paged-list.svelte';

export type CommunitySort = 'recent' | 'stars' | 'popular';
export type AccountMode = 'login' | 'register' | 'verify' | 'forgot' | 'reset';

export interface PromptRef {
  id: string;
  title: string;
}

export type CommunityDialog =
  | { kind: 'account'; mode: AccountMode }
  | { kind: 'publish'; prompt: PromptRef }
  | { kind: 'report'; prompt: PromptRef }
  | { kind: 'withdraw'; prompt: PromptRef }
  | { kind: 'deleteAccount' };

export interface CommunityToast {
  kind: 'ok' | 'error';
  key: string;
}

const DEBOUNCE_MS = 300;
const SESSION_ERRORS = ['auth.unauthorized', 'auth.invalid_refresh'];
const NO_MARKS: CommunityViewerDto = { saved: false, starred: false, isAuthor: false };

interface Marks {
  viewer: CommunityViewerDto | null;
  starCount: string;
}

export function createCommunityStore(options: {
  onToast: (toast: CommunityToast) => void;
  /** Un prompt del catálogo pasó a la biblioteca local. */
  onImported: () => void;
}) {
  let session = $state<'unknown' | 'signedOut' | 'signedIn'>('unknown');
  let user = $state<UserDto | null>(null);
  /** El almacén seguro no está disponible: se puede explorar, no iniciar sesión. */
  let sessionErrorCode = $state<string | null>(null);

  let text = $state('');
  let sort = $state<CommunitySort>('recent');
  let tab = $state<CommunityCollection>('published');
  let detail = $state<CommunityPromptDto | null>(null);
  let dialog = $state<CommunityDialog | null>(null);
  let busy = $state(false);

  let afterLogin: (() => void) | null = null;
  let detailSequence = 0;
  let retryingAsGuest = false;
  let debounce: ReturnType<typeof setTimeout> | undefined;
  const marking: Record<string, boolean> = {};

  const catalog = createPagedList<CommunityPromptSummaryDto>(
    (cursor) =>
      communityApi.prompt.list({
        q: text.trim() || null,
        category: null,
        tag: null,
        sort,
        limit: null,
        cursor,
      }),
    (error) => {
      // El catálogo es público. Rust ya olvidó la sesión rechazada: se vuelve a
      // pedir como visita, una sola vez.
      if (!isSessionError(error)) return;
      dropSession();
      if (retryingAsGuest) return;
      retryingAsGuest = true;
      void catalog.load().finally(() => (retryingAsGuest = false));
    },
  );

  const collections: Record<CommunityCollection, PagedList<CommunityCollectionItemDto>> = {
    published: createCollection('published'),
    saved: createCollection('saved'),
    starred: createCollection('starred'),
  };

  function createCollection(collection: CommunityCollection) {
    return createPagedList<CommunityCollectionItemDto>(
      (cursor) => communityApi.prompt.collection({ collection, cursor }),
      (error) => {
        if (isSessionError(error)) dropSession();
      },
    );
  }

  function isSessionError(error: AppError): boolean {
    return SESSION_ERRORS.includes(error.code);
  }

  function dropSession(): void {
    session = 'signedOut';
    user = null;
    for (const list of Object.values(collections)) list.reset();
    patchAll(
      () => true,
      (marks) => ({ ...marks, viewer: null }),
    );
  }

  function fail(error: AppError): void {
    if (isSessionError(error)) dropSession();
    options.onToast({ kind: 'error', key: error.code });
  }

  async function loadSession(): Promise<void> {
    const res = await communityApi.account.status();
    if (!res.ok) {
      session = 'signedOut';
      sessionErrorCode = res.error.code;
      return;
    }
    sessionErrorCode = null;
    if (!res.value.authenticated) {
      session = 'signedOut';
      return;
    }
    session = 'signedIn';
    await loadUser();
  }

  async function loadUser(): Promise<void> {
    const res = await communityApi.account.me();
    if (res.ok) user = res.value;
    else if (isSessionError(res.error)) dropSession();
  }

  let entering: Promise<void> | null = null;

  /** Prepara la vista. Idempotente: volver a entrar no repite lo ya cargado. */
  async function enter(view: 'community' | 'profile'): Promise<void> {
    if (session === 'unknown') {
      entering ??= loadSession().finally(() => (entering = null));
      await entering;
    }
    if (view === 'community') {
      if (catalog.status === 'idle' || catalog.status === 'error') await catalog.load();
    } else if (session === 'signedIn') {
      if (!user) void loadUser();
      await collections[tab].load();
    }
  }

  function requireSession(action: () => void): void {
    if (session === 'signedIn') {
      action();
      return;
    }
    afterLogin = action;
    dialog = { kind: 'account', mode: 'login' };
  }

  async function login(email: string, password: string): Promise<AppError | null> {
    const res = await communityApi.account.login({ email, password });
    if (!res.ok) return res.error;
    session = 'signedIn';
    sessionErrorCode = null;
    user = res.value;
    dialog = null;
    const action = afterLogin;
    afterLogin = null;
    options.onToast({ kind: 'ok', key: 'ui.account_signed_in' });
    // Lo que ya estaba en pantalla se pidió como visita y le faltan las marcas.
    // La acción pendiente espera: una respuesta anterior a ella la desharía.
    await Promise.all([
      catalog.status === 'idle' ? undefined : catalog.load(),
      collections[tab].load(),
      detail ? refreshDetail(detail.id) : undefined,
    ]);
    action?.();
    return null;
  }

  async function endSession(
    request: () => ReturnType<typeof communityApi.account.logout>,
    toastKey: string,
  ): Promise<void> {
    busy = true;
    const res = await request();
    busy = false;
    if (!res.ok) {
      fail(res.error);
      return;
    }
    dialog = null;
    dropSession();
    options.onToast({ kind: 'ok', key: toastKey });
  }

  // ── Marcas ────────────────────────────────────────────────────────────────

  /** Aplica un cambio a todas las copias en pantalla de los prompts indicados. */
  function patchAll(matches: (id: string) => boolean, change: (marks: Marks) => Marks): void {
    function patch<T extends Marks & { id: string }>(prompt: T): T {
      if (!matches(prompt.id)) return prompt;
      return { ...prompt, ...change({ viewer: prompt.viewer, starCount: prompt.starCount }) };
    }
    catalog.update(patch);
    for (const list of Object.values(collections)) {
      list.update((item) => (item.prompt ? { ...item, prompt: patch(item.prompt) } : item));
    }
    if (detail) detail = patch(detail);
  }

  /** Copia vigente del prompt en pantalla, si queda alguna. */
  function findPrompt(id: string): Marks | null {
    if (detail?.id === id) return detail;
    const listed = catalog.items.find((item) => item.id === id);
    if (listed) return listed;
    for (const list of Object.values(collections)) {
      const item = list.items.find((entry) => entry.id === id);
      if (item?.prompt) return item.prompt;
    }
    return null;
  }

  async function applyMark(id: string, mark: CommunityMark, active: boolean): Promise<void> {
    const key = `${mark}:${id}`;
    if (marking[key]) return;
    marking[key] = true;

    const field = mark === 'save' ? 'saved' : 'starred';
    const viewer = findPrompt(id)?.viewer ?? NO_MARKS;
    const before = viewer[field];
    const show = (value: boolean, starCount: (current: string) => string) =>
      patchAll(
        (candidate) => candidate === id,
        (marks) => ({
          viewer: { ...(marks.viewer ?? NO_MARKS), [field]: value },
          starCount: starCount(marks.starCount),
        }),
      );
    // La estrella propia no suma al contador público (ADR-046).
    const delta = mark === 'star' && before !== active && !viewer.isAuthor ? (active ? 1 : -1) : 0;

    show(active, (count) => String(Math.max(0, Number(count) + delta)));
    const res = await communityApi.prompt.setMark({ id, mark, active });
    marking[key] = false;
    if (!res.ok) {
      show(before, (count) => String(Math.max(0, Number(count) - delta)));
      fail(res.error);
      return;
    }
    const { value } = res;
    show(value[field], () => value.starCount);
  }

  /** Alterna guardar o estrella; sin sesión, la pide y luego deja la marca puesta. */
  function toggleMark(prompt: Marks & { id: string }, mark: CommunityMark): void {
    const active = !(mark === 'save' ? prompt.viewer?.saved : prompt.viewer?.starred);
    requireSession(() => void applyMark(prompt.id, mark, active));
  }

  /** Quita de una lista algo que su autor retiró: ya no hay prompt que mostrar. */
  async function forget(id: string, mark: CommunityMark): Promise<void> {
    const res = await communityApi.prompt.setMark({ id, mark, active: false });
    if (res.ok) collections[mark === 'save' ? 'saved' : 'starred'].remove(id);
    else fail(res.error);
  }

  // ── Detalle ───────────────────────────────────────────────────────────────

  async function openDetail(id: string): Promise<void> {
    const current = ++detailSequence;
    const res = await communityApi.prompt.get(id);
    if (current !== detailSequence) return;
    if (res.ok) detail = res.value;
    else fail(res.error);
  }

  async function refreshDetail(id: string): Promise<void> {
    const res = await communityApi.prompt.get(id);
    if (res.ok && detail?.id === id) detail = res.value;
  }

  async function importToLibrary(id: string): Promise<void> {
    busy = true;
    const res = await communityApi.prompt.import(id);
    busy = false;
    if (!res.ok) {
      fail(res.error);
      return;
    }
    options.onToast({ kind: 'ok', key: 'ui.community_imported' });
    options.onImported();
  }

  async function copyBody(prompt: CommunityPromptDto): Promise<void> {
    try {
      await navigator.clipboard.writeText(prompt.body);
    } catch {
      options.onToast({ kind: 'error', key: 'ui.copy_failed' });
      return;
    }
    options.onToast({ kind: 'ok', key: 'ui.copied' });
    // El contador de copias es secundario: si falla, el texto ya está copiado.
    if (session === 'signedIn') void communityApi.prompt.recordCopy(prompt.id);
  }

  // ── Publicaciones ─────────────────────────────────────────────────────────

  function refreshPublished(): void {
    if (catalog.status !== 'idle') void catalog.load();
    if (collections.published.status !== 'idle') void collections.published.load();
  }

  async function publish(promptId: string, license: string): Promise<AppError | null> {
    const res = await communityApi.prompt.publish({ promptId, license });
    if (!res.ok) {
      if (isSessionError(res.error)) dropSession();
      return res.error;
    }
    dialog = null;
    options.onToast({ kind: 'ok', key: 'ui.publish_done' });
    refreshPublished();
    return null;
  }

  async function withdraw(id: string): Promise<void> {
    dialog = null;
    const res = await communityApi.prompt.withdraw(id);
    if (!res.ok) {
      fail(res.error);
      return;
    }
    catalog.remove(id);
    collections.published.remove(id);
    if (detail?.id === id) detail = null;
    options.onToast({ kind: 'ok', key: 'ui.withdraw_done' });
  }

  async function report(
    communityPromptId: string,
    reason: string,
    text: string,
  ): Promise<AppError | null> {
    const res = await communityApi.prompt.report({
      communityPromptId,
      reason,
      detail: text.trim() || null,
    });
    if (!res.ok) {
      if (isSessionError(res.error)) dropSession();
      return res.error;
    }
    dialog = null;
    options.onToast({ kind: 'ok', key: 'ui.report_done' });
    return null;
  }

  return {
    get session() {
      return session;
    },
    get user() {
      return user;
    },
    get sessionErrorCode() {
      return sessionErrorCode;
    },
    get text() {
      return text;
    },
    set text(value: string) {
      text = value;
      clearTimeout(debounce);
      debounce = setTimeout(() => void catalog.load(), DEBOUNCE_MS);
    },
    get sort() {
      return sort;
    },
    set sort(value: CommunitySort) {
      sort = value;
      clearTimeout(debounce);
      void catalog.load();
    },
    get tab() {
      return tab;
    },
    set tab(value: CommunityCollection) {
      tab = value;
      void collections[value].load();
    },
    get detail() {
      return detail;
    },
    get dialog() {
      return dialog;
    },
    get busy() {
      return busy;
    },
    get modalOpen() {
      return detail !== null || dialog !== null;
    },
    catalog,
    collections,
    enter,
    login,
    toggleMark,
    forget,
    openDetail,
    importToLibrary,
    copyBody,
    publish,
    withdraw,
    report,
    closeDetail(): void {
      detailSequence += 1;
      detail = null;
    },
    openAccount(mode: AccountMode): void {
      afterLogin = null;
      dialog = { kind: 'account', mode };
    },
    requestPublish: (prompt: PromptRef): void => {
      const open = () => requireSession(() => (dialog = { kind: 'publish', prompt }));
      if (session === 'unknown') void loadSession().then(open);
      else open();
    },
    requestReport(prompt: PromptRef): void {
      requireSession(() => (dialog = { kind: 'report', prompt }));
    },
    requestWithdraw: (prompt: PromptRef): void => {
      dialog = { kind: 'withdraw', prompt };
    },
    requestDeleteAccount(): void {
      dialog = { kind: 'deleteAccount' };
    },
    closeDialog(): void {
      afterLogin = null;
      dialog = null;
    },
    logout: () => endSession(communityApi.account.logout, 'ui.account_signed_out'),
    logoutEverywhere: () =>
      endSession(communityApi.account.logoutEverywhere, 'ui.account_signed_out_all'),
    deleteAccount: async () => {
      await endSession(communityApi.account.delete, 'ui.account_deleted');
      if (catalog.status !== 'idle') void catalog.load();
    },
    /** Al desactivar Comunidad no queda ninguna sesión en el dispositivo (ADR-044). */
    async disconnect(): Promise<void> {
      clearTimeout(debounce);
      dropSession();
      catalog.reset();
      // Sin almacén seguro no hay sesión que borrar: no es un fallo que contar.
      await communityApi.account.logout();
    },
    async exportAccount(): Promise<string | null> {
      busy = true;
      const res = await communityApi.account.export();
      busy = false;
      if (res.ok) return res.value.payloadJson;
      fail(res.error);
      return null;
    },
    dispose(): void {
      clearTimeout(debounce);
    },
  };
}

export type CommunityStore = ReturnType<typeof createCommunityStore>;
