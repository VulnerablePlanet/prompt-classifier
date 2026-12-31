<script lang="ts">
  import { tick } from 'svelte';
  import { t } from '$lib/i18n';
  import type { CommunityStore, PromptRef } from '$lib/stores/community.svelte';
  import DialogFrame from './DialogFrame.svelte';

  let { store, prompt }: { store: CommunityStore; prompt: PromptRef } = $props();

  /** Debe coincidir con las licencias admitidas por el servidor (ADR-043). */
  const LICENSES = ['CC-BY-4.0', 'CC0-1.0', 'MIT'] as const;

  let license = $state<string>(LICENSES[0]);
  let declared = $state(false);
  let missingDeclaration = $state(false);
  let errorCode = $state<string | null>(null);
  let sending = $state(false);
  let form = $state<HTMLFormElement>();

  async function submit(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    missingDeclaration = !declared;
    if (missingDeclaration) {
      await tick();
      form?.querySelector<HTMLElement>('[aria-invalid="true"]')?.focus();
      return;
    }
    if (sending) return;
    sending = true;
    errorCode = (await store.publish(prompt.id, license))?.code ?? null;
    sending = false;
  }
</script>

<DialogFrame id="publish" title={t('ui.publish_title')} onClose={() => store.closeDialog()}>
  <form novalidate bind:this={form} onsubmit={(event) => void submit(event)}>
    <p>{t('ui.publish_body', { title: prompt.title })}</p>
    <p class="field-hint">{t('ui.publish_hint')}</p>
    {#if errorCode}
      <p class="field-error" role="alert">{t(errorCode)}</p>
    {/if}

    <div class="field">
      <label class="field-label" for="publish-license">{t('ui.publish_license')}</label>
      <select
        id="publish-license"
        class="control"
        aria-describedby="publish-license-hint"
        bind:value={license}
      >
        {#each LICENSES as option (option)}
          <option value={option}>{option}</option>
        {/each}
      </select>
      <p id="publish-license-hint" class="field-hint">{t(`ui.license_${license}`)}</p>
    </div>

    <div class="field">
      <label class="checkbox-row">
        <input
          type="checkbox"
          aria-required="true"
          aria-invalid={missingDeclaration}
          aria-describedby={missingDeclaration ? 'publish-declare-error' : undefined}
          bind:checked={declared}
        />
        <span>{t('ui.publish_declare')}</span>
      </label>
      {#if missingDeclaration}
        <p id="publish-declare-error" class="field-error">{t('ui.publish_declare_missing')}</p>
      {/if}
    </div>

    <div class="actions">
      <button type="submit" class="btn btn-primary" disabled={sending} aria-busy={sending}>
        {sending ? t('ui.sending') : t('ui.publish')}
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

  .checkbox-row input {
    flex: none;
  }
</style>
