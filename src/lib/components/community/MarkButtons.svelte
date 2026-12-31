<script lang="ts">
  import type { CommunityMark, CommunityViewerDto } from '$lib/api/community';
  import { t } from '$lib/i18n';
  import Icon from '../Icon.svelte';

  /** Guardar (privado) y estrella (contador público): acciones independientes. */
  let {
    viewer,
    starCount,
    describedBy,
    onToggle,
  }: {
    viewer: CommunityViewerDto | null;
    starCount: string;
    describedBy: string;
    onToggle: (mark: CommunityMark) => void;
  } = $props();

  let starred = $derived(viewer?.starred ?? false);
  let saved = $derived(viewer?.saved ?? false);
</script>

<button
  type="button"
  class="chip"
  aria-pressed={starred}
  aria-describedby={describedBy}
  onclick={() => onToggle('star')}
>
  <Icon name="star" size={15} filled={starred} />
  <span><span class="visually-hidden">{t('ui.star')}: </span>{starCount}</span>
</button>
<button
  type="button"
  class="chip"
  aria-pressed={saved}
  aria-describedby={describedBy}
  onclick={() => onToggle('save')}
>
  <Icon name="bookmark" size={15} filled={saved} />
  <span>{t('ui.save_mark')}</span>
</button>
