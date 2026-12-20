<script lang="ts">
  import { onMount } from 'svelte';
  import { compilePrompt } from '$lib/domain/variables';
  import { t } from '$lib/i18n';
  import Icon from './Icon.svelte';

  let {
    variables,
    template,
    busy = false,
    onCancel,
    onCopy,
  }: {
    variables: string[];
    template: string;
    busy?: boolean;
    onCancel: () => void;
    onCopy: (compiled: string) => void;
  } = $props();

  let values = $state<Record<string, string>>({});
  let preview = $derived(compiled());
  let dialog = $state<HTMLDivElement>();

  onMount(() => {
    dialog?.focus();
  });

  function compiled(): string {
    // Un campo vacío conserva su marcador: solo se sustituye lo que el usuario
    // escribió de verdad.
    const filled = Object.fromEntries(
      Object.entries(values).filter(([, value]) => value.length > 0),
    );
    return compilePrompt(template, filled);
  }

  function submit(event: SubmitEvent): void {
    event.preventDefault();
    onCopy(compiled());
  }
</script>

<div class="fill-backdrop" role="presentation">
  <div
    class="fill-dialog"
    role="dialog"
    aria-modal="true"
    aria-labelledby="fill-title"
    aria-describedby="fill-description"
    tabindex="-1"
    bind:this={dialog}
  >
    <header class="fill-head">
      <div>
        <p class="eyebrow">{t('ui.variables_label')}</p>
        <h3 id="fill-title">{t('ui.fill_variables_title')}</h3>
      </div>
      <button type="button" class="icon-btn" aria-label={t('ui.cancel')} onclick={onCancel}>
        <Icon name="close" size={18} />
      </button>
    </header>

    <p id="fill-description" class="field-hint">{t('ui.fill_variables_desc')}</p>

    <form class="fill-form" novalidate onsubmit={submit}>
      <div class="fields">
        {#each variables as name (name)}
          <div class="field">
            <label class="field-label" for={`variable-${name}`}>
              {t('ui.variable_input_label', { name })}
            </label>
            <input
              id={`variable-${name}`}
              class="control"
              type="text"
              autocomplete="off"
              bind:value={values[name]}
            />
          </div>
        {/each}
      </div>

      <div class="preview">
        <span class="field-label">{t('ui.compiled_preview')}</span>
        <pre class="preview-body">{preview}</pre>
      </div>

      <div class="fill-actions">
        <button type="button" class="btn btn-secondary" onclick={onCancel}>
          {t('ui.cancel')}
        </button>
        <button type="submit" class="btn btn-primary" disabled={busy}>
          <Icon name="copy" size={16} />
          <span>{t('ui.copy_with_values')}</span>
        </button>
      </div>
    </form>
  </div>
</div>

<style>
  .fill-backdrop {
    position: fixed;
    inset: 0;
    z-index: calc(var(--z-overlay) + 1);
    display: grid;
    place-items: center;
    padding: var(--space-4);
    background: var(--color-overlay);
  }

  .fill-dialog {
    display: grid;
    gap: var(--space-3);
    width: min(100%, 34rem);
    max-height: 90dvh;
    overflow-y: auto;
    padding: var(--space-5);
    border: 1px solid var(--color-border-strong);
    border-radius: var(--radius-lg);
    background: var(--color-surface);
    box-shadow: var(--shadow-overlay);
  }

  .fill-head {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: var(--space-3);
  }

  .fill-head h3 {
    margin: var(--space-1) 0 0;
    font-size: var(--text-lg);
  }

  .fill-form {
    display: grid;
    gap: var(--space-4);
  }

  .fields {
    display: grid;
    gap: var(--space-3);
  }

  .preview {
    display: grid;
    gap: var(--space-1);
  }

  .preview-body {
    max-height: 12rem;
    margin: 0;
    padding: var(--space-3);
    overflow: auto;
    border: 1px solid var(--color-border);
    border-radius: var(--radius-sm);
    background: var(--color-surface-muted);
    font-family: var(--font-mono);
    font-size: var(--text-sm);
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }

  .fill-actions {
    display: flex;
    flex-wrap: wrap;
    justify-content: flex-end;
    gap: var(--space-2);
  }

  @media (max-width: 40rem) {
    .fill-backdrop {
      padding: 0;
      align-items: end;
    }

    .fill-dialog {
      width: 100%;
      max-height: 92dvh;
      padding-bottom: calc(var(--space-5) + var(--safe-bottom));
      border-radius: var(--radius-lg) var(--radius-lg) 0 0;
    }
  }
</style>
