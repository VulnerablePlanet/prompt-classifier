<script lang="ts">
  import { untrack } from 'svelte';
  import type { CommunityCollection } from '$lib/api/community';
  import { formatDate, t } from '$lib/i18n';
  import { hasCommunityConsent } from '$lib/stores/community-consent.svelte';
  import type { CommunityStore } from '$lib/stores/community.svelte';
  import Icon from '../Icon.svelte';
  import CommunityCard from './CommunityCard.svelte';
  import ConsentPanel from './ConsentPanel.svelte';
  import ListStatus from './ListStatus.svelte';
  import LoadMore from './LoadMore.svelte';

  let { store }: { store: CommunityStore } = $props();

  const TABS: readonly { id: CommunityCollection; icon: 'users' | 'bookmark' | 'star' }[] = [
    { id: 'published', icon: 'users' },
    { id: 'saved', icon: 'bookmark' },
    { id: 'starred', icon: 'star' },
  ];

  let list = $derived(store.collections[store.tab]);

  $effect(() => {
    if (hasCommunityConsent()) untrack(() => void store.enter('profile'));
  });

  async function exportData(): Promise<void> {
    const json = await store.exportAccount();
    if (json === null) return;
    const url = URL.createObjectURL(new Blob([json], { type: 'application/json' }));
    const link = document.createElement('a');
    link.href = url;
    link.download = `promptvault-cuenta-${new Date().toISOString().slice(0, 10)}.json`;
    link.click();
    URL.revokeObjectURL(url);
  }
</script>

<section class="panel screen" aria-labelledby="profile-heading">
  <header class="section-head">
    <div>
      <p class="eyebrow">{t('ui.nav_profile')}</p>
      <h2 id="profile-heading" tabindex="-1">{t('ui.profile_heading')}</h2>
    </div>
  </header>

  {#if !hasCommunityConsent()}
    <ConsentPanel />
  {:else if store.session === 'unknown'}
    <p class="field-hint" role="status">{t('ui.loading_more')}</p>
  {:else if store.session === 'signedOut'}
    <p class="text">{t('ui.profile_signed_out')}</p>
    {#if store.sessionErrorCode}
      <p class="field-error" role="alert">{t(store.sessionErrorCode)}</p>
    {/if}
    <div class="actions">
      <button type="button" class="btn btn-primary" onclick={() => store.openAccount('login')}>
        {t('ui.account_login')}
      </button>
      <button type="button" class="btn btn-secondary" onclick={() => store.openAccount('register')}>
        {t('ui.account_register')}
      </button>
    </div>
  {:else}
    {#if store.user}
      <div class="identity">
        <p class="text email">{store.user.email}</p>
        <p class="field-hint">
          {t('ui.profile_public_name', { name: `Usuario ${store.user.id.slice(0, 8)}` })}
        </p>
      </div>
    {/if}

    <div class="tabs" role="group" aria-label={t('ui.profile_lists')}>
      {#each TABS as { id, icon } (id)}
        <button
          type="button"
          class="chip"
          aria-pressed={store.tab === id}
          onclick={() => (store.tab = id)}
        >
          <Icon name={icon} size={14} />
          <span>{t(`ui.profile_${id}`)}</span>
        </button>
      {/each}
    </div>
    <p class="field-hint">{t(`ui.profile_${store.tab}_hint`)}</p>

    <ListStatus {list} emptyText={t(`ui.profile_${store.tab}_empty`)} />
    <ul class="results" aria-busy={list.status === 'loading'}>
      {#each list.items as item (item.id)}
        <li>
          {#if item.prompt}
            <CommunityCard
              prompt={item.prompt}
              status={item.status}
              onOpen={(id: string) => void store.openDetail(id)}
              onToggleMark={store.toggleMark}
              onWithdraw={store.tab === 'published' ? store.requestWithdraw : undefined}
            />
          {:else}
            <div class="gone">
              <p class="field-hint" id="gone-{item.id}">
                {t('ui.community_gone', { date: formatDate(item.addedAt) })}
              </p>
              <button
                type="button"
                class="btn btn-secondary btn-sm"
                aria-describedby="gone-{item.id}"
                onclick={() => void store.forget(item.id, store.tab === 'saved' ? 'save' : 'star')}
              >
                {t('ui.remove_from_list')}
              </button>
            </div>
          {/if}
        </li>
      {/each}
    </ul>
    <LoadMore {list} />
  {/if}
</section>

{#if hasCommunityConsent() && store.session === 'signedIn'}
  <section class="panel screen" aria-labelledby="account-heading">
    <h3 id="account-heading">{t('ui.account_heading')}</h3>
    <div class="actions">
      <button
        type="button"
        class="btn btn-secondary"
        disabled={store.busy}
        onclick={() => void store.logout()}
      >
        {t('ui.account_logout')}
      </button>
      <button
        type="button"
        class="btn btn-secondary"
        disabled={store.busy}
        onclick={() => void store.logoutEverywhere()}
      >
        {t('ui.account_logout_all')}
      </button>
      <button
        type="button"
        class="btn btn-secondary"
        disabled={store.busy}
        onclick={() => void exportData()}
      >
        {t('ui.account_export')}
      </button>
      <button
        type="button"
        class="btn btn-danger-quiet"
        disabled={store.busy}
        onclick={() => store.requestDeleteAccount()}
      >
        {t('ui.account_delete')}
      </button>
    </div>
    <p class="field-hint">{t('ui.account_local_note')}</p>
  </section>
{/if}

<style>
  .screen {
    display: grid;
    gap: var(--space-4);
  }

  .text {
    margin: 0;
  }

  .email {
    font-weight: 600;
    overflow-wrap: anywhere;
  }

  h3 {
    margin: 0;
    font-size: var(--text-lg);
  }

  .tabs {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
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

  .gone {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
    padding: var(--space-4);
    border: 1px dashed var(--color-border-strong);
    border-radius: var(--radius-md);
  }
</style>
