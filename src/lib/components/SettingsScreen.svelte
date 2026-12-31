<script lang="ts">
  import { api } from '$lib/api/client';
  import type { VaultExportDto } from '$lib/api/bindings';
  import type { createUpdateStore } from '$lib/stores/update.svelte';
  import { formatDate, t } from '$lib/i18n';
  import { COMMUNITY_BUILD } from '$lib/config/features';
  import { hasCommunityConsent, setCommunityConsent } from '$lib/stores/community-consent.svelte';
  import {
    getThemePreference,
    setThemePreference,
    THEME_PREFERENCES,
    type ThemePreference,
  } from '$lib/stores/theme.svelte';
  import Icon from './Icon.svelte';

  let {
    updates,
    onToast,
    onDataChanged,
    onCommunityDisconnect,
  }: {
    updates: ReturnType<typeof createUpdateStore>;
    onToast: (payload: {
      kind: 'ok' | 'error';
      key: string;
      params?: Record<string, string | number>;
    }) => void;
    onDataChanged: () => Promise<void>;
    /** Cierra la sesión de Comunidad al retirar el consentimiento. */
    onCommunityDisconnect?: () => void;
  } = $props();

  let pasteBackupJson = $state('');
  let vaultBusy = $state(false);

  function formatBytes(bytes: number): string {
    let value = bytes;
    let unit = 'B';
    for (const next of ['KB', 'MB', 'GB']) {
      if (value < 1024) break;
      value /= 1024;
      unit = next;
    }
    const digits = unit === 'B' || value >= 100 ? 0 : 1;
    return `${value.toFixed(digits)} ${unit}`;
  }

  function downloadStatusText(): string {
    const { percent, downloaded } = updates.progress;
    if (percent !== null) {
      return t('ui.updates_downloading_percent', { percent });
    }
    return t('ui.updates_downloading_bytes', { downloaded: formatBytes(downloaded) });
  }

  async function exportVault(mode: 'download' | 'copy'): Promise<void> {
    vaultBusy = true;
    const res = await api.vault.export();
    vaultBusy = false;
    if (!res.ok) {
      onToast({ kind: 'error', key: res.error.code });
      return;
    }
    const json = JSON.stringify(res.value, null, 2);
    if (mode === 'copy') {
      try {
        await navigator.clipboard.writeText(json);
        onToast({ kind: 'ok', key: 'ui.export_copied' });
      } catch {
        onToast({ kind: 'error', key: 'ui.copy_failed' });
      }
      return;
    }

    const blob = new Blob([json], { type: 'application/json' });
    const url = URL.createObjectURL(blob);
    const link = document.createElement('a');
    link.href = url;
    link.download = `promptvault-backup-${new Date().toISOString().slice(0, 10)}.json`;
    link.click();
    URL.revokeObjectURL(url);
    onToast({ kind: 'ok', key: 'ui.export_ready' });
  }

  async function importFromText(raw: string): Promise<boolean> {
    let parsed: VaultExportDto;
    try {
      parsed = JSON.parse(raw) as VaultExportDto;
    } catch {
      onToast({ kind: 'error', key: 'ui.import_invalid_json' });
      return false;
    }

    vaultBusy = true;
    const res = await api.vault.import(parsed);
    vaultBusy = false;
    if (!res.ok) {
      onToast({ kind: 'error', key: res.error.code });
      return false;
    }
    onToast({
      kind: 'ok',
      key: 'ui.import_summary',
      params: {
        imported: res.value.promptsImported,
        skipped: res.value.promptsSkipped,
        categories: res.value.categoriesCreated,
      },
    });
    await onDataChanged();
    return true;
  }

  async function onImportFile(event: Event): Promise<void> {
    const input = event.currentTarget as HTMLInputElement;
    const file = input.files?.[0];
    if (!file) return;
    const textContent = await file.text();
    await importFromText(textContent);
    input.value = '';
  }

  async function onImportPaste(): Promise<void> {
    if (!pasteBackupJson.trim()) return;
    if (await importFromText(pasteBackupJson)) {
      pasteBackupJson = '';
    }
  }
</script>

<section id="ajustes" class="settings-screen" aria-labelledby="settings-heading">
  <header class="section-head">
    <div>
      <p class="eyebrow">{t('ui.nav_settings')}</p>
      <h2 id="settings-heading" tabindex="-1">{t('ui.settings_heading')}</h2>
    </div>
  </header>

  <section class="panel appearance-panel" aria-labelledby="appearance-heading">
    <header class="panel-head">
      <h3 id="appearance-heading">{t('ui.appearance_heading')}</h3>
    </header>
    <div class="field theme-field">
      <label class="field-label" for="app-theme">{t('ui.theme_label')}</label>
      <select
        id="app-theme"
        class="control"
        aria-describedby="app-theme-hint"
        value={getThemePreference()}
        onchange={(event) => setThemePreference(event.currentTarget.value as ThemePreference)}
      >
        {#each THEME_PREFERENCES as option (option)}
          <option value={option}>{t(`ui.theme_${option}`)}</option>
        {/each}
      </select>
      <p id="app-theme-hint" class="field-hint">{t('ui.theme_hint')}</p>
    </div>
  </section>

  <section class="panel vault-panel" aria-labelledby="vault-heading">
    <header class="panel-head">
      <h3 id="vault-heading">{t('ui.vault_heading')}</h3>
      <span class="badge">
        <Icon name="lock" size={13} />
        <span>{t('ui.local_mode_note')}</span>
      </span>
    </header>
    <p class="field-hint">{t('ui.vault_description')}</p>
    <div class="actions">
      <button
        type="button"
        class="btn btn-secondary"
        disabled={vaultBusy}
        onclick={() => void exportVault('download')}
      >
        {t('ui.export_json')}
      </button>
      <button
        type="button"
        class="btn btn-secondary"
        disabled={vaultBusy}
        onclick={() => void exportVault('copy')}
      >
        {t('ui.copy_json')}
      </button>
    </div>
    <div class="field-row">
      <div class="field">
        <label class="field-label" for="vault-import-file">{t('ui.import_file_label')}</label>
        <input
          id="vault-import-file"
          class="control"
          type="file"
          accept="application/json,.json"
          disabled={vaultBusy}
          onchange={(event) => void onImportFile(event)}
        />
      </div>
      <div class="field">
        <label class="field-label" for="vault-import-paste">{t('ui.import_paste_label')}</label>
        <div class="paste-row">
          <input id="vault-import-paste" class="control" type="text" bind:value={pasteBackupJson} />
          <button
            type="button"
            class="btn btn-secondary"
            disabled={vaultBusy || !pasteBackupJson.trim()}
            onclick={() => void onImportPaste()}
          >
            {t('ui.import_paste_btn')}
          </button>
        </div>
      </div>
    </div>
  </section>

  <section class="panel updates-panel" aria-labelledby="updates-heading">
    <header class="panel-head">
      <h3 id="updates-heading" tabindex="-1">{t('ui.updates_heading')}</h3>
    </header>
    {#if updates.supported}
      <p class="field-hint">{t('ui.updates_description')}</p>
      <label class="checkbox-row">
        <input
          type="checkbox"
          checked={updates.autoCheck}
          onchange={(event) => updates.setAutoCheck(event.currentTarget.checked)}
        />
        <span>{t('ui.updates_auto_label')}</span>
      </label>
      <div class="actions">
        <button
          type="button"
          class="btn btn-secondary"
          aria-busy={updates.phase === 'checking'}
          disabled={updates.phase === 'checking' ||
            updates.phase === 'downloading' ||
            updates.phase === 'installing'}
          onclick={() => void updates.checkNow()}
        >
          {t('ui.updates_check_btn')}
        </button>
      </div>

      <div class="update-status" aria-live="polite">
        {#if updates.phase === 'idle'}
          <p class="field-hint">{t('ui.updates_idle')}</p>
        {:else if updates.phase === 'checking'}
          <p>{t('ui.updates_checking')}</p>
        {:else if updates.phase === 'up-to-date'}
          <p>{t('ui.updates_up_to_date')}</p>
        {:else if updates.phase === 'error' && !updates.notice}
          <p class="field-error">{t(updates.errorKey ?? 'unexpected')}</p>
        {/if}

        {#if updates.notice}
          <div class="update-card">
            <p class="update-version">
              {t('ui.updates_available', {
                version: updates.notice.version,
                currentVersion: updates.notice.currentVersion,
              })}
            </p>
            {#if updates.notice.date}
              <p class="field-hint">
                {t('ui.updates_released', { date: formatDate(updates.notice.date) })}
              </p>
            {/if}
            {#if updates.notice.body}
              <p class="update-notes">{updates.notice.body}</p>
            {/if}

            {#if updates.phase === 'downloading'}
              <p>{downloadStatusText()}</p>
              <div
                class="progress"
                role="progressbar"
                aria-label={t('ui.updates_progress_label')}
                aria-valuemin="0"
                aria-valuemax="100"
                aria-valuenow={updates.progress.percent ?? undefined}
                aria-valuetext={downloadStatusText()}
              >
                <div
                  class="progress-bar"
                  class:indeterminate={updates.progress.percent === null}
                  style={updates.progress.percent !== null
                    ? `width: ${updates.progress.percent}%`
                    : undefined}
                ></div>
              </div>
            {:else if updates.phase === 'installing'}
              <p>{t('ui.updates_installing')}</p>
            {:else if updates.phase === 'available'}
              <div class="actions">
                <button
                  type="button"
                  class="btn btn-primary"
                  onclick={() => void updates.install()}
                >
                  {t('ui.updates_install_btn')}
                </button>
              </div>
            {:else if updates.phase === 'error'}
              <p class="field-error">{t(updates.errorKey ?? 'unexpected')}</p>
              <div class="actions">
                <button
                  type="button"
                  class="btn btn-primary"
                  onclick={() => void updates.install()}
                >
                  {t('ui.updates_install_btn')}
                </button>
              </div>
            {:else if updates.phase === 'restart'}
              <p>{t('ui.updates_restart', { version: updates.notice.version })}</p>
              {#if updates.errorKey}
                <p class="field-error">{t(updates.errorKey)}</p>
              {/if}
              <div class="actions">
                <button
                  type="button"
                  class="btn btn-primary"
                  onclick={() => void updates.restart()}
                >
                  {t('ui.updates_restart_btn')}
                </button>
              </div>
            {/if}
          </div>
        {/if}
      </div>
    {:else}
      <p class="field-hint">{t('ui.updates_mobile_unavailable')}</p>
      <div class="actions">
        <button type="button" class="btn btn-secondary" onclick={() => void updates.openReleases()}>
          {t('ui.updates_open_releases')}
        </button>
      </div>
    {/if}
  </section>

  <section class="panel community-panel" aria-labelledby="community-heading">
    <header class="panel-head">
      <h3 id="community-heading">{t('ui.community_heading')}</h3>
      {#if !COMMUNITY_BUILD}
        <span class="badge">{t('ui.coming_soon')}</span>
      {/if}
    </header>
    {#if COMMUNITY_BUILD}
      <label class="checkbox-row">
        <input
          type="checkbox"
          aria-describedby="community-consent-hint"
          checked={hasCommunityConsent()}
          onchange={(event) => {
            const granted = event.currentTarget.checked;
            setCommunityConsent(granted);
            if (!granted) onCommunityDisconnect?.();
          }}
        />
        <span>{t('ui.consent_toggle')}</span>
      </label>
      <p id="community-consent-hint" class="field-hint">{t('ui.consent_toggle_hint')}</p>
    {:else}
      <p class="field-hint">{t('ui.community_coming_soon')}</p>
    {/if}
  </section>
</section>

<style>
  .settings-screen {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: var(--space-5);
  }

  .appearance-panel,
  .vault-panel,
  .updates-panel,
  .community-panel {
    display: grid;
    gap: var(--space-3);
  }

  .panel-head {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
  }

  /* Una insignia larga se parte en vez de salirse del panel a 320 px. */
  .panel-head .badge {
    border-radius: var(--radius-lg);
    white-space: normal;
  }

  .panel-head h3 {
    margin: 0;
    font-size: var(--text-lg);
  }

  .theme-field .control {
    max-width: 20rem;
  }

  .paste-row {
    display: flex;
    gap: var(--space-2);
  }

  @media (max-width: 39.99rem) {
    .paste-row {
      flex-direction: column;
    }
  }

  .update-status {
    display: grid;
    gap: var(--space-3);
  }

  .update-status p {
    margin: 0;
  }

  .update-card {
    display: grid;
    gap: var(--space-2);
    padding: var(--space-3);
    border: 1px solid var(--color-border);
    border-radius: var(--radius-md);
    background: var(--color-surface-muted);
  }

  .update-version {
    font-weight: 600;
  }

  .update-notes {
    max-height: 12rem;
    overflow: auto;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    font-size: var(--text-sm);
    color: var(--color-text-muted);
  }

  .progress {
    height: 0.5rem;
    overflow: hidden;
    border-radius: var(--radius-sm);
    background: var(--color-border);
  }

  .progress-bar {
    height: 100%;
    border-radius: inherit;
    background: var(--color-accent);
    transition: width var(--duration-base) var(--ease-standard);
  }

  .progress-bar.indeterminate {
    width: 35%;
    animation: progress-indeterminate 1.2s ease-in-out infinite;
  }

  @keyframes progress-indeterminate {
    from {
      transform: translateX(-100%);
    }
    to {
      transform: translateX(300%);
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .progress-bar {
      transition: none;
    }

    .progress-bar.indeterminate {
      width: 100%;
      animation: none;
      opacity: 0.5;
    }
  }
</style>
