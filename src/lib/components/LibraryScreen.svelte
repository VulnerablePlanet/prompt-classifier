<script lang="ts">
  import type { createLibraryPrefsStore, SavedSearch } from '$lib/stores/library-prefs.svelte';
  import type { createSearchStore } from '$lib/stores/search.svelte';
  import type { createTaxonomyStore } from '$lib/stores/taxonomy.svelte';
  import { t, tc } from '$lib/i18n';
  import Icon from './Icon.svelte';
  import PromptCard from './PromptCard.svelte';

  let {
    search,
    taxonomy,
    prefs,
    onOpen,
    onCopy,
    onToggleFavorite,
    onNewPrompt,
    onToast,
  }: {
    search: ReturnType<typeof createSearchStore>;
    taxonomy: ReturnType<typeof createTaxonomyStore>;
    prefs: ReturnType<typeof createLibraryPrefsStore>;
    onOpen: (id: string) => void;
    onCopy: (id: string) => void;
    onToggleFavorite: (id: string) => void;
    onNewPrompt: () => void;
    onToast: (payload: { kind: 'ok' | 'error'; key: string }) => void;
  } = $props();

  let searchInput = $state<HTMLInputElement>();

  // Hasta la primera respuesta no se puede afirmar que la biblioteca esté vacía.
  let isSearching = $derived(search.status === 'loading' || !search.loaded);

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

  let hasText = $derived(search.text.trim().length > 0);
  let hasFilter = $derived(
    search.categoryId !== null || search.favoritesOnly || search.trashedOnly,
  );
  let hasActiveFilter = $derived(hasText || hasFilter);
  let isEmptyLibrary = $derived(
    !isSearching && search.status === 'idle' && !search.hasResults && !hasActiveFilter,
  );

  let showRecents = $derived(
    search.text.trim().length === 0 && !search.trashedOnly && prefs.recent.length > 0,
  );

  function currentSearchLabel(): string {
    const text = search.text.trim();
    if (text) return text.length > 40 ? `${text.slice(0, 39)}…` : text;
    if (search.categoryId) {
      return taxonomy.labels[search.categoryId] ?? t('ui.filter_category_label');
    }
    if (search.favoritesOnly && search.trashedOnly) {
      return `${t('ui.filter_favorites')} · ${t('ui.filter_trash')}`;
    }
    if (search.favoritesOnly) return t('ui.filter_favorites');
    if (search.trashedOnly) return t('ui.filter_trash');
    return t('ui.search_label');
  }

  function saveCurrentSearch(): void {
    const saved = prefs.saveSearch({
      label: currentSearchLabel(),
      text: search.text,
      categoryId: search.categoryId,
      favoritesOnly: search.favoritesOnly,
      trashedOnly: search.trashedOnly,
    });
    if (saved) onToast({ kind: 'ok', key: 'ui.search_saved' });
  }

  function clearFilters(): void {
    search.apply({ text: '', categoryId: null, favoritesOnly: false, trashedOnly: false });
    // El botón desaparece al limpiar: el foco pasa al buscador, no al vacío.
    searchInput?.focus();
  }

  function retry(): void {
    void search.run();
    if (taxonomy.status === 'error') void taxonomy.reload();
  }

  function applySaved(entry: SavedSearch): void {
    search.apply({
      text: entry.text,
      categoryId: entry.categoryId,
      favoritesOnly: entry.favoritesOnly,
      trashedOnly: entry.trashedOnly,
    });
  }
</script>

<section id="biblioteca" class="library-screen" aria-labelledby="library-heading">
  <div class="panel library-panel">
    <header class="section-head">
      <div>
        <p class="eyebrow">{t('ui.nav_library')}</p>
        <h2 id="library-heading" tabindex="-1">{t('ui.search_heading')}</h2>
      </div>
    </header>

    <div class="field search-field">
      <label class="field-label" for="library-search">{t('ui.search_label')}</label>
      <div class="search-box">
        <span class="search-icon" aria-hidden="true"><Icon name="search" size={18} /></span>
        <input
          id="library-search"
          type="search"
          class="control search-input"
          aria-controls="search-results"
          aria-describedby={hasText && hasFilter ? 'filter-note' : undefined}
          bind:this={searchInput}
          value={search.text}
          oninput={(event) => {
            search.text = event.currentTarget.value;
          }}
          placeholder={t('ui.search_placeholder')}
        />
      </div>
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
          <Icon name="star" size={14} filled={search.favoritesOnly} />
          <span>{t('ui.filter_favorites')}</span>
        </button>
        <button
          type="button"
          class="chip"
          aria-pressed={search.trashedOnly}
          onclick={() => (search.trashedOnly = !search.trashedOnly)}
        >
          <Icon name="trash" size={14} />
          <span>{t('ui.filter_trash')}</span>
        </button>
      </div>
    </div>

    {#if hasText && hasFilter}
      <!-- `prompt_search` no admite filtros: se dice, en vez de aparentar que se aplican. -->
      <p id="filter-note" class="field-hint">{t('ui.filters_ignored')}</p>
    {/if}

    {#if prefs.savedSearches.length > 0 || hasActiveFilter}
      <div class="saved-bar">
        {#if prefs.savedSearches.length > 0}
          <div class="saved-group" role="group" aria-labelledby="saved-searches-label">
            <span id="saved-searches-label" class="row-label">
              {t('ui.saved_searches_heading')}
            </span>
            {#each prefs.savedSearches as entry (entry.id)}
              <span class="saved-chip">
                <button
                  type="button"
                  class="saved-apply"
                  title={entry.label}
                  onclick={() => applySaved(entry)}
                >
                  {entry.label}
                </button>
                <button
                  type="button"
                  class="saved-remove"
                  aria-label={t('ui.remove_saved_search', { label: entry.label })}
                  onclick={() => prefs.removeSearch(entry.id)}
                >
                  <Icon name="close" size={13} />
                </button>
              </span>
            {/each}
          </div>
        {/if}
        {#if hasActiveFilter}
          <div class="filter-actions">
            <button type="button" class="btn btn-secondary btn-sm" onclick={clearFilters}>
              <Icon name="close" size={14} />
              <span>{t('ui.clear_filters')}</span>
            </button>
            <button type="button" class="btn btn-secondary btn-sm" onclick={saveCurrentSearch}>
              <Icon name="plus" size={14} />
              <span>{t('ui.save_search')}</span>
            </button>
          </div>
        {/if}
      </div>
    {/if}

    {#if showRecents}
      <div class="recent-bar" role="group" aria-labelledby="recent-label">
        <span id="recent-label" class="row-label">{t('ui.recent_heading')}</span>
        <div class="recent-items">
          {#each prefs.recent as entry (entry.id)}
            <button
              type="button"
              class="chip recent-chip"
              title={entry.title}
              onclick={() => onOpen(entry.id)}
            >
              <Icon name="restore" size={14} />
              <span>{entry.title}</span>
            </button>
          {/each}
        </div>
      </div>
    {/if}

    <div class="results-head">
      <p class="results-status" class:is-error={search.status === 'error'} role="status">
        {resultsLabel}
      </p>
      {#if search.status === 'error'}
        <button type="button" class="btn btn-secondary btn-sm" onclick={retry}>
          <Icon name="restore" size={14} />
          <span>{t('ui.retry')}</span>
        </button>
      {:else if isEmptyLibrary}
        <button type="button" class="btn btn-primary btn-sm" onclick={onNewPrompt}>
          <Icon name="plus" size={14} />
          <span>{t('ui.create_first')}</span>
        </button>
      {/if}
    </div>
    <ul id="search-results" class="results" aria-busy={isSearching}>
      {#each search.items as hit (hit.id)}
        <li>
          <PromptCard
            {hit}
            onOpen={(id: string) => onOpen(id)}
            onCopy={(id: string) => onCopy(id)}
            onToggleFavorite={(id: string) => onToggleFavorite(id)}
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
  </div>
</section>

<style>
  .library-panel {
    display: grid;
    gap: var(--space-4);
  }

  .search-box {
    position: relative;
  }

  .search-icon {
    position: absolute;
    top: 50%;
    left: var(--space-3);
    transform: translateY(-50%);
    color: var(--color-text-subtle);
    pointer-events: none;
  }

  .search-input {
    padding-left: 2.5rem;
  }

  .filter-bar {
    display: flex;
    flex-wrap: wrap;
    align-items: flex-end;
    justify-content: space-between;
    gap: var(--space-3);
  }

  .filter-category {
    flex: 1 1 14rem;
  }

  .filter-chips {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    min-height: var(--control-height);
    gap: var(--space-2);
  }

  .row-label {
    font-size: var(--text-xs);
    font-weight: 700;
    color: var(--color-text-muted);
    white-space: nowrap;
  }

  .saved-bar {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
  }

  .filter-actions {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
    margin-inline-start: auto;
  }

  .saved-group {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-2);
    min-width: 0;
  }

  .saved-chip {
    display: inline-flex;
    align-items: center;
    max-width: 100%;
    border: 1px solid var(--color-border);
    border-radius: var(--radius-full);
    background: var(--color-surface-muted);
  }

  .saved-apply {
    max-width: 14rem;
    min-height: var(--control-height-sm);
    padding: 0 var(--space-1) 0 var(--space-3);
    border: none;
    background: transparent;
    font-size: var(--text-sm);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    cursor: pointer;
  }

  .saved-remove {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: calc(var(--control-height-sm) - var(--space-2));
    height: calc(var(--control-height-sm) - var(--space-2));
    margin-right: 0.15rem;
    border: none;
    border-radius: var(--radius-full);
    background: transparent;
    color: var(--color-text-muted);
    cursor: pointer;
  }

  .saved-remove:hover {
    background: var(--color-border);
    color: var(--color-text);
  }

  .recent-bar {
    display: grid;
    gap: var(--space-2);
  }

  .recent-items {
    display: flex;
    gap: var(--space-2);
    overflow-x: auto;
    padding-bottom: var(--space-1);
    scrollbar-width: thin;
  }

  .recent-chip {
    flex: none;
    max-width: 16rem;
  }

  /* La elipsis exige un bloque: no actúa sobre el propio contenedor flex. */
  .recent-chip span {
    min-width: 0;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .results-head {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-2) var(--space-3);
  }

  .results-status {
    margin: 0;
    font-size: var(--text-sm);
    color: var(--color-text-muted);
  }

  .results-status.is-error {
    font-weight: 500;
    color: var(--color-danger-text);
  }

  .results {
    display: grid;
    gap: var(--space-3);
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
  }
</style>
