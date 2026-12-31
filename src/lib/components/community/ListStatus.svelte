<script lang="ts" generics="T extends { id: string }">
  import { t } from '$lib/i18n';
  import type { PagedList } from '$lib/stores/paged-list.svelte';
  import Icon from '../Icon.svelte';

  /** Estado de una lista remota (cargando, vacía o con error) y su reintento. */
  let { list, emptyText }: { list: PagedList<T>; emptyText: string } = $props();
</script>

<div class="list-status">
  <p class:is-error={list.status === 'error'} role="status">
    {#if list.status === 'error'}
      {t(list.errorCode ?? 'unexpected')}
    {:else if list.status !== 'ready'}
      {t('ui.loading_more')}
    {:else if list.items.length === 0}
      {emptyText}
    {/if}
  </p>
  {#if list.status === 'error'}
    <button type="button" class="btn btn-secondary btn-sm" onclick={() => void list.load()}>
      <Icon name="restore" size={14} />
      <span>{t('ui.retry')}</span>
    </button>
  {/if}
</div>

<style>
  .list-status {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-2) var(--space-3);
  }

  /* La región existe siempre, para que se anuncien los cambios; vacía no ocupa. */
  .list-status:has(p:empty) {
    position: absolute;
  }

  p {
    margin: 0;
    font-size: var(--text-sm);
    color: var(--color-text-muted);
  }

  .is-error {
    font-weight: 500;
    color: var(--color-danger-text);
  }
</style>
