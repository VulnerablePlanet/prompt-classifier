<script lang="ts">
  import { tick } from 'svelte';
  import { api } from '$lib/api/client';
  import type { AppError } from '$lib/api/bindings';
  import type { createTaxonomyStore } from '$lib/stores/taxonomy.svelte';
  import { MAX_TAGS_PER_PROMPT, parseTags, promptFieldForError } from '$lib/domain/prompt-form';
  import { t } from '$lib/i18n';
  import Icon from './Icon.svelte';

  let {
    taxonomy,
    onSaved,
    onToast,
    onDirtyChange,
    resetToken = 0,
  }: {
    taxonomy: ReturnType<typeof createTaxonomyStore>;
    onSaved: () => Promise<void>;
    onToast: (payload: {
      kind: 'ok' | 'error';
      key: string;
      params?: Record<string, string | number>;
    }) => void;
    onDirtyChange: (dirty: boolean) => void;
    resetToken?: number;
  } = $props();

  const MAX_SUGGESTIONS = 15;

  let title = $state('');
  let body = $state('');
  let tags = $state('');
  let categoryId = $state<string | null>(null);
  let saving = $state(false);

  let titleError = $state<string | null>(null);
  let bodyError = $state<string | null>(null);
  let tagsError = $state<string | null>(null);
  let categoryError = $state<string | null>(null);

  let titleInput = $state<HTMLInputElement>();
  let bodyInput = $state<HTMLTextAreaElement>();
  let categoryInput = $state<HTMLSelectElement>();
  let tagsInput = $state<HTMLInputElement>();

  let showNewCategory = $state(false);
  let newCategoryName = $state('');
  let newCategoryParentId = $state<string | null>(null);
  let newCategoryError = $state<string | null>(null);
  let creatingCategory = $state(false);
  let newCategoryInput = $state<HTMLInputElement>();

  let tagList = $derived(parseTags(tags));
  let suggestions = $derived(taxonomy.tagNames.slice(0, MAX_SUGGESTIONS));
  let isDirty = $derived(
    title.trim().length > 0 || body.trim().length > 0 || tags.trim().length > 0,
  );

  $effect(() => {
    onDirtyChange(isDirty);
  });

  // El coordinador incrementa `resetToken` cuando el usuario decide descartar
  // el borrador (p. ej. al abrir otro prompt desde la biblioteca).
  let seenResetToken = $state<number | null>(null);
  $effect(() => {
    if (seenResetToken !== null && resetToken !== seenResetToken) {
      resetForm();
    }
    seenResetToken = resetToken;
  });

  function resetForm(): void {
    title = '';
    body = '';
    tags = '';
    categoryId = null;
    titleError = null;
    bodyError = null;
    tagsError = null;
    categoryError = null;
    showNewCategory = false;
    newCategoryName = '';
    newCategoryParentId = null;
    newCategoryError = null;
  }

  function toggleTag(name: string): void {
    tags = (
      tagList.includes(name) ? tagList.filter((tag) => tag !== name) : [...tagList, name]
    ).join(', ');
    tagsError = null;
  }

  function showError(error: AppError): void {
    const key = error.code;
    switch (promptFieldForError(error)) {
      case 'title':
        titleError = key;
        titleInput?.focus();
        break;
      case 'body':
        bodyError = key;
        bodyInput?.focus();
        break;
      case 'tags':
        tagsError = key;
        tagsInput?.focus();
        break;
      case 'category':
        categoryError = key;
        categoryInput?.focus();
        break;
      case null:
        onToast({ kind: 'error', key });
    }
  }

  async function toggleNewCategory(): Promise<void> {
    showNewCategory = !showNewCategory;
    newCategoryError = null;
    if (showNewCategory) {
      await tick();
      newCategoryInput?.focus();
    }
  }

  async function save(): Promise<void> {
    titleError = null;
    bodyError = null;
    tagsError = null;
    categoryError = null;

    if (!body.trim()) {
      bodyError = 'prompt.body.empty';
      bodyInput?.focus();
      return;
    }

    if (tagList.length > MAX_TAGS_PER_PROMPT) {
      tagsError = 'tag.too_many';
      tagsInput?.focus();
      return;
    }

    saving = true;
    const result = await api.prompt.create({
      title: title.trim() ? title.trim() : null,
      body,
      tags: tagList,
      categoryId,
      source: 'editor',
    });
    saving = false;

    if (result.ok) {
      onToast({ kind: 'ok', key: 'ui.saved' });
      title = '';
      body = '';
      tags = '';
      bodyInput?.focus();
      await onSaved();
    } else {
      showError(result.error);
    }
  }

  async function createCategory(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    newCategoryError = null;
    if (!newCategoryName.trim()) {
      newCategoryError = 'category.name.empty';
      newCategoryInput?.focus();
      return;
    }

    creatingCategory = true;
    const res = await api.category.create({
      name: newCategoryName.trim(),
      parentId: newCategoryParentId,
    });
    creatingCategory = false;

    if (!res.ok) {
      newCategoryError = res.error.code;
      newCategoryInput?.focus();
      return;
    }

    newCategoryName = '';
    newCategoryParentId = null;
    showNewCategory = false;
    categoryId = res.value.id;
    onToast({ kind: 'ok', key: 'ui.category_created' });
    await taxonomy.reload();
    // El formulario se cerró: el foco vuelve al selector que ya la tiene elegida.
    categoryInput?.focus();
  }

  function submit(event: SubmitEvent): void {
    event.preventDefault();
    void save();
  }

  function onBodyKeydown(event: KeyboardEvent): void {
    if (event.key === 'Enter' && (event.ctrlKey || event.metaKey)) {
      event.preventDefault();
      void save();
    }
  }
</script>

<section id="nuevo" class="editor-screen" aria-labelledby="editor-heading">
  <div class="panel editor-panel">
    <header class="section-head">
      <div>
        <p class="eyebrow">{t('ui.nav_new')}</p>
        <h2 id="editor-heading" tabindex="-1">{t('ui.new_prompt')}</h2>
      </div>
      <span class="editor-badge">
        <Icon name="code" size={14} />
        <span>{t('ui.variables_label')}</span>
      </span>
    </header>

    <form class="editor" novalidate onsubmit={submit}>
      <div class="field">
        <label class="field-label" for="prompt-title">{t('ui.title_label')}</label>
        <input
          id="prompt-title"
          class="control"
          type="text"
          placeholder={t('ui.title_placeholder')}
          aria-invalid={titleError !== null}
          aria-describedby={titleError ? 'prompt-title-error' : undefined}
          bind:this={titleInput}
          bind:value={title}
          oninput={() => (titleError = null)}
        />
        {#if titleError}
          <p id="prompt-title-error" class="field-error">{t(titleError)}</p>
        {/if}
      </div>

      <div class="field">
        <label class="field-label" for="prompt-body">{t('ui.body_label')}</label>
        <textarea
          id="prompt-body"
          class="control body-input"
          rows="7"
          placeholder={t('ui.body_placeholder')}
          aria-required="true"
          aria-invalid={bodyError !== null}
          aria-describedby={bodyError ? 'prompt-body-error' : 'prompt-body-hint'}
          bind:this={bodyInput}
          bind:value={body}
          oninput={() => (bodyError = null)}
          onkeydown={onBodyKeydown}
        ></textarea>
        {#if bodyError}
          <p id="prompt-body-error" class="field-error">{t(bodyError)}</p>
        {:else}
          <p id="prompt-body-hint" class="field-hint">{t('ui.variables_editor_hint')}</p>
        {/if}
      </div>

      <div class="field-row">
        <div class="field">
          <div class="label-with-action">
            <label class="field-label" for="prompt-category">{t('ui.category_label')}</label>
            <button
              type="button"
              class="link-btn"
              aria-expanded={showNewCategory}
              onclick={() => void toggleNewCategory()}
            >
              {t('ui.new_category_toggle')}
            </button>
          </div>
          <select
            id="prompt-category"
            class="control"
            aria-invalid={categoryError !== null}
            aria-describedby={categoryError ? 'prompt-category-error' : undefined}
            bind:this={categoryInput}
            bind:value={categoryId}
            onchange={() => (categoryError = null)}
          >
            <option value={null}>{t('ui.category_none')}</option>
            {#each taxonomy.categories as category (category.id)}
              <option value={category.id}>{taxonomy.labels[category.id] ?? category.name}</option>
            {/each}
          </select>
          {#if categoryError}
            <p id="prompt-category-error" class="field-error">{t(categoryError)}</p>
          {/if}
        </div>

        <div class="field">
          <label class="field-label" for="prompt-tags">{t('ui.tags_label')}</label>
          <input
            id="prompt-tags"
            class="control"
            type="text"
            autocomplete="off"
            aria-invalid={tagsError !== null}
            aria-describedby={tagsError ? 'tags-error tags-hint' : 'tags-hint'}
            bind:this={tagsInput}
            bind:value={tags}
            oninput={() => (tagsError = null)}
          />
          {#if tagsError}
            <p id="tags-error" class="field-error">{t(tagsError)}</p>
          {/if}
          <p id="tags-hint" class="field-hint">{t('ui.tags_hint')}</p>
        </div>
      </div>

      {#if showNewCategory}
        <div class="inline-category" role="group" aria-label={t('ui.new_category_group')}>
          <div class="field-row">
            <div class="field">
              <label class="field-label" for="new-cat-parent">{t('ui.category_parent_label')}</label
              >
              <select
                id="new-cat-parent"
                class="control"
                form="new-category-form"
                bind:value={newCategoryParentId}
              >
                <option value={null}>{t('ui.category_none')}</option>
                {#each taxonomy.categories as category (category.id)}
                  <option value={category.id}
                    >{taxonomy.labels[category.id] ?? category.name}</option
                  >
                {/each}
              </select>
            </div>
            <div class="field">
              <label class="field-label" for="new-cat-name">{t('ui.category_name_label')}</label>
              <input
                id="new-cat-name"
                class="control"
                type="text"
                autocomplete="off"
                form="new-category-form"
                placeholder={t('ui.category_name_placeholder')}
                aria-invalid={newCategoryError !== null}
                aria-describedby={newCategoryError ? 'new-cat-error' : undefined}
                bind:this={newCategoryInput}
                bind:value={newCategoryName}
                oninput={() => (newCategoryError = null)}
              />
              {#if newCategoryError}
                <p id="new-cat-error" class="field-error">{t(newCategoryError)}</p>
              {/if}
            </div>
          </div>
          <div class="actions">
            <button
              type="submit"
              class="btn btn-secondary"
              form="new-category-form"
              disabled={creatingCategory}
              aria-busy={creatingCategory}
            >
              {t('ui.category_create_btn')}
            </button>
          </div>
        </div>
      {/if}

      {#if suggestions.length > 0}
        <div class="suggestions" role="group" aria-labelledby="suggestions-label">
          <span id="suggestions-label" class="suggestions-label">{t('ui.suggestions_label')}</span>
          {#each suggestions as suggestion (suggestion)}
            <button
              type="button"
              class="chip"
              aria-pressed={tagList.includes(suggestion)}
              onclick={() => toggleTag(suggestion)}>{suggestion}</button
            >
          {/each}
        </div>
      {/if}

      <div class="actions">
        <button type="submit" class="btn btn-primary" disabled={saving} aria-busy={saving}>
          {saving ? t('ui.saving') : t('ui.save')}
        </button>
        <span class="shortcut-hint">{t('ui.shortcut_hint')}</span>
      </div>
    </form>

    <!--
      HTML no permite anidar formularios: los campos se muestran junto a la
      categoría y se asocian a este con el atributo `form`.
    -->
    <form
      id="new-category-form"
      novalidate
      hidden
      onsubmit={(event) => void createCategory(event)}
    ></form>
  </div>
</section>

<style>
  .editor-panel {
    display: grid;
    gap: var(--space-4);
  }

  .editor-badge {
    display: inline-flex;
    align-items: center;
    gap: var(--space-1);
    padding: 0.2rem var(--space-2);
    border: 1px solid var(--color-border);
    border-radius: var(--radius-full);
    background: var(--color-surface-muted);
    color: var(--color-text-muted);
    font-size: var(--text-xs);
    font-weight: 600;
  }

  .editor {
    display: grid;
    gap: var(--space-4);
  }

  .body-input {
    min-height: 10rem;
    font-family: var(--font-mono);
    font-size: var(--text-sm);
  }

  .label-with-action {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
  }

  .suggestions {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-2);
  }

  .suggestions-label {
    margin-inline-end: var(--space-1);
    font-size: var(--text-sm);
    color: var(--color-text-muted);
  }

  .shortcut-hint {
    font-size: var(--text-sm);
    color: var(--color-text-muted);
  }

  @media (pointer: coarse) {
    .shortcut-hint {
      display: none;
    }
  }

  .inline-category {
    display: grid;
    gap: var(--space-3);
    padding: var(--space-4);
    border: 1px solid var(--color-border);
    border-radius: var(--radius-md);
    background: var(--color-surface-muted);
  }
</style>
