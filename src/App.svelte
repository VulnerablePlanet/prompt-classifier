<script lang="ts">
  import { api } from '$lib/api/client';
  import { t } from '$lib/i18n';
  import { createSearchStore } from '$lib/stores/search.svelte';
  import { createTaxonomyStore } from '$lib/stores/taxonomy.svelte';
  import PromptCard from '$lib/components/PromptCard.svelte';
  import { onDestroy } from 'svelte';

  const search = createSearchStore();
  const taxonomy = createTaxonomyStore();

  let body = $state('');
  let tags = $state('');
  // `null` = sin categoría (RF-03). El id cruza la frontera como string (D-07).
  let categoryId = $state<string>('');
  let saving = $state(false);
  let toast = $state<{ kind: 'ok' | 'error'; text: string } | null>(null);

  // RN-09: tope de tags por prompt. Duplica el límite del dominio para que el
  // rechazo llegue desde la UI antes de golpear el backend (D-19 muestra el
  // texto i18n del catálogo).
  const MAX_TAGS_PER_PROMPT = 32;

  $effect(() => {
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
    if (!toast) return;
    const id = setTimeout(() => {
      toast = null;
    }, 3500);
    return () => clearTimeout(id);
  });

  async function save(): Promise<void> {
    if (!body.trim()) {
      toast = { kind: 'error', text: t('prompt.body.empty') };
      return;
    }

    // RN-09: el tope se mide sobre la lista limpia (sin vacíos) antes de enviar.
    const cleanTags = tags
      .split(',')
      .map((tag) => tag.trim())
      .filter((tag) => tag.length > 0);
    if (cleanTags.length > MAX_TAGS_PER_PROMPT) {
      toast = { kind: 'error', text: t('tag.too_many') };
      return;
    }

    saving = true;
    const result = await api.prompt.create({
      title: null,
      body,
      tags: cleanTags,
      categoryId: categoryId || null,
      source: 'editor',
    });
    saving = false;

    if (result.ok) {
      toast = { kind: 'ok', text: t('ui.saved') };
      body = '';
      tags = '';
      await search.run();
    } else {
      // El `code` viene de Rust y es la clave del catálogo i18n (D-19).
      toast = { kind: 'error', text: t(result.error.code) };
    }
  }

  let resultsLabel = $derived(
    search.status === 'error'
      ? t(search.errorCode ?? 'unexpected')
      : search.hasResults
        ? t('ui.results_many', { count: search.items.length })
        : t('ui.no_results'),
  );
</script>

<header>
  <h1>{t('ui.title')}</h1>
  <p>{t('ui.subtitle')}</p>
</header>

<section aria-labelledby="editor-heading">
  <h2 id="editor-heading">{t('ui.save')}</h2>
  <textarea id="prompt-body" bind:value={body} placeholder={t('ui.body_label')} rows="6"></textarea>
  <label for="prompt-category">{t('ui.category_label')}</label>
  <select id="prompt-category" bind:value={categoryId}>
    <option value={null}>{t('ui.category_none')}</option>
    {#each taxonomy.categories as category (category.id)}
      <!-- El camino materializado muestra la jerarquía completa (D-10). -->
      <option value={category.id}>{category.path} {category.name}</option>
    {/each}
  </select>
  <label for="prompt-tags">{t('ui.tags_label')}</label>
  <input id="prompt-tags" type="text" bind:value={tags} aria-describedby="tags-hint" />
  <p id="tags-hint">{t('ui.tags_hint')}</p>
  {#if taxonomy.tagNames.length > 0}
    <p class="suggestions" aria-label={t('ui.suggestions_label')}>
      {#each taxonomy.tagNames as suggestion (suggestion)}
        <button
          type="button"
          class="chip"
          onclick={() => {
            const current = tags.split(',').map((tag) => tag.trim());
            if (current.includes(suggestion)) return;
            tags = [...current.filter(Boolean), suggestion].join(', ');
          }}>{suggestion}</button
        >
      {/each}
    </p>
  {/if}
  <button type="button" onclick={save} disabled={saving}>
    {saving ? t('ui.saving') : t('ui.save')}
  </button>
</section>

<section aria-labelledby="search-heading">
  <h2 id="search-heading">{t('ui.search_placeholder')}</h2>
  <input
    type="search"
    value={search.text}
    oninput={(event) => {
      search.text = event.currentTarget.value;
    }}
    placeholder={t('ui.search_placeholder')}
  />
  <p role="status">{search.status === 'loading' ? '…' : resultsLabel}</p>
  {#if search.hasResults}
    {#each search.items as hit (hit.id)}
      <PromptCard {hit} />
    {/each}
  {/if}
</section>

{#if toast}
  <p class="toast" data-kind={toast.kind} role="alert">{toast.text}</p>
{/if}

<style>
  h1 {
    margin-block-end: 0;
  }
  header > p {
    margin: 0.25rem 0 1.5rem;
    color: oklch(55% 0 0);
  }
  section {
    margin-block-end: 1.5rem;
  }
  textarea,
  input {
    width: 100%;
    box-sizing: border-box;
    padding: 0.5rem;
    margin-block-end: 0.5rem;
    border: 1px solid oklch(50% 0 0 / 0.3);
    border-radius: 0.375rem;
  }
  label {
    display: block;
    font-size: 0.8rem;
    color: oklch(45% 0 0);
    margin-block-end: 0.25rem;
  }
  button {
    padding: 0.5rem 1rem;
    border: none;
    border-radius: 0.375rem;
    background: oklch(62% 0.19 255);
    color: white;
    cursor: pointer;
  }
  button:disabled {
    opacity: 0.6;
    cursor: progress;
  }
  .suggestions {
    display: flex;
    flex-wrap: wrap;
    gap: 0.35rem;
    margin-block: 0.5rem;
  }
  .chip {
    padding: 0.2rem 0.55rem;
    font-size: 0.8rem;
    background: oklch(94% 0 0);
    color: oklch(25% 0 0);
    border: 1px solid oklch(50% 0 0 / 0.2);
  }
  .toast {
    position: fixed;
    inset-block-end: 1rem;
    inset-inline-end: 1rem;
    padding: 0.6rem 0.9rem;
    border-radius: 0.375rem;
    background: oklch(96% 0 0);
    color: oklch(20% 0 0);
    box-shadow: 0 2px 8px rgb(0 0 0 / 20%);
  }
  .toast[data-kind='error'] {
    background: oklch(70% 0.19 25);
    color: white;
  }
</style>
