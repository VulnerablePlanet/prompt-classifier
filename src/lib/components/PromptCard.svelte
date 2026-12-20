<script lang="ts">
  import type { SearchHitDto } from '$lib/api/bindings';
  import { formatDate, t, tc } from '$lib/i18n';
  import Icon from './Icon.svelte';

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
            class="icon-btn icon-btn-sm favorite-btn"
            class:is-favorite={hit.isFavorite}
            aria-pressed={hit.isFavorite}
            aria-label={hit.isFavorite ? t('ui.favorite_remove') : t('ui.favorite_add')}
            onclick={() => onToggleFavorite(hit.id)}
          >
            <Icon name="star" size={18} filled={hit.isFavorite} />
          </button>
        {/if}
        {#if onCopy}
          <button
            type="button"
            class="btn btn-primary btn-sm card-btn"
            onclick={() => onCopy(hit.id)}
          >
            <Icon name="copy" size={15} />
            <span>{t('ui.copy')}</span>
          </button>
        {/if}
        {#if onOpen}
          <button
            type="button"
            class="btn btn-secondary btn-sm card-btn"
            onclick={() => onOpen(hit.id)}
          >
            <span>{t('ui.open_detail')}</span>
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
    <span class="meta-uses">{tc('ui.uses', hit.useCount)}</span>
    <time datetime={hit.updatedAt}>{t('ui.updated_at', { date: formatDate(hit.updatedAt) })}</time>
  </footer>
</article>

<style>
  .card {
    display: grid;
    gap: var(--space-2);
    padding: var(--space-4);
    border: 1px solid var(--color-border);
    border-radius: var(--radius-md);
    background: var(--color-surface);
    transition:
      border-color var(--duration-fast) var(--ease-standard),
      box-shadow var(--duration-fast) var(--ease-standard);
  }

  .card:hover {
    border-color: var(--color-border-strong);
    box-shadow: var(--shadow-xs);
  }

  .card-head {
    display: flex;
    flex-wrap: wrap;
    align-items: flex-start;
    justify-content: space-between;
    gap: var(--space-2);
  }

  h3 {
    flex: 1 1 12rem;
    margin: 0;
    font-size: var(--text-base);
    font-weight: 650;
    overflow-wrap: anywhere;
  }

  .card-actions {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-1);
    margin-left: auto;
  }

  .card-btn {
    min-height: 2.5rem;
  }

  .favorite-btn {
    color: var(--color-text-muted);
  }

  .favorite-btn.is-favorite {
    color: var(--color-favorite);
  }

  .favorite {
    color: var(--color-favorite);
    margin-inline-end: var(--space-1);
  }

  .excerpt {
    margin: 0;
    color: var(--color-text-muted);
    font-size: var(--text-sm);
    line-height: 1.55;
    overflow-wrap: anywhere;
  }

  footer {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-1) var(--space-3);
    margin-top: var(--space-1);
    font-size: var(--text-xs);
    color: var(--color-text-subtle);
  }

  /* Separador visual entre metadatos, sin texto extra para lectores. */
  footer > * + *::before {
    content: '·';
    content: '·' / '';
    margin-inline-end: var(--space-3);
  }

  @media (max-width: 40rem) {
    .card-head {
      display: grid;
      grid-template-columns: minmax(0, 1fr) auto;
    }

    .card-actions {
      grid-column: 1 / -1;
      justify-content: flex-end;
      margin-left: 0;
      padding-top: var(--space-1);
    }
  }
</style>
