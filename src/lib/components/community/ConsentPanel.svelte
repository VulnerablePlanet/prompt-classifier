<script lang="ts">
  import { t } from '$lib/i18n';
  import { setCommunityConsent } from '$lib/stores/community-consent.svelte';
</script>

<!-- Hasta aceptar, la app no abre ninguna conexión de comunidad (ADR-044). -->
<div class="consent">
  <p>{t('ui.consent_body')}</p>
  <ul>
    <li>{t('ui.consent_stays')}</li>
    <li>{t('ui.consent_leaves')}</li>
    <li>{t('ui.consent_revoke')}</li>
  </ul>
  <div class="actions">
    <button type="button" class="btn btn-primary" onclick={() => setCommunityConsent(true)}>
      {t('ui.consent_connect')}
    </button>
  </div>
</div>

<style>
  .consent {
    display: grid;
    gap: var(--space-3);
    max-width: 40rem;
  }

  p,
  ul {
    margin: 0;
  }

  ul {
    display: grid;
    gap: var(--space-1);
    padding-inline-start: 1.25rem;
    color: var(--color-text-muted);
    font-size: var(--text-sm);
  }
</style>
