<script lang="ts">
  import type { AppError, CategoryDto, PromptDetailDto, PromptVersionDto } from '$lib/api/bindings';
  import { modal } from '$lib/dom/modal';
  import {
    MAX_TAGS_PER_PROMPT,
    parseTags,
    promptFieldForError,
    type PromptField,
  } from '$lib/domain/prompt-form';
  import { extractVariables } from '$lib/domain/variables';
  import { diffLines, diffStats, versionKindKey } from '$lib/domain/version-diff';
  import { formatDate, t, tc } from '$lib/i18n';
  import ConfirmDialog from './ConfirmDialog.svelte';
  import Icon from './Icon.svelte';
  import VariableFillDialog from './VariableFillDialog.svelte';

  let {
    detail,
    categories,
    categoryLabels,
    busy = false,
    onClose,
    onDirtyChange,
    onCopy,
    onToggleFavorite,
    onSaveEdit,
    onRestoreVersion,
    onTrash,
    onRestorePrompt,
    onDeleteForever,
    onPublish,
  }: {
    detail: PromptDetailDto;
    categories: CategoryDto[];
    categoryLabels: Readonly<Record<string, string>>;
    busy?: boolean;
    onClose: () => void;
    onDirtyChange?: (dirty: boolean) => void;
    onCopy: (detail: PromptDetailDto, body: string) => Promise<void>;
    onToggleFavorite: (id: string) => Promise<void>;
    onSaveEdit: (payload: {
      id: string;
      title: string | null;
      body: string;
      tags: string[];
      categoryId: string | null;
      editorNote: string | null;
    }) => Promise<AppError | null>;
    onRestoreVersion: (promptId: string, versionNumber: string) => Promise<void>;
    onTrash: (id: string) => Promise<void>;
    onRestorePrompt: (id: string) => Promise<void>;
    onDeleteForever: (id: string) => Promise<void>;
    /** Solo con la comunidad conectada. */
    onPublish?: (prompt: { id: string; title: string }) => void;
  } = $props();

  const DIFF_PREVIEW_LINES = 400;

  let editing = $state(false);
  let editTitle = $state('');
  let editBody = $state('');
  let editCategoryId = $state<string | null>(null);
  let editTags = $state('');
  let editNote = $state('');
  let editErrors = $state<Partial<Record<PromptField, string>>>({});
  let editForm = $state<HTMLFormElement>();

  let fillOpen = $state(false);
  let confirmingDelete = $state(false);
  let openDiff = $state<Record<string, boolean>>({});

  let variables = $derived(extractVariables(detail.body));
  let isDirty = $derived(
    editing &&
      (editTitle !== detail.title ||
        editBody !== detail.body ||
        editCategoryId !== detail.categoryId ||
        editTags !== detail.tags.join(', ') ||
        editNote.trim().length > 0),
  );

  $effect(() => {
    onDirtyChange?.(isDirty);
  });

  function placeholder(name: string): string {
    return `{{${name}}}`;
  }

  function startEdit(): void {
    editTitle = detail.title;
    editBody = detail.body;
    editCategoryId = detail.categoryId;
    editTags = detail.tags.join(', ');
    editNote = '';
    editErrors = {};
    editing = true;
  }

  function showEditError(field: PromptField, code: string): void {
    editErrors = { [field]: code };
    editForm?.querySelector<HTMLElement>(`#edit-${field}`)?.focus();
  }

  function onEditBodyKeydown(event: KeyboardEvent): void {
    if (event.key === 'Enter' && (event.ctrlKey || event.metaKey) && !busy) {
      event.preventDefault();
      editForm?.requestSubmit();
    }
  }

  async function submitEdit(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    editErrors = {};

    if (!editBody.trim()) {
      showEditError('body', 'prompt.body.empty');
      return;
    }

    const tags = parseTags(editTags);
    if (tags.length > MAX_TAGS_PER_PROMPT) {
      showEditError('tags', 'tag.too_many');
      return;
    }

    const error = await onSaveEdit({
      id: detail.id,
      title: editTitle.trim() ? editTitle.trim() : null,
      body: editBody,
      tags,
      categoryId: editCategoryId,
      editorNote: editNote.trim() ? editNote.trim() : null,
    });

    if (!error) {
      editing = false;
      return;
    }

    // Los errores que no son de un campo ya los anuncia `App` en un aviso.
    const field = promptFieldForError(error);
    if (field) showEditError(field, error.code);
  }

  function copyNow(): void {
    if (variables.length > 0) {
      fillOpen = true;
      return;
    }
    void onCopy(detail, detail.body);
  }

  function previousVersion(version: PromptVersionDto): PromptVersionDto | null {
    const number = Number(version.versionNumber);
    if (!Number.isFinite(number)) return null;
    return (
      detail.versions.find((candidate) => Number(candidate.versionNumber) === number - 1) ?? null
    );
  }

  /** Costoso (LCS): se llama solo al desplegar una versión, nunca por adelantado. */
  function compareVersions(previous: PromptVersionDto, version: PromptVersionDto) {
    const lines = diffLines(previous.body, version.body);
    return { lines, stats: diffStats(lines) };
  }

  function toggleDiff(versionNumber: string): void {
    openDiff = { ...openDiff, [versionNumber]: !openDiff[versionNumber] };
  }
</script>

<div
  class="modal-backdrop detail-backdrop"
  role="presentation"
  use:modal={{
    onEscape: onClose,
    initialFocus: '.detail-dialog',
    fallbackFocus: '#library-heading',
  }}
>
  <div
    class="modal-dialog detail-dialog"
    role="dialog"
    aria-modal="true"
    aria-labelledby="detail-title"
    tabindex="-1"
  >
    <header class="detail-header">
      <div class="detail-heading">
        <p class="eyebrow">{t('ui.detail_heading')}</p>
        <h2 id="detail-title">
          {#if detail.isFavorite}<span class="visually-hidden">{t('ui.favorite')}: </span><span
              class="favorite"
              aria-hidden="true"><Icon name="star" size={20} filled /></span
            >{/if}{detail.title}
        </h2>
        <p class="meta-list detail-meta">
          <span>{t('ui.version_badge', { version: detail.currentVersionNumber })}</span>
          <span>{tc('ui.uses', detail.useCount)}</span>
          <time datetime={detail.updatedAt}
            >{t('ui.updated_at', { date: formatDate(detail.updatedAt) })}</time
          >
          {#if detail.categoryId && categoryLabels[detail.categoryId]}
            <span>{categoryLabels[detail.categoryId]}</span>
          {/if}
        </p>
      </div>
      <button type="button" class="icon-btn" aria-label={t('ui.close_detail')} onclick={onClose}>
        <Icon name="close" size={18} />
      </button>
    </header>

    {#if detail.tags.length > 0 && !editing}
      <div class="detail-tags">
        {#each detail.tags as tag (tag)}
          <span class="tag-pill">{tag}</span>
        {/each}
      </div>
    {/if}

    {#if editing}
      <form
        class="editor"
        novalidate
        bind:this={editForm}
        onsubmit={(event) => void submitEdit(event)}
      >
        <div class="field">
          <label class="field-label" for="edit-title">{t('ui.title_label')}</label>
          <input
            id="edit-title"
            class="control"
            type="text"
            aria-invalid={editErrors.title !== undefined}
            aria-describedby={editErrors.title ? 'edit-title-error' : undefined}
            bind:value={editTitle}
          />
          {#if editErrors.title}
            <p id="edit-title-error" class="field-error">{t(editErrors.title)}</p>
          {/if}
        </div>

        <div class="field">
          <label class="field-label" for="edit-body">{t('ui.body_label')}</label>
          <textarea
            id="edit-body"
            class="control edit-body"
            rows="8"
            aria-required="true"
            aria-invalid={editErrors.body !== undefined}
            aria-describedby={editErrors.body ? 'edit-body-error' : undefined}
            bind:value={editBody}
            onkeydown={onEditBodyKeydown}
          ></textarea>
          {#if editErrors.body}
            <p id="edit-body-error" class="field-error">{t(editErrors.body)}</p>
          {/if}
        </div>

        <div class="field-row">
          <div class="field">
            <label class="field-label" for="edit-category">{t('ui.category_label')}</label>
            <select
              id="edit-category"
              class="control"
              aria-invalid={editErrors.category !== undefined}
              aria-describedby={editErrors.category ? 'edit-category-error' : undefined}
              bind:value={editCategoryId}
            >
              <option value={null}>{t('ui.category_none')}</option>
              {#each categories as category (category.id)}
                <option value={category.id}>{categoryLabels[category.id] ?? category.name}</option>
              {/each}
            </select>
            {#if editErrors.category}
              <p id="edit-category-error" class="field-error">{t(editErrors.category)}</p>
            {/if}
          </div>
          <div class="field">
            <label class="field-label" for="edit-tags">{t('ui.tags_label')}</label>
            <input
              id="edit-tags"
              class="control"
              type="text"
              autocomplete="off"
              aria-invalid={editErrors.tags !== undefined}
              aria-describedby={editErrors.tags
                ? 'edit-tags-error edit-tags-hint'
                : 'edit-tags-hint'}
              bind:value={editTags}
            />
            {#if editErrors.tags}
              <p id="edit-tags-error" class="field-error">{t(editErrors.tags)}</p>
            {/if}
            <p id="edit-tags-hint" class="field-hint">{t('ui.tags_hint_edit')}</p>
          </div>
        </div>

        <div class="field">
          <label class="field-label" for="edit-note">{t('ui.editor_note_label')}</label>
          <input
            id="edit-note"
            class="control"
            type="text"
            placeholder={t('ui.editor_note_placeholder')}
            bind:value={editNote}
          />
        </div>

        <div class="action-bar">
          <button type="submit" class="btn btn-primary" disabled={busy} aria-busy={busy}>
            {busy ? t('ui.saving') : t('ui.save_changes')}
          </button>
          <button
            type="button"
            class="btn btn-secondary"
            disabled={busy}
            onclick={() => (editing = false)}
          >
            {t('ui.cancel')}
          </button>
        </div>
      </form>
    {:else}
      {#if variables.length > 0}
        <div class="variables-box">
          <span class="field-label">{t('ui.variables_detected')}</span>
          <div class="variables-list">
            {#each variables as name (name)}
              <span class="tag-pill mono">{placeholder(name)}</span>
            {/each}
          </div>
          <p class="field-hint">{t('ui.variables_hint')}</p>
        </div>
      {/if}

      <pre class="prompt-body">{detail.body}</pre>

      <div class="action-bar">
        <button type="button" class="btn btn-primary copy-button" disabled={busy} onclick={copyNow}>
          <Icon name="copy" size={16} />
          <span>{t('ui.copy_prompt')}</span>
        </button>
        <button
          type="button"
          class="btn btn-secondary"
          disabled={busy}
          onclick={() => void onToggleFavorite(detail.id)}
        >
          <Icon name="star" size={15} filled={detail.isFavorite} />
          <span>{detail.isFavorite ? t('ui.favorite_remove') : t('ui.favorite_add')}</span>
        </button>
        {#if detail.status === 'active'}
          <button type="button" class="btn btn-secondary" disabled={busy} onclick={startEdit}>
            <Icon name="edit" size={15} />
            <span>{t('ui.edit')}</span>
          </button>
          {#if onPublish}
            <button
              type="button"
              class="btn btn-secondary"
              disabled={busy}
              onclick={() => onPublish({ id: detail.id, title: detail.title })}
            >
              <Icon name="users" size={15} />
              <span>{t('ui.publish')}</span>
            </button>
          {/if}
          <button
            type="button"
            class="btn btn-danger-quiet"
            disabled={busy}
            onclick={() => void onTrash(detail.id)}
          >
            <Icon name="trash" size={15} />
            <span>{t('ui.move_to_trash')}</span>
          </button>
        {:else}
          <button
            type="button"
            class="btn btn-secondary"
            disabled={busy}
            onclick={() => void onRestorePrompt(detail.id)}
          >
            <Icon name="restore" size={15} />
            <span>{t('ui.restore_prompt')}</span>
          </button>
          <button
            type="button"
            class="btn btn-danger"
            disabled={busy}
            onclick={() => (confirmingDelete = true)}
          >
            <Icon name="trash" size={15} />
            <span>{t('ui.delete_forever')}</span>
          </button>
        {/if}
      </div>

      {#if detail.versions.length > 0}
        <section class="versions" aria-labelledby="versions-heading">
          <h3 id="versions-heading">{t('ui.versions_heading')}</h3>
          <ul class="version-list">
            {#each detail.versions as version (version.versionNumber)}
              {@const kindKey = versionKindKey(version.changeKind)}
              {@const previous = previousVersion(version)}
              {@const expanded = openDiff[version.versionNumber] === true}
              <li class="version-item">
                <div class="version-top">
                  <div class="version-labels">
                    <strong>{t('ui.version_badge', { version: version.versionNumber })}</strong>
                    {#if kindKey}
                      <span class="badge">{t(kindKey)}</span>
                    {/if}
                    {#if version.versionNumber === detail.currentVersionNumber}
                      <span class="badge current-badge">{t('ui.version_current')}</span>
                    {/if}
                  </div>
                  <time datetime={version.createdAt}>{formatDate(version.createdAt)}</time>
                </div>
                <p class="version-title">{version.title}</p>
                {#if version.editorNote}
                  <p class="version-note">{version.editorNote}</p>
                {/if}
                <div class="version-actions">
                  {#if detail.status === 'active' && version.versionNumber !== detail.currentVersionNumber}
                    <button
                      type="button"
                      class="btn btn-secondary btn-sm"
                      disabled={busy}
                      onclick={() => void onRestoreVersion(detail.id, version.versionNumber)}
                    >
                      {t('ui.restore_version')}
                    </button>
                  {/if}
                  {#if previous}
                    <button
                      type="button"
                      class="link-btn"
                      aria-expanded={expanded}
                      onclick={() => toggleDiff(version.versionNumber)}
                    >
                      {expanded ? t('ui.version_diff_hide') : t('ui.version_diff_show')}
                    </button>
                  {/if}
                </div>

                {#if expanded && previous}
                  {@const diff = compareVersions(previous, version)}
                  <div class="version-diff">
                    <p class="diff-summary">
                      <span
                        >{t('ui.version_diff_title', {
                          version: previous.versionNumber,
                        })}</span
                      >
                      <span class="diff-stats">{t('ui.version_diff_stats', { ...diff.stats })}</span
                      >
                    </p>
                    <ol class="diff-lines">
                      {#each diff.lines.slice(0, DIFF_PREVIEW_LINES) as line, index (index)}
                        <li class="diff-line" data-type={line.type}>
                          <span class="diff-marker" aria-hidden="true">
                            {line.type === 'added' ? '+' : line.type === 'removed' ? '−' : ' '}
                          </span>
                          {#if line.type === 'added'}
                            <span class="visually-hidden">{t('ui.version_diff_added')}</span>
                          {:else if line.type === 'removed'}
                            <span class="visually-hidden">{t('ui.version_diff_removed')}</span>
                          {/if}
                          <span class="diff-text">{line.text.length > 0 ? line.text : ' '}</span>
                        </li>
                      {/each}
                    </ol>
                    {#if diff.lines.length > DIFF_PREVIEW_LINES}
                      <p class="field-hint">
                        {t('ui.version_diff_truncated', { count: DIFF_PREVIEW_LINES })}
                      </p>
                    {/if}
                  </div>
                {/if}
              </li>
            {/each}
          </ul>
        </section>
      {/if}
    {/if}
  </div>
</div>

{#if fillOpen}
  <VariableFillDialog
    {variables}
    template={detail.body}
    {busy}
    onCancel={() => (fillOpen = false)}
    onCopy={(compiled: string) => {
      fillOpen = false;
      void onCopy(detail, compiled);
    }}
  />
{/if}

{#if confirmingDelete}
  <ConfirmDialog
    title={t('ui.delete_confirm_title')}
    body={t('ui.delete_confirm_body', { title: detail.title })}
    cancelLabel={t('ui.cancel')}
    confirmLabel={t('ui.delete_confirm_btn')}
    icon="trash"
    onCancel={() => (confirmingDelete = false)}
    onConfirm={() => {
      confirmingDelete = false;
      void onDeleteForever(detail.id);
    }}
  />
{/if}

<style>
  .detail-dialog {
    --modal-width: 48rem;
    gap: var(--space-4);
    background: var(--color-bg);
  }

  .detail-header {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: var(--space-3);
  }

  .detail-heading {
    min-width: 0;
  }

  .detail-header h2 {
    margin: var(--space-1) 0 0;
    font-size: var(--text-xl);
    overflow-wrap: anywhere;
  }

  .detail-meta {
    margin-top: var(--space-2);
    color: var(--color-text-muted);
  }

  .favorite {
    display: inline-block;
    margin-inline-end: var(--space-2);
    vertical-align: -0.1em;
    color: var(--color-favorite);
  }

  .detail-tags {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-1);
  }

  .prompt-body {
    margin: 0;
    padding: var(--space-4);
    border: 1px solid var(--color-border);
    border-radius: var(--radius-md);
    background: var(--color-surface);
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    font-family: var(--font-mono);
    font-size: var(--text-sm);
    line-height: 1.6;
  }

  .variables-box {
    display: grid;
    gap: var(--space-2);
    padding: var(--space-3);
    border: 1px solid var(--color-border);
    border-radius: var(--radius-md);
    background: var(--color-accent-soft);
  }

  .variables-list {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-1);
  }

  .variables-box .field-hint {
    color: var(--color-on-accent-soft);
  }

  .action-bar {
    position: sticky;
    bottom: calc(-1 * var(--space-5));
    z-index: 1;
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
    padding: var(--space-3) 0;
    border-top: 1px solid var(--color-border);
    background: var(--color-bg);
  }

  .copy-button {
    min-width: 12rem;
  }

  .editor {
    display: grid;
    gap: var(--space-4);
  }

  .edit-body {
    min-height: 10rem;
    font-family: var(--font-mono);
    font-size: var(--text-sm);
  }

  .versions h3 {
    margin: 0 0 var(--space-2);
    font-size: var(--text-base);
  }

  .version-list {
    display: grid;
    gap: var(--space-2);
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .version-item {
    display: grid;
    gap: var(--space-1);
    padding: var(--space-3);
    border: 1px solid var(--color-border);
    border-radius: var(--radius-sm);
    background: var(--color-surface);
  }

  .version-top {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
    font-size: var(--text-sm);
  }

  .version-labels {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-1);
  }

  .current-badge {
    background: var(--color-success-soft);
    color: var(--color-on-success-soft);
  }

  .version-title {
    margin: 0;
    font-size: var(--text-sm);
    color: var(--color-text-muted);
  }

  .version-top time,
  .version-note {
    margin: 0;
    font-size: var(--text-xs);
    color: var(--color-text-muted);
  }

  .version-actions {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-3);
    margin-top: var(--space-1);
  }

  .version-diff {
    margin-top: var(--space-2);
    border: 1px solid var(--color-border);
    border-radius: var(--radius-sm);
    overflow: hidden;
  }

  .diff-summary {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
    margin: 0;
    padding: var(--space-2) var(--space-3);
    border-bottom: 1px solid var(--color-border);
    background: var(--color-surface-muted);
    font-size: var(--text-xs);
    font-weight: 600;
  }

  .diff-stats {
    font-family: var(--font-mono);
  }

  .diff-lines {
    display: grid;
    margin: 0;
    padding: 0;
    list-style: none;
    font-family: var(--font-mono);
    font-size: var(--text-xs);
    line-height: 1.5;
  }

  .diff-line {
    display: flex;
    gap: var(--space-2);
    padding: 0 var(--space-3);
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }

  .diff-line[data-type='added'] {
    background: var(--color-added-soft);
    color: var(--color-added);
  }

  .diff-line[data-type='removed'] {
    background: var(--color-removed-soft);
    color: var(--color-removed);
  }

  .diff-marker {
    flex: none;
    width: 1ch;
    text-align: center;
  }

  .diff-text {
    min-width: 0;
  }

  @media (max-width: 48rem) {
    .detail-backdrop {
      display: block;
      padding: 0;
    }

    .detail-dialog {
      width: 100%;
      height: 100dvh;
      max-height: none;
      padding: calc(var(--space-4) + var(--safe-top)) var(--space-4) 0;
      padding-left: calc(var(--space-4) + var(--safe-left));
      padding-right: calc(var(--space-4) + var(--safe-right));
      border: none;
      border-radius: 0;
    }

    .action-bar {
      bottom: 0;
      padding-bottom: calc(var(--space-3) + var(--safe-bottom));
    }

    .action-bar .btn {
      flex: 1 1 auto;
    }

    .copy-button {
      flex-basis: 100%;
    }
  }
</style>
