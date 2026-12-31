<script lang="ts">
  import { onDestroy, onMount, tick } from 'svelte';
  import { api } from '$lib/api/client';
  import type { AppError, AppStatusDto, PromptDetailDto } from '$lib/api/bindings';
  import { COMMUNITY_BUILD } from '$lib/config/features';
  import { createScrollSpy, revealSection, type ScrollSpy } from '$lib/dom/scroll';
  import { promptFieldForError } from '$lib/domain/prompt-form';
  import { t } from '$lib/i18n';
  import { hasCommunityConsent } from '$lib/stores/community-consent.svelte';
  import { createLibraryPrefsStore } from '$lib/stores/library-prefs.svelte';
  import { createSearchStore } from '$lib/stores/search.svelte';
  import { createTaxonomyStore } from '$lib/stores/taxonomy.svelte';
  import { createUpdateStore } from '$lib/stores/update.svelte';
  import AppShell from '$lib/components/AppShell.svelte';
  import ConfirmDialog from '$lib/components/ConfirmDialog.svelte';
  import EditorScreen from '$lib/components/EditorScreen.svelte';
  import Icon from '$lib/components/Icon.svelte';
  import LibraryScreen from '$lib/components/LibraryScreen.svelte';
  import PromptDetail from '$lib/components/PromptDetail.svelte';
  import SettingsScreen from '$lib/components/SettingsScreen.svelte';

  type SectionId = 'library' | 'editor' | 'settings';
  type CommunityView = 'community' | 'profile';
  type CommunityModule = typeof import('$lib/components/community');
  interface ToastPayload {
    kind: 'ok' | 'error';
    key: string;
    params?: Record<string, string | number>;
  }

  const search = createSearchStore();
  const taxonomy = createTaxonomyStore();
  const updates = createUpdateStore();
  const prefs = createLibraryPrefsStore();

  const TOAST_OK_MS = 3500;

  /** Anclas del documento único (ADR-038), en orden de aparición. */
  const SECTIONS: readonly { id: SectionId; elementId: string; headingId: string }[] = [
    { id: 'library', elementId: 'biblioteca', headingId: 'library-heading' },
    { id: 'editor', elementId: 'nuevo', headingId: 'editor-heading' },
    { id: 'settings', elementId: 'ajustes', headingId: 'settings-heading' },
  ];

  let appStatus = $state<AppStatusDto | null>(null);
  let recovering = $state(false);
  let activeScreen = $state<SectionId | CommunityView>('library');
  /** Vista de Comunidad en pantalla; `null` = el documento local de siempre. */
  let communityView = $derived(
    activeScreen === 'community' || activeScreen === 'profile' ? activeScreen : null,
  );
  let toast = $state<ToastPayload | null>(null);

  let activeDetail = $state<PromptDetailDto | null>(null);
  let detailBusy = $state(false);
  let detailHistoryPushed = false;
  let detailDirty = $state(false);
  let confirmingDetailClose = $state(false);

  let editorDirty = $state(false);
  let editorResetToken = $state(0);
  let pendingOpenId = $state<string | null>(null);

  /** Solo se rellena en la build con el Modo Comunidad (ADR-039). */
  let community = $state.raw<{
    ui: CommunityModule;
    store: ReturnType<CommunityModule['createCommunityStore']>;
  } | null>(null);

  let modalOpen = $derived(
    activeDetail !== null || pendingOpenId !== null || (community?.store.modalOpen ?? false),
  );

  let toastTimer: ReturnType<typeof setTimeout> | undefined;
  let scrollSpy: ScrollSpy | undefined;

  $effect(() => {
    clearTimeout(toastTimer);
    if (toast?.kind === 'ok') {
      toastTimer = setTimeout(() => (toast = null), TOAST_OK_MS);
    }
  });

  onMount(() => {
    void bootstrap();
    if (COMMUNITY_BUILD) void loadCommunity();
    scrollSpy = createScrollSpy(SECTIONS, (section) => {
      if (!communityView) activeScreen = section;
    });
    window.addEventListener('popstate', onPopState);
    window.addEventListener('beforeunload', onBeforeUnload);
    return () => {
      scrollSpy?.dispose();
      window.removeEventListener('popstate', onPopState);
      window.removeEventListener('beforeunload', onBeforeUnload);
    };
  });

  onDestroy(() => {
    clearTimeout(toastTimer);
    search.dispose();
    taxonomy.dispose();
    updates.dispose();
    community?.store.dispose();
  });

  /** Carga el código de Comunidad; no abre ninguna conexión por sí sola. */
  async function loadCommunity(): Promise<void> {
    const ui = await import('$lib/components/community');
    community = {
      ui,
      store: ui.createCommunityStore({
        onToast: handleToast,
        onImported: () => void refreshAfterSave(),
      }),
    };
  }

  async function bootstrap(): Promise<void> {
    const statusResult = await api.app.status();
    if (statusResult.ok) {
      appStatus = statusResult.value;
      if (!statusResult.value.ready) {
        return;
      }
    }
    // Aviso de actualización al iniciar: no bloquea la carga ni instala nada.
    void updates.startup();
    await Promise.all([taxonomy.load(), search.run()]);
    // El listado ya muestra su propio error (y su reintento recarga el vocabulario):
    // aquí solo se avisa si lo que falló fueron las categorías o etiquetas.
    if (taxonomy.errorCode && search.status !== 'error')
      toast = { kind: 'error', key: taxonomy.errorCode };
  }

  async function restoreStartupBackup(): Promise<void> {
    recovering = true;
    const res = await api.app.restoreBackup();
    recovering = false;
    if (!res.ok) {
      toast = { kind: 'error', key: res.error.code };
      return;
    }
    appStatus = res.value;
    if (res.value.ready) {
      showOkToast('ui.recovery_restored');
      await Promise.all([taxonomy.reload(), search.run()]);
    }
  }

  function showOkToast(key: string, params?: Record<string, string | number>): void {
    toast = { kind: 'ok', key, params };
  }

  function handleToast(payload: ToastPayload): void {
    toast = payload;
  }

  function onPopState(): void {
    if (!activeDetail) return;
    if (detailDirty) {
      // "Atrás" ya consumió la entrada: se repone y se pregunta antes de perder texto.
      history.pushState({ promptvaultDetail: true }, '');
      confirmingDetailClose = true;
      return;
    }
    detailHistoryPushed = false;
    resetDetail();
  }

  function resetDetail(): void {
    activeDetail = null;
    detailDirty = false;
    confirmingDetailClose = false;
    community?.store.closeDialog();
  }

  function onBeforeUnload(event: BeforeUnloadEvent): void {
    if (!editorDirty && !detailDirty) return;
    event.preventDefault();
    event.returnValue = '';
  }

  async function navigate(screen: SectionId | CommunityView): Promise<void> {
    const section = SECTIONS.find((entry) => entry.id === screen);
    const switchesView = communityView !== null || !section;
    activeScreen = screen;
    scrollSpy?.hold();
    if (switchesView) await tick();
    if (!section) {
      window.scrollTo(0, 0);
      const headingId = screen === 'profile' ? 'profile-heading' : 'community-view-heading';
      document.getElementById(headingId)?.focus({ preventScroll: true });
      return;
    }
    revealSection(
      document.getElementById(section.elementId),
      document.getElementById(section.headingId),
    );
  }

  /** Lleva el foco a la sección de actualizaciones desde el aviso de inicio. */
  function revealUpdates(): void {
    const heading = document.getElementById('updates-heading');
    revealSection(heading, heading);
  }

  function requestOpen(id: string): void {
    if (editorDirty) {
      pendingOpenId = id;
      return;
    }
    void openDetail(id);
  }

  function discardEditorAndOpen(): void {
    const id = pendingOpenId;
    pendingOpenId = null;
    editorDirty = false;
    editorResetToken += 1;
    if (id) void openDetail(id);
  }

  async function openDetail(id: string): Promise<void> {
    const res = await api.prompt.get(id);
    if (!res.ok) {
      if (res.error.code === 'prompt.not_found') prefs.forgetRecent(id);
      toast = { kind: 'error', key: res.error.code };
      return;
    }
    activeDetail = res.value;
    prefs.recordRecent(res.value.id, res.value.title);
    if (!detailHistoryPushed) {
      history.pushState({ promptvaultDetail: true }, '');
      detailHistoryPushed = true;
    }
  }

  /** Recarga el detalle abierto sin tocar el historial ni los recientes. */
  async function refreshDetail(id: string): Promise<void> {
    const res = await api.prompt.get(id);
    if (res.ok) {
      activeDetail = res.value;
    }
  }

  function requestCloseDetail(): void {
    if (detailDirty) {
      confirmingDetailClose = true;
      return;
    }
    closeDetail();
  }

  function closeDetail(): void {
    resetDetail();
    if (detailHistoryPushed) {
      detailHistoryPushed = false;
      history.back();
    }
  }

  async function copyPromptById(id: string): Promise<void> {
    const detailRes = await api.prompt.get(id);
    if (!detailRes.ok) {
      toast = { kind: 'error', key: detailRes.error.code };
      return;
    }
    await copyPromptDetail(detailRes.value, detailRes.value.body);
  }

  async function copyPromptDetail(detail: PromptDetailDto, body: string): Promise<void> {
    try {
      await navigator.clipboard.writeText(body);
    } catch {
      toast = { kind: 'error', key: 'ui.copy_failed' };
      return;
    }

    const eventId =
      typeof crypto !== 'undefined' && typeof crypto.randomUUID === 'function'
        ? crypto.randomUUID()
        : `copy-${Date.now()}-${Math.random()}`;
    await api.prompt.recordUsage({
      promptId: detail.id,
      clientEventId: eventId,
      kind: 'copy',
    });
    showOkToast('ui.copied');
    await search.refresh();
    if (activeDetail?.id === detail.id) {
      await refreshDetail(detail.id);
    }
  }

  async function toggleFavorite(id: string): Promise<void> {
    detailBusy = true;
    const res = await api.prompt.toggleFavorite(id);
    detailBusy = false;
    if (!res.ok) {
      toast = { kind: 'error', key: res.error.code };
      return;
    }
    await search.refresh();
    if (activeDetail?.id === id) {
      await refreshDetail(id);
    }
  }

  async function saveEdit(payload: {
    id: string;
    title: string | null;
    body: string;
    tags: string[];
    categoryId: string | null;
    editorNote: string | null;
  }): Promise<AppError | null> {
    detailBusy = true;
    const res = await api.prompt.update(payload);
    detailBusy = false;
    if (!res.ok) {
      if (promptFieldForError(res.error) === null) {
        toast = { kind: 'error', key: res.error.code };
      }
      return res.error;
    }
    showOkToast('ui.updated_notice');
    await Promise.all([search.refresh(), taxonomy.reload(), refreshDetail(payload.id)]);
    if (activeDetail?.id === payload.id) prefs.recordRecent(activeDetail.id, activeDetail.title);
    return null;
  }

  async function restoreVersion(promptId: string, versionNumber: string): Promise<void> {
    detailBusy = true;
    const res = await api.prompt.restoreVersion({ promptId, versionNumber });
    detailBusy = false;
    if (!res.ok) {
      toast = { kind: 'error', key: res.error.code };
      return;
    }
    showOkToast('ui.version_restored');
    await Promise.all([search.refresh(), refreshDetail(promptId)]);
  }

  async function trashPrompt(id: string): Promise<void> {
    detailBusy = true;
    const res = await api.prompt.trash(id);
    detailBusy = false;
    if (!res.ok) {
      toast = { kind: 'error', key: res.error.code };
      return;
    }
    closeDetail();
    showOkToast('ui.trashed_notice');
    await search.refresh();
  }

  async function restorePrompt(id: string): Promise<void> {
    detailBusy = true;
    const res = await api.prompt.restore(id);
    detailBusy = false;
    if (!res.ok) {
      toast = { kind: 'error', key: res.error.code };
      return;
    }
    closeDetail();
    showOkToast('ui.restored_notice');
    await search.refresh();
  }

  async function deleteForever(id: string): Promise<void> {
    detailBusy = true;
    const res = await api.prompt.deletePermanently(id);
    detailBusy = false;
    if (!res.ok) {
      toast = { kind: 'error', key: res.error.code };
      return;
    }
    closeDetail();
    prefs.forgetRecent(id);
    showOkToast('ui.deleted_notice');
    await Promise.all([search.refresh(), taxonomy.reload()]);
  }

  async function refreshAfterSave(): Promise<void> {
    await Promise.all([search.refresh(), taxonomy.reload()]);
  }

  async function refreshAfterImport(): Promise<void> {
    await Promise.all([taxonomy.reload(), search.run()]);
  }
</script>

<AppShell
  {activeScreen}
  inert={modalOpen}
  community={community !== null}
  connected={community !== null && hasCommunityConsent()}
  onNavigate={(screen: SectionId | CommunityView) => void navigate(screen)}
  onNewPrompt={() => void navigate('editor')}
>
  {#if updates.notify && updates.notice}
    <section class="panel update-notice" aria-labelledby="update-notice-heading">
      <div>
        <h2 id="update-notice-heading">{t('ui.updates_notice_heading')}</h2>
        <p>{t('ui.updates_notice', { version: updates.notice.version })}</p>
      </div>
      <div class="actions">
        <button type="button" class="btn btn-secondary" onclick={revealUpdates}>
          {t('ui.updates_view')}
        </button>
        <button
          type="button"
          class="btn btn-secondary"
          aria-label={t('ui.updates_dismiss_notice')}
          onclick={() => updates.dismissNotice()}
        >
          {t('ui.updates_dismiss')}
        </button>
      </div>
    </section>
  {/if}

  {#if appStatus && !appStatus.ready}
    <section class="panel recovery-panel" role="alert" aria-labelledby="recovery-title">
      <h2 id="recovery-title">{t('ui.recovery_title')}</h2>
      <p>{t('ui.recovery_body')}</p>
      {#if appStatus.error}
        <p class="field-error">{t(appStatus.error.code)}</p>
      {/if}
      {#if appStatus.hasBackup}
        <button
          type="button"
          class="btn btn-primary"
          disabled={recovering}
          onclick={() => void restoreStartupBackup()}
        >
          {t('ui.recovery_restore_btn')}
        </button>
      {/if}
    </section>
  {:else}
    <!-- Oculto, no desmontado: un borrador del editor sobrevive al cambio de vista. -->
    <div class="local-view" hidden={communityView !== null}>
      <LibraryScreen
        {search}
        {taxonomy}
        {prefs}
        onOpen={requestOpen}
        onCopy={(id: string) => void copyPromptById(id)}
        onToggleFavorite={(id: string) => void toggleFavorite(id)}
        onNewPrompt={() => void navigate('editor')}
        onToast={handleToast}
      />

      <EditorScreen
        {taxonomy}
        onSaved={refreshAfterSave}
        onToast={handleToast}
        onDirtyChange={(dirty: boolean) => (editorDirty = dirty)}
        resetToken={editorResetToken}
      />

      <SettingsScreen
        {updates}
        onToast={handleToast}
        onDataChanged={refreshAfterImport}
        onCommunityDisconnect={() => void community?.store.disconnect()}
      />
    </div>
    {#if community && communityView === 'community'}
      <community.ui.CommunityScreen store={community.store} />
    {:else if community && communityView === 'profile'}
      <community.ui.ProfileScreen store={community.store} />
    {/if}
  {/if}
</AppShell>

{#if activeDetail}
  <PromptDetail
    detail={activeDetail}
    categories={taxonomy.categories}
    categoryLabels={taxonomy.labels}
    busy={detailBusy}
    onClose={requestCloseDetail}
    onDirtyChange={(dirty: boolean) => (detailDirty = dirty)}
    onCopy={copyPromptDetail}
    onToggleFavorite={toggleFavorite}
    onSaveEdit={saveEdit}
    onRestoreVersion={restoreVersion}
    onTrash={trashPrompt}
    onRestorePrompt={restorePrompt}
    onDeleteForever={deleteForever}
    onPublish={community && hasCommunityConsent() ? community.store.requestPublish : undefined}
  />
{/if}

{#if community}
  <community.ui.CommunityDialogs store={community.store} />
{/if}

{#if confirmingDetailClose}
  <ConfirmDialog
    title={t('ui.unsaved_title')}
    body={t('ui.unsaved_edit_body')}
    cancelLabel={t('ui.unsaved_keep')}
    confirmLabel={t('ui.unsaved_edit_discard')}
    onCancel={() => (confirmingDetailClose = false)}
    onConfirm={closeDetail}
  />
{/if}

{#if pendingOpenId}
  <ConfirmDialog
    title={t('ui.unsaved_title')}
    body={t('ui.unsaved_body')}
    cancelLabel={t('ui.unsaved_keep')}
    confirmLabel={t('ui.unsaved_discard')}
    onCancel={() => (pendingOpenId = null)}
    onConfirm={discardEditorAndOpen}
  />
{/if}

<div class="toast-region" aria-live="polite">
  {#if toast}
    <div class="toast" data-kind={toast.kind} role={toast.kind === 'error' ? 'alert' : undefined}>
      <span>{t(toast.key, toast.params)}</span>
      <button
        type="button"
        class="toast-close"
        aria-label={t('ui.dismiss')}
        onclick={() => (toast = null)}
      >
        <Icon name="close" size={16} />
      </button>
    </div>
  {/if}
</div>

<style>
  .local-view:not([hidden]) {
    display: contents;
  }

  .update-notice {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
    border-color: var(--color-accent);
    background: var(--color-accent-soft);
  }

  .update-notice h2 {
    margin: 0 0 var(--space-1);
    font-size: var(--text-lg);
  }

  .update-notice p {
    margin: 0;
  }

  .recovery-panel {
    display: grid;
    gap: var(--space-4);
  }

  .recovery-panel p {
    margin: 0;
  }

  .recovery-panel .btn {
    justify-self: start;
  }

  .recovery-panel h2 {
    margin: 0;
    font-size: var(--text-xl);
  }

  .toast-region {
    position: fixed;
    inset-block-end: calc(var(--space-4) + var(--safe-bottom));
    inset-inline: var(--space-4);
    z-index: var(--z-toast);
    display: flex;
    justify-content: flex-end;
    pointer-events: none;
  }

  .toast {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    max-width: 28rem;
    padding: var(--space-2) var(--space-2) var(--space-2) var(--space-4);
    border: 1px solid var(--color-border);
    border-radius: var(--radius-sm);
    background: var(--color-surface);
    box-shadow: var(--shadow-overlay);
    pointer-events: auto;
    animation: toast-in var(--duration-base) var(--ease-standard);
  }

  .toast[data-kind='error'] {
    border-color: transparent;
    background: var(--color-danger);
    color: var(--color-on-danger);
  }

  .toast-close {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex: none;
    width: var(--control-height-sm);
    height: var(--control-height-sm);
    border: none;
    border-radius: var(--radius-sm);
    background: transparent;
    color: inherit;
    cursor: pointer;
  }

  .toast-close:hover {
    background: var(--color-hover-veil);
  }

  @keyframes toast-in {
    from {
      opacity: 0;
      transform: translateY(0.5rem);
    }
  }

  /* En móvil el toast se eleva por encima de la navegación inferior. */
  @media (max-width: 63.99rem) {
    .toast-region {
      inset-block-end: calc(var(--bottom-nav-height) + var(--space-3) + var(--safe-bottom));
    }
  }
</style>
