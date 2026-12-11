<script lang="ts">
  import type { SearchHitDto } from '$lib/api/bindings';
  import { formatDate, t, tc } from '$lib/i18n';

  let {
    hit,
    onOpen,
    onCopy,
    onToggleFavorite,
  }: {
    hit: SearchHitDto;
    onOpen?: (id: string) => void;
    onCopy?: (id: string) => void;
    onToggleFavorite?: (id: string) => void;
  } = $props();
</script>

<article class="card">
  <div class="card-head">
    <h3>
      {#if hit.isFavorite}
        <!-- La estrella es decorativa; el estado se anuncia con texto. -->
        <span class="favorite" aria-hidden="true">★</span><span class="visually-hidden"
          >{t('ui.favorite')}:
        </span>
      {/if}{hit.title}
    </h3>
    {#if onOpen ?? onCopy ?? onToggleFavorite}
      <div class="card-actions">
        {#if onToggleFavorite}
          <button
            type="button"
            class="chip"
            aria-pressed={hit.isFavorite}
            aria-label={hit.isFavorite ? t('ui.favorite_remove') : t('ui.favorite_add')}
            onclick={() => onToggleFavorite(hit.id)}
          >
            {hit.isFavorite ? '★' : '☆'}
          </button>
        {/if}
        {#if onCopy}
          <button type="button" class="btn-compact" onclick={() => onCopy(hit.id)}>
            {t('ui.copy')}
          </button>
        {/if}
        {#if onOpen}
          <button type="button" class="btn-compact btn-accent" onclick={() => onOpen(hit.id)}>
            {t('ui.open_detail')}
          </button>
        {/if}
      </div>
    {/if}
  </div>
  <!--
    El excerpt llega como SEGMENTOS PLANOS (`text` + `matched`), no como HTML.
    Svelte escapa `text` al interpolarlo y lo único que agregamos es el
    `<mark>` alrededor de las coincidencias.
  -->
  <p class="excerpt">
    {#each hit.excerpt as segment, index (index)}{#if segment.matched}<mark>{segment.text}</mark
        >{:else}{segment.text}{/if}{/each}
  </p>
  <footer>
    <span>{tc('ui.uses', hit.useCount)}</span>
    <time datetime={hit.updatedAt}>{t('ui.updated_at', { date: formatDate(hit.updatedAt) })}</time>
  </footer>
</article>

<style>
  .card {
    padding: var(--space-3) var(--space-4);
    border: 1px solid var(--color-border);
    border-radius: var(--radius-md);
  }
  .card-head {
    display: flex;
    flex-wrap: wrap;
    align-items: flex-start;
    justify-content: space-between;
    gap: var(--space-2);
    margin-bottom: var(--space-1);
  }
  h3 {
    margin: 0;
    font-size: var(--text-base);
    overflow-wrap: anywhere;
  }
  .card-actions {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-1);
    align-items: center;
  }
  .btn-compact {
    min-height: 2rem;
    padding: 0 var(--space-3);
    border: 1px solid var(--color-border-strong);
    border-radius: var(--radius-sm);
    background: transparent;
    font-size: var(--text-sm);
    font-weight: 500;
    cursor: pointer;
  }
  .btn-compact:hover {
    background: var(--color-surface);
  }
  .btn-accent {
    border-color: var(--color-accent);
    color: var(--color-on-accent-soft);
    background: var(--color-accent-soft);
  }
  .favorite {
    color: var(--color-favorite);
    margin-inline-end: var(--space-1);
  }
  .excerpt {
    margin: 0;
    color: var(--color-text-muted);
    font-size: var(--text-sm);
    overflow-wrap: anywhere;
  }
  footer {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-1) var(--space-3);
    margin-top: var(--space-2);
    font-size: var(--text-xs);
    color: var(--color-text-muted);
  }
  /* Separador visual entre metadatos, sin texto extra para lectores. */
  footer > * + *::before {
    content: '·';
    content: '·' / '';
    margin-inline-end: var(--space-3);
  }
</style>
