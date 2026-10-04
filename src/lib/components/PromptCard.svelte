<script lang="ts">
  import type { SearchHitDto } from '$lib/api/bindings';

  let { hit }: { hit: SearchHitDto } = $props();
</script>

<article class="card">
  <h3>{hit.title}</h3>
  <!-- El excerpt ya viene sanitizado y resaltado desde FTS5 (snippet + <mark>). -->
  <p>{@html hit.excerpt}</p>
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
  p {
    margin: 0;
    color: oklch(60% 0 0);
    font-size: 0.9rem;
  }
  footer {
    display: flex;
    gap: 0.75rem;
    margin-top: 0.5rem;
    font-size: 0.75rem;
    color: oklch(55% 0 0);
  }
</style>
