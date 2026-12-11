<script lang="ts">
  import type { AppError, CategoryDto, PromptDetailDto } from '$lib/api/bindings';
  import { formatDate, t, tc } from '$lib/i18n';

  let {
    detail,
    categories,
    categoryLabels,
    busy = false,
    onClose,
    onCopy,
    onToggleFavorite,
    onSaveEdit,
    onRestoreVersion,
    onTrash,
    onRestorePrompt,
    onDeleteForever,
  }: {
    detail: PromptDetailDto;
    categories: CategoryDto[];
    categoryLabels: Readonly<Record<string, string>>;
    busy?: boolean;
    onClose: () => void;
    onCopy: (detail: PromptDetailDto) => Promise<void>;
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
  } = $props();

  let editing = $state(false);
  let editTitle = $state('');
  let editBody = $state('');
  let editCategoryId = $state<string | null>(null);
  let editTags = $state('');
  let editNote = $state('');
  let editBodyError = $state<string | null>(null);
  let editTitleError = $state<string | null>(null);
  let editTagsError = $state<string | null>(null);

  function startEdit(): void {
    editTitle = detail.title;
    editBody = detail.body;
    editCategoryId = detail.categoryId;
    editTags = detail.tags.join(', ');
    editNote = '';
    editBodyError = null;
    editTitleError = null;
    editTagsError = null;
    editing = true;
  }

  async function submitEdit(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    editBodyError = null;
    editTitleError = null;
    editTagsError = null;

    if (!editBody.trim()) {
      editBodyError = 'prompt.body.empty';
      return;
    }

    const tags = editTags
      .split(',')
      .map((tag) => tag.trim())
      .filter((tag) => tag.length > 0);

    if (tags.length > 32) {
      editTagsError = 'tag.too_many';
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

    if (error.field === 'body') {
      editBodyError = error.code;
    } else if (error.field === 'title') {
      editTitleError = error.code;
    } else if (error.field === 'tags') {
      editTagsError = error.code;
    }
  }
</script>

<div class="detail-backdrop" role="presentation">
  <div
    class="detail-dialog"
    role="dialog"
    aria-modal="true"
    aria-labelledby="detail-title"
    tabindex="-1"
  >
    <header class="detail-header">
      <div>
        <h2 id="detail-title">
          {#if detail.isFavorite}<span class="favorite" aria-hidden="true">★ </span>{/if}
          {detail.title}
        </h2>
        <p class="detail-meta">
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
      <button type="button" class="btn btn-secondary" onclick={onClose}>
        {t('ui.close_detail')}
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
      <form class="editor" novalidate onsubmit={(e) => void submitEdit(e)}>
        <div class="field">
          <label class="field-label" for="edit-title">{t('ui.title_label')}</label>
          <input
            id="edit-title"
            class="control"
            type="text"
            aria-invalid={editTitleError !== null}
            bind:value={editTitle}
          />
          {#if editTitleError}
            <p class="field-error">{t(editTitleError)}</p>
          {/if}
        </div>

        <div class="field">
          <label class="field-label" for="edit-body">{t('ui.body_label')}</label>
          <textarea
            id="edit-body"
            class="control"
            rows="7"
            aria-required="true"
            aria-invalid={editBodyError !== null}
            bind:value={editBody}
          ></textarea>
          {#if editBodyError}
            <p class="field-error">{t(editBodyError)}</p>
          {/if}
        </div>

        <div class="field-row">
          <div class="field">
            <label class="field-label" for="edit-category">{t('ui.category_label')}</label>
            <select id="edit-category" class="control" bind:value={editCategoryId}>
              <option value={null}>{t('ui.category_none')}</option>
              {#each categories as category (category.id)}
                <option value={category.id}>{categoryLabels[category.id] ?? category.name}</option>
              {/each}
            </select>
          </div>
          <div class="field">
            <label class="field-label" for="edit-tags">{t('ui.tags_label')}</label>
            <input
              id="edit-tags"
              class="control"
              type="text"
              aria-invalid={editTagsError !== null}
              bind:value={editTags}
            />
            {#if editTagsError}
              <p class="field-error">{t(editTagsError)}</p>
            {/if}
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

        <div class="detail-actions">
          <button type="submit" class="btn btn-primary" disabled={busy}>
            {t('ui.save_changes')}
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
      <pre class="prompt-body">{detail.body}</pre>

      <div class="detail-actions">
        <button
          type="button"
          class="btn btn-primary"
          disabled={busy}
          onclick={() => void onCopy(detail)}
        >
          {t('ui.copy')}
        </button>
        <button
          type="button"
          class="btn btn-secondary"
          disabled={busy}
          onclick={() => void onToggleFavorite(detail.id)}
        >
          {detail.isFavorite ? t('ui.favorite_remove') : t('ui.favorite_add')}
        </button>
        {#if detail.status === 'active'}
          <button type="button" class="btn btn-secondary" disabled={busy} onclick={startEdit}>
            {t('ui.edit')}
          </button>
          <button
            type="button"
            class="btn btn-danger"
            disabled={busy}
            onclick={() => void onTrash(detail.id)}
          >
            {t('ui.move_to_trash')}
          </button>
        {:else}
          <button
            type="button"
            class="btn btn-secondary"
            disabled={busy}
            onclick={() => void onRestorePrompt(detail.id)}
          >
            {t('ui.restore_prompt')}
          </button>
          <button
            type="button"
            class="btn btn-danger"
            disabled={busy}
            onclick={() => void onDeleteForever(detail.id)}
          >
            {t('ui.delete_forever')}
          </button>
        {/if}
      </div>

      {#if detail.versions.length > 0}
        <section class="versions" aria-labelledby="versions-heading">
          <h3 id="versions-heading">{t('ui.versions_heading')}</h3>
          <ul class="version-list">
            {#each detail.versions as version (version.versionNumber)}
              <li class="version-item">
                <div class="version-top">
                  <strong
                    >{t('ui.version_badge', { version: version.versionNumber })} ·
                    {version.title}</strong
                  >
                  <time datetime={version.createdAt}>{formatDate(version.createdAt)}</time>
                </div>
                {#if version.editorNote}
                  <p class="version-note">{version.editorNote}</p>
                {/if}
                {#if detail.status === 'active' && version.versionNumber !== detail.currentVersionNumber}
                  <button
                    type="button"
                    class="btn-compact"
                    disabled={busy}
                    onclick={() => void onRestoreVersion(detail.id, version.versionNumber)}
                  >
                    {t('ui.restore_version')}
                  </button>
                {/if}
              </li>
            {/each}
          </ul>
        </section>
      {/if}
    {/if}
  </div>
</div>

<style>
  .detail-backdrop {
    position: fixed;
    inset: 0;
    z-index: 20;
    display: grid;
    place-items: center;
    padding: var(--space-4);
    background: rgb(0 0 0 / 55%);
    overflow-y: auto;
  }
  .detail-dialog {
    width: min(100%, 46rem);
    max-height: 90dvh;
    overflow-y: auto;
    padding: var(--space-5);
    border: 1px solid var(--color-border-strong);
    border-radius: var(--radius-md);
    background: var(--color-bg);
    box-shadow: var(--shadow-overlay);
    display: grid;
    gap: var(--space-4);
  }
  .detail-header {
    display: flex;
    flex-wrap: wrap;
    justify-content: space-between;
    align-items: flex-start;
    gap: var(--space-3);
  }
  .detail-header h2 {
    margin: 0;
    font-size: var(--text-lg);
    overflow-wrap: anywhere;
  }
  .detail-meta {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2) var(--space-3);
    margin: var(--space-1) 0 0;
    font-size: var(--text-xs);
    color: var(--color-text-muted);
  }
  .favorite {
    color: var(--color-favorite);
  }
  .detail-tags {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-1);
  }
  .tag-pill {
    padding: 0.15rem var(--space-2);
    border: 1px solid var(--color-border);
    border-radius: var(--radius-sm);
    background: var(--color-surface);
    font-size: var(--text-xs);
  }
  .prompt-body {
    margin: 0;
    padding: var(--space-4);
    border: 1px solid var(--color-border);
    border-radius: var(--radius-sm);
    background: var(--color-surface);
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    font-family: inherit;
    font-size: var(--text-sm);
  }
  .detail-actions {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
  }
  .editor {
    display: grid;
    gap: var(--space-3);
  }
  .field-row {
    display: grid;
    gap: var(--space-3);
  }
  @media (min-width: 40rem) {
    .field-row {
      grid-template-columns: minmax(0, 1fr) minmax(0, 2fr);
    }
  }
  .versions h3 {
    margin: 0 0 var(--space-2);
    font-size: var(--text-base);
  }
  .version-list {
    margin: 0;
    padding: 0;
    list-style: none;
    display: grid;
    gap: var(--space-2);
  }
  .version-item {
    padding: var(--space-3);
    border: 1px solid var(--color-border);
    border-radius: var(--radius-sm);
    display: grid;
    gap: var(--space-1);
  }
  .version-top {
    display: flex;
    flex-wrap: wrap;
    justify-content: space-between;
    gap: var(--space-2);
    font-size: var(--text-sm);
  }
  .version-top time,
  .version-note {
    margin: 0;
    font-size: var(--text-xs);
    color: var(--color-text-muted);
  }
  .btn-compact {
    justify-self: start;
    min-height: 2rem;
    padding: 0 var(--space-3);
    border: 1px solid var(--color-border-strong);
    border-radius: var(--radius-sm);
    background: transparent;
    font-size: var(--text-xs);
    cursor: pointer;
  }
</style>
