<script lang="ts">
  import { tick, untrack } from 'svelte';
  import { communityApi, type AppError } from '$lib/api/community';
  import { t } from '$lib/i18n';
  import type { AccountMode, CommunityStore } from '$lib/stores/community.svelte';
  import DialogFrame from './DialogFrame.svelte';

  /**
   * Entrar, crear cuenta, verificar el correo y recuperar la contraseña. Tras
   * verificar o restablecer se entra solo: la contraseña ya está escrita.
   */
  let { store, initialMode }: { store: CommunityStore; initialMode: AccountMode } = $props();

  let mode = $state<AccountMode>(untrack(() => initialMode));
  let email = $state('');
  let password = $state('');
  let token = $state('');
  let error = $state<AppError | null>(null);
  let notice = $state<string | null>(null);
  let sending = $state(false);
  let form = $state<HTMLFormElement>();

  let asksEmail = $derived(mode !== 'verify');
  let asksToken = $derived(mode === 'verify' || mode === 'reset');
  let asksPassword = $derived(mode === 'login' || mode === 'register' || mode === 'reset');
  let newPassword = $derived(mode === 'register' || mode === 'reset');
  let fieldError = $derived(
    error?.field === 'email' || error?.field === 'password' || error?.field === 'token'
      ? error.field
      : null,
  );

  async function go(next: AccountMode, message: string | null = null): Promise<void> {
    mode = next;
    notice = message;
    error = null;
    token = '';
    await tick();
    form?.querySelector('input')?.focus();
  }

  async function fail(next: AppError): Promise<void> {
    error = next;
    await tick();
    form?.querySelector<HTMLElement>('[aria-invalid="true"]')?.focus();
  }

  async function signIn(): Promise<void> {
    const failure = await store.login(email, password);
    if (failure?.code === 'auth.email_not_verified') await go('verify', 'ui.account_verify_needed');
    else if (failure) await fail(failure);
  }

  async function run(): Promise<void> {
    if (mode === 'login') {
      await signIn();
      return;
    }
    if (mode === 'register') {
      const res = await communityApi.account.register({ email, password });
      if (res.ok) await go('verify', 'ui.account_code_sent');
      else await fail(res.error);
      return;
    }
    if (mode === 'forgot') {
      const res = await communityApi.account.forgotPassword(email);
      if (res.ok) await go('reset', 'ui.account_reset_sent');
      else await fail(res.error);
      return;
    }
    const code = token.trim();
    const res =
      mode === 'verify'
        ? await communityApi.account.verifyEmail(code)
        : await communityApi.account.resetPassword({ token: code, password });
    if (!res.ok) await fail(res.error);
    else if (email && password) await signIn();
    else await go('login', 'ui.account_verified');
  }

  async function submit(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    if (sending) return;
    sending = true;
    error = null;
    await run();
    sending = false;
  }
</script>

<DialogFrame
  id="account"
  title={t(`ui.account_${mode}`)}
  width="26rem"
  initialFocus="input"
  onClose={() => store.closeDialog()}
>
  <form novalidate bind:this={form} onsubmit={(event) => void submit(event)}>
    <p class="field-hint" role="status">{notice ? t(notice) : ''}</p>
    {#if error && !fieldError}
      <p class="field-error" role="alert">{t(error.code)}</p>
    {/if}

    {#if asksEmail}
      <div class="field">
        <label class="field-label" for="account-email">{t('ui.account_email')}</label>
        <input
          id="account-email"
          class="control"
          type="email"
          autocomplete="username"
          aria-required="true"
          aria-invalid={fieldError === 'email'}
          aria-describedby={fieldError === 'email' ? 'account-email-error' : undefined}
          bind:value={email}
        />
        {#if error && fieldError === 'email'}
          <p id="account-email-error" class="field-error">{t(error.code)}</p>
        {/if}
      </div>
    {/if}

    {#if asksToken}
      <div class="field">
        <label class="field-label" for="account-token">{t('ui.account_token')}</label>
        <input
          id="account-token"
          class="control mono"
          type="text"
          autocomplete="one-time-code"
          autocapitalize="none"
          spellcheck="false"
          aria-required="true"
          aria-invalid={fieldError === 'token'}
          aria-describedby={fieldError === 'token' ? 'account-token-error' : undefined}
          bind:value={token}
        />
        {#if error && fieldError === 'token'}
          <p id="account-token-error" class="field-error">{t(error.code)}</p>
        {/if}
      </div>
    {/if}

    {#if asksPassword}
      <div class="field">
        <label class="field-label" for="account-password">
          {newPassword ? t('ui.account_password_new') : t('ui.account_password')}
        </label>
        <input
          id="account-password"
          class="control"
          type="password"
          autocomplete={newPassword ? 'new-password' : 'current-password'}
          aria-required="true"
          aria-invalid={fieldError === 'password'}
          aria-describedby={[
            fieldError === 'password' ? 'account-password-error' : '',
            newPassword ? 'account-password-hint' : '',
          ]
            .filter(Boolean)
            .join(' ') || undefined}
          bind:value={password}
        />
        {#if error && fieldError === 'password'}
          <p id="account-password-error" class="field-error">{t(error.code)}</p>
        {/if}
        {#if newPassword}
          <p id="account-password-hint" class="field-hint">{t('ui.account_password_hint')}</p>
        {/if}
      </div>
    {/if}

    <button type="submit" class="btn btn-primary" disabled={sending} aria-busy={sending}>
      {sending ? t('ui.sending') : t(`ui.account_${mode}_submit`)}
    </button>
  </form>

  <div class="actions">
    {#if mode === 'login'}
      <button type="button" class="link-btn" onclick={() => void go('register')}>
        {t('ui.account_register')}
      </button>
      <button type="button" class="link-btn" onclick={() => void go('forgot')}>
        {t('ui.account_forgot')}
      </button>
    {:else}
      <button type="button" class="link-btn" onclick={() => void go('login')}>
        {t('ui.account_have_account')}
      </button>
      {#if mode === 'verify'}
        <button
          type="button"
          class="link-btn"
          onclick={() => void go('forgot', 'ui.account_no_code_hint')}
        >
          {t('ui.account_no_code')}
        </button>
      {/if}
    {/if}
  </div>
</DialogFrame>

<style>
  form {
    display: grid;
    gap: var(--space-4);
  }

  [role='status']:empty {
    display: none;
  }
</style>
