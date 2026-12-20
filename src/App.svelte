<script lang="ts">
  import { api } from '$lib/api/client';
  import type { AppError, AppStatusDto, PromptDetailDto, VaultExportDto } from '$lib/api/bindings';
  import { formatDate, getLocale, LOCALES, setLocale, t, tc, type Locale } from '$lib/i18n';
  import { createSearchStore } from '$lib/stores/search.svelte';
  import { createTaxonomyStore } from '$lib/stores/taxonomy.svelte';
  import { createUpdateStore } from '$lib/stores/update.svelte';
  import PromptCard from '$lib/components/PromptCard.svelte';
  import PromptDetail from '$lib/components/PromptDetail.svelte';
  import { onDestroy, onMount } from 'svelte';

  const search = createSearchStore();
  const taxonomy = createTaxonomyStore();
  const updates = createUpdateStore();

  let appStatus = $state<AppStatusDto | null>(null);
  let recovering = $state(false);

  let title = $state('');
  let body = $state('');
  let tags = $state('');
  let categoryId = $state<string | null>(null);
  let saving = $state(false);
  let toast = $state<{
    kind: 'ok' | 'error';
    key: string;
    params?: Record<string, string | number>;
  } | null>(null);

  let titleError = $state<string | null>(null);
  let bodyError = $state<string | null>(null);
  let tagsError = $state<string | null>(null);
  let categoryError = $state<string | null>(null);

  let bodyInput = $state<HTMLTextAreaElement>();
  let tagsInput = $state<HTMLInputElement>();

  // Creación rápida de categorías desde la UI (H-02).
  let showNewCategory = $state(false);
  let newCategoryName = $state('');
  let newCategoryParentId = $state<string | null>(null);
  let newCategoryError = $state<string | null>(null);
  let creatingCategory = $state(false);

  // Vista de detalle / edición / versiones.
  let activeDetail = $state<PromptDetailDto | null>(null);
  let detailBusy = $state(false);

  // Respaldo portátil JSON (H-10).
  let pasteBackupJson = $state('');
  let vaultBusy = $state(false);

  const MAX_TAGS_PER_PROMPT = 32;
  const MAX_SUGGESTIONS = 15;
  const TOAST_OK_MS = 3500;

  let tagList = $derived(
    tags
      .split(',')
      .map((tag) => tag.trim())
      .filter((tag) => tag.length > 0),
  );
  let suggestions = $derived(taxonomy.tagNames.slice(0, MAX_SUGGESTIONS));

  onMount(() => {
    void bootstrap();
  });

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

  let toastTimer: ReturnType<typeof setTimeout> | undefined;

  $effect(() => {
    clearTimeout(toastTimer);
    if (toast?.kind === 'ok') {
      toastTimer = setTimeout(() => (toast = null), TOAST_OK_MS);
    }
  });

  onDestroy(() => {
    clearTimeout(toastTimer);
    search.dispose();
    taxonomy.dispose();
    updates.dispose();
  });

  /** Lleva el foco a la sección de actualizaciones desde el aviso de inicio. */
  function revealUpdates(): void {
    const heading = document.getElementById('updates-heading');
    if (typeof heading?.scrollIntoView === 'function') {
      heading.scrollIntoView({ behavior: 'smooth', block: 'start' });
    }
    heading?.focus({ preventScroll: true });
  }

  function formatBytes(bytes: number): string {
    let value = bytes;
    let unit = 'B';
    for (const next of ['KB', 'MB', 'GB']) {
      if (value < 1024) break;
      value /= 1024;
      unit = next;
    }
    const digits = unit === 'B' || value >= 100 ? 0 : 1;
    return `${value.toFixed(digits)} ${unit}`;
  }

  function downloadStatusText(): string {
    const { percent, downloaded } = updates.progress;
    if (percent !== null) {
      return t('ui.updates_downloading_percent', { percent });
    }
    return t('ui.updates_downloading_bytes', { downloaded: formatBytes(downloaded) });
  }

  function showOkToast(key: string, params?: Record<string, string | number>): void {
    toast = { kind: 'ok', key, params };
  }

  function toggleTag(name: string): void {
    tags = (
      tagList.includes(name) ? tagList.filter((tag) => tag !== name) : [...tagList, name]
    ).join(', ');
    tagsError = null;
  }

  function showError(error: AppError): void {
    const key = error.code;
    if (error.field === 'title') {
      titleError = key;
    } else if (error.field === 'body') {
      bodyError = key;
      bodyInput?.focus();
    } else if (error.field === 'tags') {
      tagsError = key;
      tagsInput?.focus();
    } else if (error.code.startsWith('category.')) {
      categoryError = key;
    } else {
      toast = { kind: 'error', key };
    }
  }

  async function save(): Promise<void> {
    titleError = null;
    bodyError = null;
    tagsError = null;
    categoryError = null;

    if (!body.trim()) {
      bodyError = 'prompt.body.empty';
      bodyInput?.focus();
      return;
    }

    if (tagList.length > MAX_TAGS_PER_PROMPT) {
      tagsError = 'tag.too_many';
      tagsInput?.focus();
      return;
    }

    toast = null;
    saving = true;
    const result = await api.prompt.create({
      title: title.trim() ? title.trim() : null,
      body,
      tags: tagList,
      categoryId,
      source: 'editor',
    });
    saving = false;

    if (result.ok) {
      showOkToast('ui.saved');
      title = '';
      body = '';
      tags = '';
      bodyInput?.focus();
      await Promise.all([search.run(), taxonomy.reload()]);
    } else {
      showError(result.error);
    }
  }

  async function createCategory(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    newCategoryError = null;
    if (!newCategoryName.trim()) {
      newCategoryError = 'category.name.empty';
      return;
    }

    creatingCategory = true;
    const res = await api.category.create({
      name: newCategoryName.trim(),
      parentId: newCategoryParentId,
    });
    creatingCategory = false;

    if (!res.ok) {
      newCategoryError = res.error.code;
      return;
    }

    newCategoryName = '';
    newCategoryParentId = null;
    showNewCategory = false;
    categoryId = res.value.id;
    showOkToast('ui.category_created');
    await taxonomy.reload();
  }

  async function openDetail(id: string): Promise<void> {
    const res = await api.prompt.get(id);
    if (res.ok) {
      activeDetail = res.value;
    } else {
      toast = { kind: 'error', key: res.error.code };
    }
  }

  async function copyPromptById(id: string): Promise<void> {
    const detailRes = await api.prompt.get(id);
    if (!detailRes.ok) {
      toast = { kind: 'error', key: detailRes.error.code };
      return;
    }
    await copyPromptDetail(detailRes.value);
  }

  async function copyPromptDetail(detail: PromptDetailDto): Promise<void> {
    try {
      await navigator.clipboard.writeText(detail.body);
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
    await search.run();
    if (activeDetail?.id === detail.id) {
      await openDetail(detail.id);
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
    await search.run();
    if (activeDetail?.id === id) {
      await openDetail(id);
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
      if (!res.error.field) {
        toast = { kind: 'error', key: res.error.code };
      }
      return res.error;
    }
    showOkToast('ui.updated_notice');
    await Promise.all([search.run(), taxonomy.reload(), openDetail(payload.id)]);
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
    await Promise.all([search.run(), openDetail(promptId)]);
  }

  async function trashPrompt(id: string): Promise<void> {
    detailBusy = true;
    const res = await api.prompt.trash(id);
    detailBusy = false;
    if (!res.ok) {
      toast = { kind: 'error', key: res.error.code };
      return;
    }
    activeDetail = null;
    showOkToast('ui.trashed_notice');
    await search.run();
  }

  async function restorePrompt(id: string): Promise<void> {
    detailBusy = true;
    const res = await api.prompt.restore(id);
    detailBusy = false;
    if (!res.ok) {
      toast = { kind: 'error', key: res.error.code };
      return;
    }
    activeDetail = null;
    showOkToast('ui.restored_notice');
    await search.run();
  }

  async function deleteForever(id: string): Promise<void> {
    detailBusy = true;
    const res = await api.prompt.deletePermanently(id);
    detailBusy = false;
    if (!res.ok) {
      toast = { kind: 'error', key: res.error.code };
      return;
    }
    activeDetail = null;
    showOkToast('ui.deleted_notice');
    await Promise.all([search.run(), taxonomy.reload()]);
  }

  async function exportVault(mode: 'download' | 'copy'): Promise<void> {
    vaultBusy = true;
    const res = await api.vault.export();
    vaultBusy = false;
    if (!res.ok) {
      toast = { kind: 'error', key: res.error.code };
      return;
    }
    const json = JSON.stringify(res.value, null, 2);
    if (mode === 'copy') {
      try {
        await navigator.clipboard.writeText(json);
        showOkToast('ui.export_copied');
      } catch {
        toast = { kind: 'error', key: 'ui.copy_failed' };
      }
      return;
    }

    const blob = new Blob([json], { type: 'application/json' });
    const url = URL.createObjectURL(blob);
    const link = document.createElement('a');
    link.href = url;
    link.download = `promptvault-backup-${new Date().toISOString().slice(0, 10)}.json`;
    link.click();
    URL.revokeObjectURL(url);
    showOkToast('ui.export_ready');
  }

  async function importFromText(raw: string): Promise<boolean> {
    let parsed: VaultExportDto;
    try {
      parsed = JSON.parse(raw) as VaultExportDto;
    } catch {
      toast = { kind: 'error', key: 'ui.import_invalid_json' };
      return false;
    }

    vaultBusy = true;
    const res = await api.vault.import(parsed);
    vaultBusy = false;
    if (!res.ok) {
      toast = { kind: 'error', key: res.error.code };
      return false;
    }
    showOkToast('ui.import_summary', {
      imported: res.value.promptsImported,
      skipped: res.value.promptsSkipped,
      categories: res.value.categoriesCreated,
    });
    await Promise.all([taxonomy.reload(), search.run()]);
    return true;
  }

  async function onImportFile(event: Event): Promise<void> {
    const input = event.currentTarget as HTMLInputElement;
    const file = input.files?.[0];
    if (!file) return;
    const textContent = await file.text();
    await importFromText(textContent);
    input.value = '';
  }

  async function onImportPaste(): Promise<void> {
    if (!pasteBackupJson.trim()) return;
    if (await importFromText(pasteBackupJson)) {
      pasteBackupJson = '';
    }
  }

  function submit(event: SubmitEvent): void {
    event.preventDefault();
    void save();
  }

  function onBodyKeydown(event: KeyboardEvent): void {
    if (event.key === 'Enter' && (event.ctrlKey || event.metaKey)) {
      event.preventDefault();
      void save();
    }
  }

  let isSearching = $derived(search.status === 'loading');

  let resultsLabel = $derived.by(() => {
    if (isSearching) return t('ui.searching');
    if (search.status === 'error') return t(search.errorCode ?? 'unexpected');
    if (!search.hasResults) {
      if (search.text.trim()) return t('ui.no_results');
      return search.trashedOnly ? t('ui.empty_trash') : t('ui.empty_library');
    }
    return search.hasMore
      ? t('ui.results_partial', { count: search.items.length })
      : tc('ui.results', search.items.length);
  });
</script>

<div class="app">
  <header class="app-header">
    <div>
      <h1>{t('ui.title')}</h1>
      <p>{t('ui.subtitle')} · <span class="privacy-pill">{t('ui.privacy_badge')}</span></p>
    </div>
    <div class="language">
      <label class="field-label" for="app-language">{t('ui.language_label')}</label>
      <select
        id="app-language"
        class="control"
        value={getLocale()}
        onchange={(event) => setLocale(event.currentTarget.value as Locale)}
      >
        {#each LOCALES as option (option.code)}
          <option value={option.code} lang={option.code}>{option.name}</option>
        {/each}
      </select>
    </div>
  </header>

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
          {t('ui.cancel')}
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
    <main>
      <section class="panel" aria-labelledby="editor-heading">
        <h2 id="editor-heading">{t('ui.new_prompt')}</h2>
        <form class="editor" novalidate onsubmit={submit}>
          <div class="field">
            <label class="field-label" for="prompt-title">{t('ui.title_label')}</label>
            <input
              id="prompt-title"
              class="control"
              type="text"
              placeholder={t('ui.title_placeholder')}
              aria-invalid={titleError !== null}
              bind:value={title}
              oninput={() => (titleError = null)}
            />
            {#if titleError}
              <p class="field-error">{t(titleError)}</p>
            {/if}
          </div>

          <div class="field">
            <label class="field-label" for="prompt-body">{t('ui.body_label')}</label>
            <textarea
              id="prompt-body"
              class="control"
              rows="5"
              placeholder={t('ui.body_placeholder')}
              aria-required="true"
              aria-invalid={bodyError !== null}
              aria-describedby={bodyError ? 'prompt-body-error' : undefined}
              bind:this={bodyInput}
              bind:value={body}
              oninput={() => (bodyError = null)}
              onkeydown={onBodyKeydown}
            ></textarea>
            {#if bodyError}
              <p id="prompt-body-error" class="field-error">{t(bodyError)}</p>
            {/if}
          </div>

          <div class="field-row">
            <div class="field">
              <div class="label-with-action">
                <label class="field-label" for="prompt-category">{t('ui.category_label')}</label>
                <button
                  type="button"
                  class="link-btn"
                  onclick={() => {
                    showNewCategory = !showNewCategory;
                    newCategoryError = null;
                  }}
                >
                  {t('ui.new_category_toggle')}
                </button>
              </div>
              <select
                id="prompt-category"
                class="control"
                aria-invalid={categoryError !== null}
                aria-describedby={categoryError ? 'prompt-category-error' : undefined}
                bind:value={categoryId}
                onchange={() => (categoryError = null)}
              >
                <option value={null}>{t('ui.category_none')}</option>
                {#each taxonomy.categories as category (category.id)}
                  <option value={category.id}
                    >{taxonomy.labels[category.id] ?? category.name}</option
                  >
                {/each}
              </select>
              {#if categoryError}
                <p id="prompt-category-error" class="field-error">{t(categoryError)}</p>
              {/if}
            </div>

            <div class="field">
              <label class="field-label" for="prompt-tags">{t('ui.tags_label')}</label>
              <input
                id="prompt-tags"
                class="control"
                type="text"
                autocomplete="off"
                aria-invalid={tagsError !== null}
                aria-describedby={tagsError ? 'tags-error tags-hint' : 'tags-hint'}
                bind:this={tagsInput}
                bind:value={tags}
                oninput={() => (tagsError = null)}
              />
              {#if tagsError}
                <p id="tags-error" class="field-error">{t(tagsError)}</p>
              {/if}
              <p id="tags-hint" class="field-hint">{t('ui.tags_hint')}</p>
            </div>
          </div>

          {#if suggestions.length > 0}
            <div class="suggestions" role="group" aria-labelledby="suggestions-label">
              <span id="suggestions-label" class="suggestions-label"
                >{t('ui.suggestions_label')}</span
              >
              {#each suggestions as suggestion (suggestion)}
                <button
                  type="button"
                  class="chip"
                  aria-pressed={tagList.includes(suggestion)}
                  onclick={() => toggleTag(suggestion)}>{suggestion}</button
                >
              {/each}
            </div>
          {/if}

          <div class="actions">
            <button type="submit" class="btn btn-primary" disabled={saving} aria-busy={saving}>
              {saving ? t('ui.saving') : t('ui.save')}
            </button>
            <span class="shortcut-hint">{t('ui.shortcut_hint')}</span>
          </div>
        </form>

        {#if showNewCategory}
          <form class="inline-category" novalidate onsubmit={(e) => void createCategory(e)}>
            <div class="field-row">
              <div class="field">
                <label class="field-label" for="new-cat-name">{t('ui.category_name_label')}</label>
                <input
                  id="new-cat-name"
                  class="control"
                  type="text"
                  placeholder={t('ui.category_name_placeholder')}
                  bind:value={newCategoryName}
                />
              </div>
              <div class="field">
                <label class="field-label" for="new-cat-parent"
                  >{t('ui.category_parent_label')}</label
                >
                <select id="new-cat-parent" class="control" bind:value={newCategoryParentId}>
                  <option value={null}>{t('ui.category_none')}</option>
                  {#each taxonomy.categories as category (category.id)}
                    <option value={category.id}
                      >{taxonomy.labels[category.id] ?? category.name}</option
                    >
                  {/each}
                </select>
              </div>
            </div>
            {#if newCategoryError}
              <p class="field-error">{t(newCategoryError)}</p>
            {/if}
            <div class="actions">
              <button type="submit" class="btn btn-secondary" disabled={creatingCategory}>
                {t('ui.category_create_btn')}
              </button>
            </div>
          </form>
        {/if}
      </section>

      <section class="panel" aria-labelledby="search-heading">
        <h2 id="search-heading">{t('ui.search_heading')}</h2>
        <div class="field">
          <label class="field-label" for="library-search">{t('ui.search_label')}</label>
          <input
            id="library-search"
            type="search"
            class="control"
            aria-controls="search-results"
            value={search.text}
            oninput={(event) => {
              search.text = event.currentTarget.value;
            }}
            placeholder={t('ui.search_placeholder')}
          />
        </div>

        <div class="filter-bar">
          <div class="field filter-category">
            <label class="field-label" for="filter-category">{t('ui.filter_category_label')}</label>
            <select
              id="filter-category"
              class="control"
              value={search.categoryId}
              onchange={(event) => {
                const value = event.currentTarget.value;
                search.categoryId = value ? value : null;
              }}
            >
              <option value={null}>{t('ui.filter_all_categories')}</option>
              {#each taxonomy.categories as category (category.id)}
                <option value={category.id}>{taxonomy.labels[category.id] ?? category.name}</option>
              {/each}
            </select>
          </div>
          <div class="filter-chips">
            <button
              type="button"
              class="chip"
              aria-pressed={search.favoritesOnly}
              onclick={() => (search.favoritesOnly = !search.favoritesOnly)}
            >
              ★ {t('ui.filter_favorites')}
            </button>
            <button
              type="button"
              class="chip"
              aria-pressed={search.trashedOnly}
              onclick={() => (search.trashedOnly = !search.trashedOnly)}
            >
              {t('ui.filter_trash')}
            </button>
          </div>
        </div>

        <p class="results-status" role="status">{resultsLabel}</p>
        <ul id="search-results" class="results" aria-busy={isSearching}>
          {#each search.items as hit (hit.id)}
            <li>
              <PromptCard
                {hit}
                onOpen={(id: string) => void openDetail(id)}
                onCopy={(id: string) => void copyPromptById(id)}
                onToggleFavorite={(id: string) => void toggleFavorite(id)}
              />
            </li>
          {/each}
        </ul>
        {#if search.hasMore && !isSearching}
          <div class="load-more">
            {#if search.moreErrorCode}
              <p class="field-error" role="alert">{t(search.moreErrorCode)}</p>
            {/if}
            <button
              type="button"
              class="btn btn-secondary"
              aria-controls="search-results"
              aria-busy={search.loadingMore}
              disabled={search.loadingMore}
              onclick={() => void search.loadMore()}
            >
              {search.loadingMore ? t('ui.loading_more') : t('ui.load_more')}
            </button>
          </div>
        {/if}
      </section>

      <section class="panel vault-panel" aria-labelledby="vault-heading">
        <h2 id="vault-heading">{t('ui.vault_heading')}</h2>
        <p class="field-hint">{t('ui.vault_description')}</p>
        <div class="actions">
          <button
            type="button"
            class="btn btn-secondary"
            disabled={vaultBusy}
            onclick={() => void exportVault('download')}
          >
            {t('ui.export_json')}
          </button>
          <button
            type="button"
            class="btn btn-secondary"
            disabled={vaultBusy}
            onclick={() => void exportVault('copy')}
          >
            {t('ui.copy_json')}
          </button>
        </div>
        <div class="field-row">
          <div class="field">
            <label class="field-label" for="vault-import-file">{t('ui.import_file_label')}</label>
            <input
              id="vault-import-file"
              class="control"
              type="file"
              accept="application/json,.json"
              disabled={vaultBusy}
              onchange={(e) => void onImportFile(e)}
            />
          </div>
          <div class="field">
            <label class="field-label" for="vault-import-paste">{t('ui.import_paste_label')}</label>
            <div class="paste-row">
              <input
                id="vault-import-paste"
                class="control"
                type="text"
                bind:value={pasteBackupJson}
              />
              <button
                type="button"
                class="btn btn-secondary"
                disabled={vaultBusy || !pasteBackupJson.trim()}
                onclick={() => void onImportPaste()}
              >
                {t('ui.import_paste_btn')}
              </button>
            </div>
          </div>
        </div>
      </section>

      <section class="panel updates-panel" aria-labelledby="updates-heading">
        <h2 id="updates-heading" tabindex="-1">{t('ui.updates_heading')}</h2>
        {#if updates.supported}
          <p class="field-hint">{t('ui.updates_description')}</p>
          <label class="checkbox-row">
            <input
              type="checkbox"
              checked={updates.autoCheck}
              onchange={(event) => updates.setAutoCheck(event.currentTarget.checked)}
            />
            <span>{t('ui.updates_auto_label')}</span>
          </label>
          <div class="actions">
            <button
              type="button"
              class="btn btn-secondary"
              aria-busy={updates.phase === 'checking'}
              disabled={updates.phase === 'checking' ||
                updates.phase === 'downloading' ||
                updates.phase === 'installing'}
              onclick={() => void updates.checkNow()}
            >
              {t('ui.updates_check_btn')}
            </button>
          </div>

          <div class="update-status" aria-live="polite">
            {#if updates.phase === 'idle'}
              <p class="field-hint">{t('ui.updates_idle')}</p>
            {:else if updates.phase === 'checking'}
              <p>{t('ui.updates_checking')}</p>
            {:else if updates.phase === 'up-to-date'}
              <p>{t('ui.updates_up_to_date')}</p>
            {:else if updates.phase === 'error' && !updates.notice}
              <p class="field-error">{t(updates.errorKey ?? 'unexpected')}</p>
            {/if}

            {#if updates.notice}
              <div class="update-card">
                <p class="update-version">
                  {t('ui.updates_available', {
                    version: updates.notice.version,
                    currentVersion: updates.notice.currentVersion,
                  })}
                </p>
                {#if updates.notice.date}
                  <p class="field-hint">
                    {t('ui.updates_released', { date: formatDate(updates.notice.date) })}
                  </p>
                {/if}
                {#if updates.notice.body}
                  <p class="update-notes">{updates.notice.body}</p>
                {/if}

                {#if updates.phase === 'downloading'}
                  <p>{downloadStatusText()}</p>
                  <div
                    class="progress"
                    role="progressbar"
                    aria-label={t('ui.updates_progress_label')}
                    aria-valuemin="0"
                    aria-valuemax="100"
                    aria-valuenow={updates.progress.percent ?? undefined}
                    aria-valuetext={downloadStatusText()}
                  >
                    <div
                      class="progress-bar"
                      class:indeterminate={updates.progress.percent === null}
                      style={updates.progress.percent !== null
                        ? `width: ${updates.progress.percent}%`
                        : undefined}
                    ></div>
                  </div>
                {:else if updates.phase === 'installing'}
                  <p>{t('ui.updates_installing')}</p>
                {:else if updates.phase === 'available'}
                  <div class="actions">
                    <button
                      type="button"
                      class="btn btn-primary"
                      onclick={() => void updates.install()}
                    >
                      {t('ui.updates_install_btn')}
                    </button>
                  </div>
                {:else if updates.phase === 'error'}
                  <p class="field-error">{t(updates.errorKey ?? 'unexpected')}</p>
                  <div class="actions">
                    <button
                      type="button"
                      class="btn btn-primary"
                      onclick={() => void updates.install()}
                    >
                      {t('ui.updates_install_btn')}
                    </button>
                  </div>
                {:else if updates.phase === 'restart'}
                  <p>
                    {t('ui.updates_restart', { version: updates.notice.version })}
                  </p>
                  {#if updates.errorKey}
                    <p class="field-error">{t(updates.errorKey)}</p>
                  {/if}
                  <div class="actions">
                    <button
                      type="button"
                      class="btn btn-primary"
                      onclick={() => void updates.restart()}
                    >
                      {t('ui.updates_restart_btn')}
                    </button>
                  </div>
                {/if}
              </div>
            {/if}
          </div>
        {:else}
          <p class="field-hint">{t('ui.updates_mobile_unavailable')}</p>
          <div class="actions">
            <button
              type="button"
              class="btn btn-secondary"
              onclick={() => void updates.openReleases()}
            >
              {t('ui.updates_open_releases')}
            </button>
          </div>
        {/if}
      </section>
    </main>
  {/if}

  {#if activeDetail}
    <PromptDetail
      detail={activeDetail}
      categories={taxonomy.categories}
      categoryLabels={taxonomy.labels}
      busy={detailBusy}
      onClose={() => (activeDetail = null)}
      onCopy={copyPromptDetail}
      onToggleFavorite={toggleFavorite}
      onSaveEdit={saveEdit}
      onRestoreVersion={restoreVersion}
      onTrash={trashPrompt}
      onRestorePrompt={restorePrompt}
      onDeleteForever={deleteForever}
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
          onclick={() => (toast = null)}>×</button
        >
      </div>
    {/if}
  </div>
</div>

<style>
  .app {
    max-width: var(--content-width);
    margin-inline: auto;
  }

  .app-header {
    display: flex;
    flex-wrap: wrap;
    align-items: flex-start;
    justify-content: space-between;
    gap: var(--space-4);
    margin-block-end: var(--space-6);
  }
  .language {
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }
  .language .control {
    width: auto;
  }
  h1 {
    margin: 0;
    font-size: var(--text-xl);
  }
  .app-header p {
    margin: var(--space-1) 0 0;
    color: var(--color-text-muted);
  }
  .privacy-pill {
    font-size: var(--text-xs);
    font-weight: 600;
  }

  .panel + .panel {
    margin-block-start: var(--space-6);
  }
  h2 {
    margin: 0 0 var(--space-4);
    font-size: var(--text-lg);
  }
  .update-notice {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
    margin-block-end: var(--space-6);
    border-color: var(--color-accent);
    background: var(--color-accent-soft);
  }
  .update-notice h2 {
    margin: 0 0 var(--space-1);
  }
  .update-notice p {
    margin: 0;
  }
  .updates-panel {
    display: grid;
    gap: var(--space-3);
  }
  .updates-panel h2:focus-visible {
    outline: 2px solid var(--color-accent);
    outline-offset: 2px;
    border-radius: var(--radius-sm);
  }
  .checkbox-row {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    font-size: var(--text-sm);
  }
  .checkbox-row input {
    accent-color: var(--color-accent);
  }
  .update-status {
    display: grid;
    gap: var(--space-3);
  }
  .update-status p {
    margin: 0;
  }
  .update-card {
    display: grid;
    gap: var(--space-2);
    padding: var(--space-3);
    border: 1px solid var(--color-border);
    border-radius: var(--radius-md);
    background: var(--color-surface);
  }
  .update-version {
    font-weight: 600;
  }
  .update-notes {
    max-height: 12rem;
    overflow: auto;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    font-size: var(--text-sm);
    color: var(--color-text-muted);
  }
  .progress {
    height: 0.5rem;
    overflow: hidden;
    border-radius: var(--radius-sm);
    background: var(--color-border);
  }
  .progress-bar {
    height: 100%;
    border-radius: inherit;
    background: var(--color-accent);
    transition: width var(--duration-base) var(--ease-standard);
  }
  .progress-bar.indeterminate {
    width: 35%;
    animation: progress-indeterminate 1.2s ease-in-out infinite;
  }
  @keyframes progress-indeterminate {
    from {
      transform: translateX(-100%);
    }
    to {
      transform: translateX(300%);
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .progress-bar {
      transition: none;
    }
    .progress-bar.indeterminate {
      width: 100%;
      animation: none;
      opacity: 0.5;
    }
  }

  .editor,
  .vault-panel,
  .recovery-panel {
    display: grid;
    gap: var(--space-4);
  }
  .inline-category {
    margin-top: var(--space-4);
    padding: var(--space-3);
    border: 1px solid var(--color-border);
    border-radius: var(--radius-md);
    background: var(--color-surface);
    display: grid;
    gap: var(--space-3);
  }
  .label-with-action {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: var(--space-2);
  }
  .link-btn {
    padding: 0;
    border: none;
    background: transparent;
    color: var(--color-on-accent-soft);
    font-size: var(--text-xs);
    font-weight: 600;
    cursor: pointer;
    text-decoration: underline;
  }
  .field-row {
    display: grid;
    gap: var(--space-4);
    align-items: start;
  }
  @media (min-width: 40rem) {
    .field-row {
      grid-template-columns: minmax(0, 1fr) minmax(0, 2fr);
    }
  }

  .filter-bar {
    display: flex;
    flex-wrap: wrap;
    align-items: flex-end;
    justify-content: space-between;
    gap: var(--space-3);
    margin-top: var(--space-3);
  }
  .filter-category {
    flex: 1 1 14rem;
  }
  .filter-chips {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
  }
  .paste-row {
    display: flex;
    gap: var(--space-2);
  }

  .suggestions {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-2);
  }
  .suggestions-label {
    font-size: var(--text-sm);
    color: var(--color-text-muted);
    margin-inline-end: var(--space-1);
  }

  .actions {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-3);
  }
  .shortcut-hint {
    font-size: var(--text-sm);
    color: var(--color-text-muted);
  }
  @media (pointer: coarse) {
    .shortcut-hint {
      display: none;
    }
  }

  .results-status {
    margin: var(--space-3) 0;
    font-size: var(--text-sm);
    color: var(--color-text-muted);
  }
  .results {
    display: grid;
    gap: var(--space-2);
    margin: 0;
    padding: 0;
    list-style: none;
    transition: opacity var(--duration-base) var(--ease-standard);
  }
  .results[aria-busy='true'] {
    opacity: 0.6;
  }

  .load-more {
    display: grid;
    justify-items: center;
    gap: var(--space-2);
    margin-block-start: var(--space-4);
  }

  .toast-region {
    position: fixed;
    inset-block-end: var(--space-4);
    inset-inline: var(--space-4);
    z-index: 30;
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
    flex: none;
    width: 2rem;
    height: 2rem;
    border: none;
    border-radius: var(--radius-sm);
    background: transparent;
    font-size: var(--text-lg);
    line-height: 1;
    cursor: pointer;
    opacity: 0.8;
  }
  .toast-close:hover {
    opacity: 1;
    background: rgb(128 128 128 / 0.18);
  }
  @keyframes toast-in {
    from {
      opacity: 0;
      transform: translateY(0.5rem);
    }
  }
</style>
