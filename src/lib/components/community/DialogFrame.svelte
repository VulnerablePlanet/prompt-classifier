<script lang="ts">
  import type { Snippet } from 'svelte';
  import { modal } from '$lib/dom/modal';
  import { t } from '$lib/i18n';
  import Icon from '../Icon.svelte';

  /** Marco común de los diálogos de Comunidad: título, cierre y foco. */
  let {
    id,
    title,
    width = '32rem',
    initialFocus,
    onClose,
    children,
  }: {
    id: string;
    title: string;
    width?: string;
    initialFocus?: string;
    onClose: () => void;
    children: Snippet;
  } = $props();
</script>

<div
  class="modal-backdrop"
  role="presentation"
  use:modal={{
    onEscape: onClose,
    initialFocus: initialFocus ?? '.modal-dialog',
    fallbackFocus: '#community-view-heading, #profile-heading, #library-heading',
  }}
>
  <div
    class="modal-dialog"
    style:--modal-width={width}
    role="dialog"
    aria-modal="true"
    aria-labelledby="{id}-title"
    tabindex="-1"
  >
    <header>
      <h2 id="{id}-title">{title}</h2>
      <button type="button" class="icon-btn" aria-label={t('ui.close')} onclick={onClose}>
        <Icon name="close" size={18} />
      </button>
    </header>
    {@render children()}
  </div>
</div>

<style>
  .modal-dialog {
    gap: var(--space-4);
  }

  header {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: var(--space-3);
  }

  h2 {
    min-width: 0;
    margin: var(--space-1) 0 0;
    font-size: var(--text-xl);
    overflow-wrap: anywhere;
  }
</style>
