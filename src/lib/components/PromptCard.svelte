<script lang="ts">
  import type { SearchHitDto } from '$lib/api/bindings';
  import { formatDate, t, tc } from '$lib/i18n';

  let { hit }: { hit: SearchHitDto } = $props();
</script>

<article class="card">
  <h3>
    {#if hit.isFavorite}
      <!-- La estrella es decorativa; el estado se anuncia con texto. -->
      <span class="favorite" aria-hidden="true">★</span><span class="visually-hidden"
        >{t('ui.favorite')}:
      </span>
    {/if}{hit.title}
  </h3>
  <!--
    El excerpt llega como SEGMENTOS PLANOS (`text` + `matched`), no como HTML.
    Svelte escapa `text` al interpolarlo y lo único que agregamos es el
    `<mark>` alrededor de las coincidencias.

    Antes venía como `String` con `<mark>` incrustado y se pintaba con
    `{@html}`, lo que ejecutaba el cuerpo del prompt como HTML. Con segmentos
    no hace falta `{@html}` en ningún punto de la app.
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
  h3 {
    margin: 0 0 var(--space-1);
    font-size: var(--text-base);
    overflow-wrap: anywhere;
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
