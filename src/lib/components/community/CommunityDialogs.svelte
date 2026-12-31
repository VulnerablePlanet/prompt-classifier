<script lang="ts">
  import { onMount } from 'svelte';
  import { t } from '$lib/i18n';
  import type { CommunityStore } from '$lib/stores/community.svelte';
  import ConfirmDialog from '../ConfirmDialog.svelte';
  import AccountDialog from './AccountDialog.svelte';
  import CommunityDetail from './CommunityDetail.svelte';
  import PublishDialog from './PublishDialog.svelte';
  import ReportDialog from './ReportDialog.svelte';

  /** Diálogos de Comunidad: viven fuera del marco de la app, que queda inerte. */
  let { store }: { store: CommunityStore } = $props();

  let detailOpen = $derived(store.detail !== null);
  let historyPushed = false;

  // "Atrás" (Android, ratón) cierra el detalle en vez de salir de la vista.
  $effect(() => {
    if (detailOpen === historyPushed) return;
    historyPushed = detailOpen;
    if (detailOpen) history.pushState({ promptvaultCommunity: true }, '');
    else history.back();
  });

  onMount(() => {
    function onPopState(): void {
      if (!historyPushed) return;
      historyPushed = false;
      store.closeDialog();
      store.closeDetail();
    }
    window.addEventListener('popstate', onPopState);
    return () => window.removeEventListener('popstate', onPopState);
  });
</script>

{#if store.detail}
  <CommunityDetail prompt={store.detail} {store} />
{/if}

{#if store.dialog?.kind === 'account'}
  <AccountDialog {store} initialMode={store.dialog.mode} />
{:else if store.dialog?.kind === 'publish'}
  <PublishDialog {store} prompt={store.dialog.prompt} />
{:else if store.dialog?.kind === 'report'}
  <ReportDialog {store} prompt={store.dialog.prompt} />
{:else if store.dialog?.kind === 'withdraw'}
  {@const prompt = store.dialog.prompt}
  <ConfirmDialog
    title={t('ui.withdraw_title')}
    body={t('ui.withdraw_body', { title: prompt.title })}
    cancelLabel={t('ui.cancel')}
    confirmLabel={t('ui.withdraw')}
    icon="trash"
    onCancel={() => store.closeDialog()}
    onConfirm={() => void store.withdraw(prompt.id)}
  />
{:else if store.dialog?.kind === 'deleteAccount'}
  <ConfirmDialog
    title={t('ui.account_delete_title')}
    body={t('ui.account_delete_body')}
    cancelLabel={t('ui.cancel')}
    confirmLabel={t('ui.account_delete')}
    icon="trash"
    onCancel={() => store.closeDialog()}
    onConfirm={() => void store.deleteAccount()}
  />
{/if}
