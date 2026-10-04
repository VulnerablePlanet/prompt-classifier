<script lang="ts">
  import { api } from '$lib/api/client';
  import { t } from '$lib/i18n';
  import { createSearchStore } from '$lib/stores/search.svelte';
  import PromptCard from '$lib/components/PromptCard.svelte';

  const search = createSearchStore();

  let body = $state('');
  let tags = $state('');
  let saving = $state(false);
  let toast = $state<{ kind: 'ok' | 'error'; text: string } | null>(null);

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

    saving = true;
    const result = await api.prompt.create({
      title: null,
      body,
      tags: tags
        .split(',')
        .map((tag) => tag.trim())
        .filter((tag) => tag.length > 0),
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
  <label for="prompt-tags">{t('ui.tags_label')}</label>
  <input id="prompt-tags" type="text" bind:value={tags} />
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
