<script lang="ts">
  import { t } from '$lib/i18n';
  import { hasCommunityConsent } from '$lib/stores/community-consent.svelte';
  import type { CommunitySort, CommunityStore } from '$lib/stores/community.svelte';
  import { untrack } from 'svelte';
  import Icon from '../Icon.svelte';
  import CommunityCard from './CommunityCard.svelte';
  import ConsentPanel from './ConsentPanel.svelte';
  import ListStatus from './ListStatus.svelte';
  import LoadMore from './LoadMore.svelte';

  let { store }: { store: CommunityStore } = $props();

  const SORTS: readonly CommunitySort[] = ['recent', 'stars', 'popular'];

  $effect(() => {
    if (hasCommunityConsent()) untrack(() => void store.enter('community'));
  });
</script>

<section class="panel screen" aria-labelledby="community-view-heading">
  <header class="section-head">
    <div>
      <p class="eyebrow">{t('ui.nav_community')}</p>
      <h2 id="community-view-heading" tabindex="-1">{t('ui.community_view_heading')}</h2>
    </div>
  </header>

  {#if !hasCommunityConsent()}
    <ConsentPanel />
  {:else}
    <div class="filters">
      <div class="field search">
        <label class="field-label" for="community-search">{t('ui.search_label')}</label>
        <div class="search-box">
          <span class="search-icon" aria-hidden="true"><Icon name="search" size={18} /></span>
          <input
            id="community-search"
            type="search"
            class="control search-input"
            maxlength="200"
            placeholder={t('ui.community_search_placeholder')}
            value={store.text}
            oninput={(event) => (store.text = event.currentTarget.value)}
          />
        </div>
      </div>
      <div class="field">
        <label class="field-label" for="community-sort">{t('ui.community_sort')}</label>
        <select
          id="community-sort"
          class="control"
          value={store.sort}
          onchange={(event) => (store.sort = event.currentTarget.value as CommunitySort)}
        >
          {#each SORTS as option (option)}
            <option value={option}>{t(`ui.community_sort_${option}`)}</option>
          {/each}
        </select>
      </div>
    </div>

    <ListStatus
      list={store.catalog}
      emptyText={store.text.trim() ? t('ui.no_results') : t('ui.community_empty')}
    />
    <ul class="results" aria-busy={store.catalog.status === 'loading'}>
      {#each store.catalog.items as prompt (prompt.id)}
        <li>
          <CommunityCard
            {prompt}
            onOpen={(id: string) => void store.openDetail(id)}
            onToggleMark={store.toggleMark}
          />
        </li>
      {/each}
    </ul>
    <LoadMore list={store.catalog} />
  {/if}
</section>

<style>
  .screen {
    display: grid;
    gap: var(--space-4);
  }

  .filters {
    display: flex;
    flex-wrap: wrap;
    align-items: flex-end;
    gap: var(--space-3);
  }

  .search {
    flex: 3 1 16rem;
  }

  .filters .field:not(.search) {
    flex: 1 1 11rem;
  }

  .search-box {
    position: relative;
  }

  .search-icon {
    position: absolute;
    top: 50%;
    left: var(--space-3);
    transform: translateY(-50%);
    color: var(--color-text-subtle);
    pointer-events: none;
  }

  .search-input {
    padding-left: 2.5rem;
  }

  .results {
    display: grid;
    gap: var(--space-3);
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .results:empty {
    display: none;
  }

  .results[aria-busy='true'] {
    opacity: 0.6;
  }
</style>
