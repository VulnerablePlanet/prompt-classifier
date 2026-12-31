<script lang="ts">
  import type { CommunityMark, CommunityPromptDto } from '$lib/api/community';
  import { formatDate, t, tc } from '$lib/i18n';
  import type { CommunityStore } from '$lib/stores/community.svelte';
  import Icon from '../Icon.svelte';
  import DialogFrame from './DialogFrame.svelte';
  import MarkButtons from './MarkButtons.svelte';

  let { prompt, store }: { prompt: CommunityPromptDto; store: CommunityStore } = $props();
</script>

<DialogFrame
  id="community-detail"
  title={prompt.title}
  width="48rem"
  onClose={() => store.closeDetail()}
>
  <div class="meta-list">
    <span>{prompt.authorName}</span>
    <time datetime={prompt.publishedAt}>{formatDate(prompt.publishedAt)}</time>
    <span>{prompt.license}</span>
    {#if prompt.category}<span>{prompt.category}</span>{/if}
    <span>{tc('ui.copies', prompt.copyCount)}</span>
  </div>
  {#if prompt.tags.length > 0}
    <div class="row">
      {#each prompt.tags as tag (tag)}
        <span class="tag-pill">{tag}</span>
      {/each}
    </div>
  {/if}
  <div class="row">
    <MarkButtons
      viewer={prompt.viewer}
      starCount={prompt.starCount}
      describedBy="community-detail-title"
      onToggle={(mark: CommunityMark) => store.toggleMark(prompt, mark)}
    />
  </div>

  <!-- Texto de otra persona: siempre como texto plano, nunca como HTML. -->
  <pre class="body">{prompt.body}</pre>

  <div class="row">
    <button
      type="button"
      class="btn btn-primary"
      disabled={store.busy}
      onclick={() => void store.importToLibrary(prompt.id)}
    >
      <Icon name="plus" size={16} />
      <span>{t('ui.community_import')}</span>
    </button>
    <button type="button" class="btn btn-secondary" onclick={() => void store.copyBody(prompt)}>
      <Icon name="copy" size={16} />
      <span>{t('ui.copy')}</span>
    </button>
    {#if prompt.viewer?.isAuthor}
      <button
        type="button"
        class="btn btn-danger-quiet"
        onclick={() => store.requestWithdraw(prompt)}
      >
        {t('ui.withdraw')}
      </button>
    {:else}
      <button type="button" class="btn btn-secondary" onclick={() => store.requestReport(prompt)}>
        <Icon name="flag" size={16} />
        <span>{t('ui.report')}</span>
      </button>
    {/if}
  </div>
</DialogFrame>

<style>
  .row {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
  }

  .meta-list {
    color: var(--color-text-muted);
  }

  .body {
    margin: 0;
    padding: var(--space-4);
    border: 1px solid var(--color-border);
    border-radius: var(--radius-md);
    background: var(--color-bg);
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    font-family: var(--font-mono);
    font-size: var(--text-sm);
    line-height: 1.6;
  }
</style>
