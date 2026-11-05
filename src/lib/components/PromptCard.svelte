<script lang="ts">
  import type { SearchHitDto } from '$lib/api/bindings';

  let { hit }: { hit: SearchHitDto } = $props();
</script>

<article class="card">
  <h3>{hit.title}</h3>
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
    <span>u{hit.useCount}</span>
    <time>{new Date(hit.updatedAt).toLocaleDateString()}</time>
  </footer>
</article>

<style>
  .card {
    border: 1px solid oklch(50% 0 0 / 0.2);
    border-radius: 0.5rem;
    padding: 0.75rem 1rem;
    margin-block-end: 0.5rem;
  }
  h3 {
    margin: 0 0 0.25rem;
    font-size: 1rem;
  }
  .excerpt {
    margin: 0;
    color: oklch(60% 0 0);
    font-size: 0.9rem;
  }
  mark {
    background: oklch(90% 0.14 95);
    color: inherit;
    border-radius: 0.15rem;
    padding: 0 0.1em;
  }
  footer {
    display: flex;
    gap: 0.75rem;
    margin-top: 0.5rem;
    font-size: 0.75rem;
    color: oklch(55% 0 0);
  }
</style>
