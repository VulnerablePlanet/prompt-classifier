<script lang="ts">
  import { onMount } from 'svelte';
  import { t } from '$lib/i18n';
  import Icon from './Icon.svelte';

  let { onKeep, onDiscard }: { onKeep: () => void; onDiscard: () => void } = $props();

  let keepButton = $state<HTMLButtonElement>();

  onMount(() => {
    keepButton?.focus();
  });
</script>

<div class="confirm-backdrop" role="presentation">
  <div
    class="confirm-dialog"
    role="dialog"
    aria-modal="true"
    aria-labelledby="confirm-title"
    aria-describedby="confirm-body"
  >
    <header class="confirm-head">
      <span class="confirm-icon" aria-hidden="true"><Icon name="edit" size={20} /></span>
      <h2 id="confirm-title">{t('ui.unsaved_title')}</h2>
    </header>
    <p id="confirm-body">{t('ui.unsaved_body')}</p>
    <div class="confirm-actions">
      <button type="button" class="btn btn-secondary" bind:this={keepButton} onclick={onKeep}>
        {t('ui.unsaved_keep')}
      </button>
      <button type="button" class="btn btn-danger" onclick={onDiscard}>
        {t('ui.unsaved_discard')}
      </button>
    </div>
  </div>
</div>

<style>
  .confirm-backdrop {
    position: fixed;
    inset: 0;
    z-index: var(--z-overlay);
    display: grid;
    place-items: center;
    padding: var(--space-4);
    background: var(--color-overlay);
  }

  .confirm-dialog {
    display: grid;
    gap: var(--space-3);
    width: min(100%, 26rem);
    padding: var(--space-5);
    border: 1px solid var(--color-border-strong);
    border-radius: var(--radius-lg);
    background: var(--color-surface);
    box-shadow: var(--shadow-overlay);
  }

  .confirm-head {
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }

  .confirm-icon {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 2.25rem;
    height: 2.25rem;
    border-radius: var(--radius-md);
    background: var(--color-accent-soft);
    color: var(--color-on-accent-soft);
  }

  h2 {
    margin: 0;
    font-size: var(--text-lg);
  }

  p {
    margin: 0;
    color: var(--color-text-muted);
    font-size: var(--text-sm);
  }

  .confirm-actions {
    display: flex;
    flex-wrap: wrap;
    justify-content: flex-end;
    gap: var(--space-2);
    margin-top: var(--space-1);
  }
</style>
