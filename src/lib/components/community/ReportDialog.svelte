<script lang="ts">
  import { t } from '$lib/i18n';
  import type { CommunityStore, PromptRef } from '$lib/stores/community.svelte';
  import DialogFrame from './DialogFrame.svelte';

  let { store, prompt }: { store: CommunityStore; prompt: PromptRef } = $props();

  /** Motivos que admite el servidor. */
  const REASONS = ['spam', 'abusive', 'malware', 'copyright', 'personal_data', 'other'] as const;

  let reason = $state<string>(REASONS[0]);
  let text = $state('');
  let errorCode = $state<string | null>(null);
  let sending = $state(false);

  async function submit(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    if (sending) return;
    sending = true;
    errorCode = (await store.report(prompt.id, reason, text))?.code ?? null;
    sending = false;
  }
</script>

<DialogFrame
  id="report"
  title={t('ui.report_title')}
  initialFocus="select"
  onClose={() => store.closeDialog()}
>
  <form novalidate onsubmit={(event) => void submit(event)}>
    <p>{t('ui.report_body', { title: prompt.title })}</p>
    {#if errorCode}
      <p class="field-error" role="alert">{t(errorCode)}</p>
    {/if}
    <div class="field">
      <label class="field-label" for="report-reason">{t('ui.report_reason')}</label>
      <select id="report-reason" class="control" bind:value={reason}>
        {#each REASONS as option (option)}
          <option value={option}>{t(`ui.report_${option}`)}</option>
        {/each}
      </select>
    </div>
    <div class="field">
      <label class="field-label" for="report-detail">{t('ui.report_detail')}</label>
      <textarea id="report-detail" class="control" rows="4" maxlength="1000" bind:value={text}
      ></textarea>
    </div>
    <div class="actions">
      <button type="submit" class="btn btn-primary" disabled={sending} aria-busy={sending}>
        {sending ? t('ui.sending') : t('ui.report_submit')}
      </button>
      <button type="button" class="btn btn-secondary" onclick={() => store.closeDialog()}>
        {t('ui.cancel')}
      </button>
    </div>
  </form>
</DialogFrame>

<style>
  form {
    display: grid;
    gap: var(--space-4);
  }

  p {
    margin: 0;
    overflow-wrap: anywhere;
  }
</style>
