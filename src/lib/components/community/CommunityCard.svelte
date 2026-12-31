<script lang="ts">
  import type { CommunityMark, CommunityPromptSummaryDto } from '$lib/api/community';
  import { formatDate, t, tc } from '$lib/i18n';
  import MarkButtons from './MarkButtons.svelte';

  let {
    prompt,
    status = 'published',
    onOpen,
    onToggleMark,
    onWithdraw,
  }: {
    prompt: CommunityPromptSummaryDto;
    /** Solo en las publicaciones propias puede no ser `published`. */
    status?: string;
    onOpen: (id: string) => void;
    onToggleMark: (prompt: CommunityPromptSummaryDto, mark: CommunityMark) => void;
    onWithdraw?: (prompt: CommunityPromptSummaryDto) => void;
  } = $props();

  let titleId = $derived(`community-title-${prompt.id}`);
  let visible = $derived(status === 'published');
</script>

<article class="card">
  <div class="card-head">
    <h3 id={titleId}>{prompt.title}</h3>
    {#if !visible}
      <span class="badge">{t(`ui.community_status_${status}`)}</span>
    {/if}
  </div>
  <p class="excerpt">{prompt.excerpt}</p>
  {#if prompt.tags.length > 0}
    <div class="tags">
      {#each prompt.tags as tag (tag)}
        <span class="tag-pill">{tag}</span>
      {/each}
    </div>
  {/if}
  <div class="meta-list">
    <span>{prompt.authorName}</span>
    <time datetime={prompt.publishedAt}>{formatDate(prompt.publishedAt)}</time>
    <span>{prompt.license}</span>
    <span>{tc('ui.copies', prompt.copyCount)}</span>
  </div>
  <div class="card-actions">
    {#if visible}
      <MarkButtons
        viewer={prompt.viewer}
        starCount={prompt.starCount}
        describedBy={titleId}
        onToggle={(mark: CommunityMark) => onToggleMark(prompt, mark)}
      />
      <button
        type="button"
        class="btn btn-primary btn-sm"
        aria-describedby={titleId}
        onclick={() => onOpen(prompt.id)}
      >
        {t('ui.open_detail')}
      </button>
    {/if}
    {#if onWithdraw}
      <button
        type="button"
        class="btn btn-danger-quiet btn-sm"
        aria-describedby={titleId}
        onclick={() => onWithdraw(prompt)}
      >
        {t('ui.withdraw')}
      </button>
    {/if}
  </div>
</article>

<style>
  .card {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: var(--space-2);
    padding: var(--space-4);
    border: 1px solid var(--color-border);
    border-radius: var(--radius-md);
    background: var(--color-surface);
  }

  .card-head {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
  }

  h3 {
    margin: 0;
    min-width: 0;
    font-size: var(--text-base);
    font-weight: 650;
    overflow-wrap: anywhere;
  }

  .excerpt {
    margin: 0;
    color: var(--color-text-muted);
    font-size: var(--text-sm);
    line-height: 1.55;
    overflow-wrap: anywhere;
  }

  .tags,
  .card-actions {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-2);
  }

  .meta-list {
    color: var(--color-text-subtle);
  }
</style>
