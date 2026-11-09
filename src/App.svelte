<script lang="ts">
  import { api } from '$lib/api/client';
  import type { AppError } from '$lib/api/bindings';
  import { getLocale, LOCALES, setLocale, t, tc, type Locale } from '$lib/i18n';
  import { createSearchStore } from '$lib/stores/search.svelte';
  import { createTaxonomyStore } from '$lib/stores/taxonomy.svelte';
  import PromptCard from '$lib/components/PromptCard.svelte';
  import { onDestroy, onMount } from 'svelte';

  const search = createSearchStore();
  const taxonomy = createTaxonomyStore();

  let body = $state('');
  let tags = $state('');
  // `null` = sin categoría (RF-03). El id cruza la frontera como string (D-07).
  // Debe arrancar en `null` para coincidir con la opción "Sin categoría": con
  // `''` ninguna opción coincidía y el select se mostraba vacío.
  let categoryId = $state<string | null>(null);
  let saving = $state(false);
  // Avisos y errores guardan la CLAVE i18n, no el texto: así se traducen de
  // nuevo si el usuario cambia de idioma con el mensaje en pantalla.
  let toast = $state<{ kind: 'ok' | 'error'; key: string } | null>(null);

  // Errores en línea: se muestran junto al campo y se asocian por
  // `aria-describedby`, en vez de un aviso flotante que desaparece solo.
  // Igual que el aviso, guardan la clave i18n.
  let bodyError = $state<string | null>(null);
  let tagsError = $state<string | null>(null);
  let categoryError = $state<string | null>(null);

  let bodyInput = $state<HTMLTextAreaElement>();
  let tagsInput = $state<HTMLInputElement>();

  // RN-09: tope de tags por prompt. Duplica el límite del dominio para que el
  // rechazo llegue desde la UI antes de golpear el backend (D-19 muestra el
  // texto i18n del catálogo).
  const MAX_TAGS_PER_PROMPT = 32;

  /** Sugerencias visibles: las más usadas (el vocabulario viene ordenado por uso). */
  const MAX_SUGGESTIONS = 15;

  /** Solo los avisos de éxito se cierran solos; los errores esperan al usuario. */
  const TOAST_OK_MS = 3500;

  // Lista limpia (sin vacíos) de etiquetas escritas: fuente única para el
  // tope RN-09, el envío y el estado de los chips.
  let tagList = $derived(
    tags
      .split(',')
      .map((tag) => tag.trim())
      .filter((tag) => tag.length > 0),
  );
  let suggestions = $derived(taxonomy.tagNames.slice(0, MAX_SUGGESTIONS));

  // `onMount` y no `$effect`: `load()` lee runes del store y un efecto se
  // re-suscribiría a ellos, repitiendo la carga en cada `reload()`.
  onMount(() => {
    void taxonomy.load();
  });

  // Los stores eliminan el debounce pendiente y bloquean escrituras sobre runes
  // que ya no existen: sin esto, una búsqueda en vuelo al cerrar escribiría
  // sobre estado desmontado y mantendría vivo el store.
  onDestroy(() => {
    search.dispose();
    taxonomy.dispose();
  });

  $effect(() => {
    if (toast?.kind !== 'ok') return;
    const id = setTimeout(() => {
      toast = null;
    }, TOAST_OK_MS);
    return () => clearTimeout(id);
  });

  function toggleTag(name: string): void {
    tags = (
      tagList.includes(name) ? tagList.filter((tag) => tag !== name) : [...tagList, name]
    ).join(', ');
    tagsError = null;
  }

  /** Lleva el error del backend al campo implicado; si no hay campo, al aviso. */
  function showError(error: AppError): void {
    // El `code` viene de Rust y es la clave del catálogo i18n (D-19).
    const key = error.code;
    if (error.field === 'body') {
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
    if (saving) return;
    bodyError = null;
    tagsError = null;
    categoryError = null;

    if (!body.trim()) {
      bodyError = 'prompt.body.empty';
      bodyInput?.focus();
      return;
    }

    // RN-09: el tope se mide sobre la lista limpia (sin vacíos) antes de enviar.
    if (tagList.length > MAX_TAGS_PER_PROMPT) {
      tagsError = 'tag.too_many';
      tagsInput?.focus();
      return;
    }

    toast = null;
    saving = true;
    const result = await api.prompt.create({
      title: null,
      body,
      tags: tagList,
      categoryId,
      source: 'editor',
    });
    saving = false;

    if (result.ok) {
      toast = { kind: 'ok', key: 'ui.saved' };
      body = '';
      tags = '';
      // Listo para capturar el siguiente prompt sin tocar el ratón.
      bodyInput?.focus();
      // El vocabulario puede haber ganado etiquetas nuevas: se refrescan las
      // sugerencias junto con la búsqueda.
      await Promise.all([search.run(), taxonomy.reload()]);
    } else {
      showError(result.error);
    }
  }

  function submit(event: SubmitEvent): void {
    event.preventDefault();
    void save();
  }

  /** Ctrl/⌘ + Enter guarda desde el cuerpo, donde Enter inserta un salto. */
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
    // Con la consulta vacía el backend no lista nada por diseño: no es un
    // "sin resultados", es que todavía no se buscó.
    if (!search.text.trim()) return t('ui.search_idle');
    if (!search.hasResults) return t('ui.no_results');
    return search.hasMore
      ? t('ui.results_partial', { count: search.items.length })
      : tc('ui.results', search.items.length);
  });
</script>

<div class="app">
  <header class="app-header">
    <div>
      <h1>{t('ui.title')}</h1>
      <p>{t('ui.subtitle')}</p>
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

  <main>
    <section class="panel" aria-labelledby="editor-heading">
      <h2 id="editor-heading">{t('ui.new_prompt')}</h2>
      <form class="editor" novalidate onsubmit={submit}>
        <div class="field">
          <label class="field-label" for="prompt-body">{t('ui.body_label')}</label>
          <textarea
            id="prompt-body"
            class="control"
            rows="6"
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
            <label class="field-label" for="prompt-category">{t('ui.category_label')}</label>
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
                <!-- Jerarquía con nombres (D-10); el `path` es de ids internos. -->
                <option value={category.id}>{taxonomy.labels[category.id] ?? category.name}</option>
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
            <span id="suggestions-label" class="suggestions-label">{t('ui.suggestions_label')}</span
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
    </section>

    <section class="panel" aria-labelledby="search-heading">
      <h2 id="search-heading">{t('ui.search_heading')}</h2>
      <input
        type="search"
        class="control"
        aria-labelledby="search-heading"
        aria-controls="search-results"
        value={search.text}
        oninput={(event) => {
          search.text = event.currentTarget.value;
        }}
        placeholder={t('ui.search_placeholder')}
      />
      <p class="results-status" role="status">{resultsLabel}</p>
      <ul id="search-results" class="results" aria-busy={isSearching}>
        {#each search.items as hit (hit.id)}
          <li><PromptCard {hit} /></li>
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
  </main>

  <!-- Región viva siempre presente: un aviso que aparece dentro se anuncia. -->
  <div class="toast-region" aria-live="polite">
    {#if toast}
      <div class="toast" data-kind={toast.kind} role={toast.kind === 'error' ? 'alert' : undefined}>
        <span>{t(toast.key)}</span>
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

  .panel + .panel {
    margin-block-start: var(--space-6);
  }
  h2 {
    margin: 0 0 var(--space-4);
    font-size: var(--text-lg);
  }

  .editor {
    display: grid;
    gap: var(--space-4);
  }
  /* Categoría y etiquetas comparten fila cuando hay ancho para ambas. */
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
  /* En táctil no hay teclado físico: el atajo no aplica. */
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
  /* Los resultados previos siguen visibles pero atenuados mientras se busca. */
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
