<script lang="ts" generics="T extends { id: string }">
  import { t } from '$lib/i18n';
  import type { PagedList } from '$lib/stores/paged-list.svelte';

  let { list }: { list: PagedList<T> } = $props();
</script>

{#if list.hasMore}
  <div class="load-more">
    {#if list.moreErrorCode}
      <p class="field-error" role="alert">{t(list.moreErrorCode)}</p>
    {/if}
    <button
      type="button"
      class="btn btn-secondary"
      aria-busy={list.loadingMore}
      disabled={list.loadingMore}
      onclick={() => void list.loadMore()}
    >
      {list.loadingMore ? t('ui.loading_more') : t('ui.load_more')}
    </button>
  </div>
{/if}

<style>
  .load-more {
    display: grid;
    justify-items: center;
    gap: var(--space-2);
  }
</style>
