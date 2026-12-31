<script lang="ts">
  import { modal } from '$lib/dom/modal';
  import Icon from './Icon.svelte';

  /**
   * Confirmación de una acción que pierde datos. El foco inicial cae en la
   * salida segura, y Escape equivale a ella.
   */
  let {
    title,
    body,
    confirmLabel,
    cancelLabel,
    icon = 'edit',
    onConfirm,
    onCancel,
  }: {
    title: string;
    body: string;
    confirmLabel: string;
    cancelLabel: string;
    icon?: 'edit' | 'trash';
    onConfirm: () => void;
    onCancel: () => void;
  } = $props();
</script>

<div
  class="modal-backdrop"
  role="presentation"
  use:modal={{
    onEscape: onCancel,
    initialFocus: '[data-safe]',
    fallbackFocus: '#library-heading',
  }}
>
  <div
    class="modal-dialog confirm-dialog"
    role="alertdialog"
    aria-modal="true"
    aria-labelledby="confirm-title"
    aria-describedby="confirm-body"
  >
    <header class="confirm-head">
      <span class="confirm-icon" data-icon={icon} aria-hidden="true">
        <Icon name={icon} size={20} />
      </span>
      <h2 id="confirm-title">{title}</h2>
    </header>
    <p id="confirm-body">{body}</p>
    <div class="confirm-actions">
      <button type="button" class="btn btn-secondary" data-safe onclick={onCancel}>
        {cancelLabel}
      </button>
      <button type="button" class="btn btn-danger" onclick={onConfirm}>
        {confirmLabel}
      </button>
    </div>
  </div>
</div>

<style>
  .confirm-dialog {
    --modal-width: 26rem;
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
    flex: none;
    width: 2.25rem;
    height: 2.25rem;
    border-radius: var(--radius-md);
    background: var(--color-accent-soft);
    color: var(--color-on-accent-soft);
  }

  .confirm-icon[data-icon='trash'] {
    background: var(--color-danger-soft);
    color: var(--color-danger-text);
  }

  h2 {
    margin: 0;
    font-size: var(--text-lg);
  }

  p {
    margin: 0;
    color: var(--color-text-muted);
    font-size: var(--text-sm);
    overflow-wrap: anywhere;
  }

  .confirm-actions {
    display: flex;
    flex-wrap: wrap;
    justify-content: flex-end;
    gap: var(--space-2);
    margin-top: var(--space-1);
  }
</style>
