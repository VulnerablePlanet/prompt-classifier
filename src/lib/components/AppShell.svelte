<script lang="ts">
  import type { Snippet } from 'svelte';
  import { getLocale, LOCALES, setLocale, t, type Locale } from '$lib/i18n';
  import Icon from './Icon.svelte';

  type ScreenId = 'library' | 'editor' | 'community' | 'profile' | 'settings';

  let {
    activeScreen = 'library',
    inert = false,
    community = false,
    connected = false,
    onNavigate,
    onNewPrompt,
    children,
  }: {
    activeScreen?: ScreenId;
    /** Hay un diálogo modal abierto: nada del fondo recibe foco ni clics. */
    inert?: boolean;
    /** Muestra Comunidad y Perfil (solo en la build con ese modo). */
    community?: boolean;
    /** Con la comunidad conectada, "sin nube" dejaría de ser cierto. */
    connected?: boolean;
    onNavigate: (screen: ScreenId) => void;
    onNewPrompt: () => void;
    children: Snippet;
  } = $props();

  const ALL_NAV_ITEMS: readonly {
    id: ScreenId;
    labelKey: string;
    icon: 'library' | 'plus' | 'users' | 'user' | 'settings';
    community?: true;
  }[] = [
    { id: 'library', labelKey: 'ui.nav_library', icon: 'library' },
    { id: 'editor', labelKey: 'ui.nav_new', icon: 'plus' },
    { id: 'community', labelKey: 'ui.nav_community', icon: 'users', community: true },
    { id: 'profile', labelKey: 'ui.nav_profile', icon: 'user', community: true },
    { id: 'settings', labelKey: 'ui.nav_settings', icon: 'settings' },
  ];
  let navItems = $derived(ALL_NAV_ITEMS.filter((item) => community || !item.community));

  let main = $state<HTMLElement>();
</script>

<div class="shell" {inert}>
  <button type="button" class="btn btn-primary skip-link" onclick={() => main?.focus()}>
    {t('ui.skip_to_content')}
  </button>

  <header class="topbar">
    <div class="brand">
      <span class="brand-mark" aria-hidden="true">
        <Icon name="shield" size={22} />
      </span>
      <div class="brand-text">
        <h1>{t('ui.title')}</h1>
        <p>{t('ui.subtitle')}</p>
      </div>
    </div>

    <div class="topbar-actions">
      <span class="privacy-pill">
        <Icon name="lock" size={13} />
        <span>{t(connected ? 'ui.privacy_badge_connected' : 'ui.privacy_badge')}</span>
      </span>
      <div class="language">
        <label class="visually-hidden" for="app-language">{t('ui.language_label')}</label>
        <select
          id="app-language"
          class="control language-select"
          value={getLocale()}
          onchange={(event) => setLocale(event.currentTarget.value as Locale)}
        >
          {#each LOCALES as option (option.code)}
            <option value={option.code} lang={option.code}>{option.name}</option>
          {/each}
        </select>
      </div>
    </div>
  </header>

  <nav class="app-nav" class:dense={community} aria-label={t('ui.nav_label')}>
    <p class="eyebrow nav-heading">{t('ui.nav_label')}</p>
    <div class="nav-items" style:--nav-count={navItems.length}>
      {#each navItems as item (item.id)}
        <button
          type="button"
          class="nav-item"
          class:active={activeScreen === item.id}
          aria-current={activeScreen === item.id ? 'page' : undefined}
          onclick={() => onNavigate(item.id)}
        >
          <Icon name={item.icon} size={19} />
          <span>{t(item.labelKey)}</span>
        </button>
      {/each}
    </div>
    <div class="nav-foot">
      <span class="nav-foot-icon" aria-hidden="true"><Icon name="lock" size={16} /></span>
      <p>{t(connected ? 'ui.connected_mode_note' : 'ui.local_mode_note')}</p>
    </div>
  </nav>

  <main class="main-content" id="main-content" tabindex="-1" bind:this={main}>
    <div class="content-column">
      {@render children()}
    </div>
  </main>

  {#if activeScreen === 'library' || activeScreen === 'settings'}
    <!-- En el propio editor no lleva a ningún sitio y taparía el formulario. -->
    <button type="button" class="fab" aria-label={t('ui.nav_new_prompt')} onclick={onNewPrompt}>
      <Icon name="plus" size={24} />
    </button>
  {/if}
</div>

<style>
  .shell {
    display: grid;
    grid-template-columns: var(--sidebar-width) minmax(0, 1fr);
    grid-template-rows: var(--topbar-height) minmax(0, 1fr);
    min-height: 100dvh;
  }

  /* Visible solo al recibir el foco del teclado. */
  .skip-link {
    position: fixed;
    top: calc(var(--space-2) + var(--safe-top));
    left: calc(var(--space-3) + var(--safe-left));
    z-index: var(--z-overlay);
  }

  .skip-link:not(:focus) {
    transform: translateY(-200%);
  }

  .topbar {
    position: sticky;
    top: 0;
    z-index: var(--z-header);
    grid-column: 1 / -1;
    grid-row: 1;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
    padding: 0 var(--space-5);
    padding-left: calc(var(--space-5) + var(--safe-left));
    padding-right: calc(var(--space-5) + var(--safe-right));
    border-bottom: 1px solid var(--color-border);
    background: var(--color-surface);
  }

  .brand {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    min-width: 0;
  }

  .brand-mark {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex: none;
    width: 2.25rem;
    height: 2.25rem;
    border-radius: var(--radius-md);
    background: var(--color-accent);
    color: var(--color-on-accent);
  }

  .brand-text {
    min-width: 0;
  }

  h1 {
    margin: 0;
    font-size: var(--text-lg);
    font-weight: 700;
    letter-spacing: -0.015em;
  }

  .brand-text p {
    margin: 0;
    font-size: var(--text-xs);
    color: var(--color-text-muted);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .topbar-actions {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    flex: none;
  }

  .privacy-pill {
    display: inline-flex;
    align-items: center;
    gap: var(--space-1);
    padding: 0.25rem var(--space-2);
    border: 1px solid var(--color-border);
    border-radius: var(--radius-full);
    background: var(--color-surface-muted);
    color: var(--color-text-muted);
    font-size: var(--text-xs);
    font-weight: 600;
    white-space: nowrap;
  }

  .language-select {
    width: auto;
    min-height: var(--control-height-sm);
    padding: 0 var(--space-2);
    font-size: var(--text-sm);
  }

  /* ---- Navegación (barra lateral en escritorio) ------------------------- */

  .app-nav {
    position: sticky;
    top: var(--topbar-height);
    z-index: var(--z-sidebar);
    grid-column: 1;
    grid-row: 2;
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
    height: calc(100dvh - var(--topbar-height));
    padding: var(--space-5) var(--space-3);
    padding-left: calc(var(--space-3) + var(--safe-left));
    border-right: 1px solid var(--color-border);
    background: var(--color-bg);
  }

  .nav-heading {
    padding-inline: var(--space-3);
  }

  .nav-items {
    display: grid;
    gap: var(--space-1);
  }

  .nav-item {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    width: 100%;
    min-height: var(--control-height);
    padding: 0 var(--space-3);
    border: 1px solid transparent;
    border-radius: var(--radius-md);
    background: transparent;
    color: var(--color-text-muted);
    font-size: var(--text-sm);
    font-weight: 600;
    text-align: left;
    cursor: pointer;
    transition:
      background-color var(--duration-fast) var(--ease-standard),
      color var(--duration-fast) var(--ease-standard);
  }

  .nav-item:hover {
    background: var(--color-surface-muted);
    color: var(--color-text);
  }

  .nav-item.active {
    background: var(--color-accent-soft);
    color: var(--color-on-accent-soft);
  }

  .nav-foot {
    display: flex;
    align-items: flex-start;
    gap: var(--space-2);
    margin-top: auto;
    padding: var(--space-3);
    border-top: 1px solid var(--color-border);
    color: var(--color-text-muted);
    font-size: var(--text-xs);
  }

  .nav-foot p {
    margin: 0;
  }

  .nav-foot-icon {
    flex: none;
    margin-top: 0.1rem;
  }

  /* ---- Contenido -------------------------------------------------------- */

  .main-content:focus {
    outline: none;
  }

  .main-content {
    grid-column: 2;
    grid-row: 2;
    min-width: 0;
    padding: var(--space-6) var(--space-6) var(--space-8);
    padding-right: calc(var(--space-6) + var(--safe-right));
    padding-left: calc(var(--space-6) + var(--safe-left));
  }

  .content-column {
    width: min(100%, var(--content-width));
    margin-inline: auto;
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: var(--space-6);
  }

  .fab {
    display: none;
  }

  /* ---- Móvil y tablet: navegación inferior fija + FAB ------------------- */

  @media (max-width: 63.99rem) {
    .shell {
      display: block;
      min-height: 100dvh;
    }

    .topbar {
      height: calc(var(--topbar-height) + var(--safe-top));
      padding-top: var(--safe-top);
      padding-left: calc(var(--space-4) + var(--safe-left));
      padding-right: calc(var(--space-4) + var(--safe-right));
    }

    .brand-text p {
      display: none;
    }

    .privacy-pill {
      display: none;
    }

    .app-nav {
      position: fixed;
      inset-inline: 0;
      bottom: 0;
      top: auto;
      height: calc(var(--bottom-nav-height) + var(--safe-bottom));
      padding: 0 var(--space-2);
      padding-bottom: var(--safe-bottom);
      padding-left: calc(var(--space-2) + var(--safe-left));
      padding-right: calc(var(--space-2) + var(--safe-right));
      flex-direction: row;
      align-items: stretch;
      border-right: none;
      border-top: 1px solid var(--color-border);
      background: var(--color-surface);
      box-shadow: var(--shadow-bottom-nav);
      z-index: var(--z-bottom-nav);
    }

    .nav-heading,
    .nav-foot {
      display: none;
    }

    .nav-items {
      flex: 1;
      grid-template-columns: repeat(var(--nav-count), minmax(0, 1fr));
      align-items: center;
      gap: var(--space-1);
    }

    .nav-item {
      flex-direction: column;
      justify-content: center;
      gap: 0.15rem;
      min-height: 3rem;
      padding: 0 var(--space-1);
      border-radius: var(--radius-md);
      font-size: var(--text-xs);
      text-align: center;
    }

    /* Cinco destinos: a 320 px el ancho se reparte según la etiqueta. */
    .dense {
      padding-left: calc(var(--space-1) + var(--safe-left));
      padding-right: calc(var(--space-1) + var(--safe-right));
    }

    .dense .nav-items {
      grid-template-columns: repeat(var(--nav-count), auto);
      gap: 0;
    }

    .dense .nav-item {
      padding: 0;
    }

    .main-content {
      padding: var(--space-4) var(--space-4)
        calc(var(--bottom-nav-height) + var(--space-6) + var(--safe-bottom));
      padding-left: calc(var(--space-4) + var(--safe-left));
      padding-right: calc(var(--space-4) + var(--safe-right));
    }

    .content-column {
      gap: var(--space-5);
    }

    .fab {
      position: fixed;
      right: calc(var(--space-4) + var(--safe-right));
      bottom: calc(var(--bottom-nav-height) + var(--space-3) + var(--safe-bottom));
      z-index: var(--z-fab);
      display: inline-flex;
      align-items: center;
      justify-content: center;
      width: 3.25rem;
      height: 3.25rem;
      border: none;
      border-radius: var(--radius-full);
      background: var(--color-accent);
      color: var(--color-on-accent);
      box-shadow: var(--shadow-md);
      cursor: pointer;
    }

    .fab:hover {
      background: var(--color-accent-hover);
    }
  }
</style>
