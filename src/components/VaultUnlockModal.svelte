<script lang="ts">
  import { tr } from "../lib/i18n.svelte";
  import { store } from "../lib/stores.svelte";
  import { modalFocus } from "../lib/modalFocus";

  let secret = $state("");
  let showSecret = $state(false);
  let remember = $state(false);
  let busy = $state(false);
  let errorMsg = $state<string | null>(null);
  let inputEl = $state<HTMLInputElement | null>(null);

  const prompt = $derived(store.vaultUnlockPrompt);

  $effect(() => {
    if (prompt) {
      secret = "";
      showSecret = false;
      remember = false;
      errorMsg = null;
      busy = false;
      requestAnimationFrame(() => inputEl?.focus());
    }
  });

  function cancel(): void {
    if (busy) return;
    secret = "";
    errorMsg = null;
    store.resolveVaultUnlockPrompt(false);
  }

  async function submit(e: Event): Promise<void> {
    e.preventDefault();
    if (!prompt || !secret || busy) return;
    busy = true;
    errorMsg = null;
    const ok = prompt.profileId
      ? await store.unlockVaultProfileById(prompt.profileId, secret, remember)
      : await store.unlockVault(prompt.backendId, secret, remember);
    busy = false;
    if (ok) {
      secret = "";
      store.resolveVaultUnlockPrompt(true);
    } else {
      errorMsg = tr("Could not unlock vault. Check your master password and try again.");
      requestAnimationFrame(() => inputEl?.select());
    }
  }
</script>

{#if prompt}
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="vu-backdrop" {@attach modalFocus} onclick={cancel}>
    <div
      class="vu-modal"
      role="dialog"
      aria-modal="true"
      aria-labelledby="vu-title"
      tabindex="-1"
      onclick={(e) => e.stopPropagation()}
      onkeydown={(e) => {
        if (e.key === "Escape") {
          e.preventDefault();
          cancel();
        }
      }}
    >
      <form class="vu-form" onsubmit={submit}>
      <div class="vu-head">
        <h3 id="vu-title">{tr("Unlock \"{backendLabel}\"", { backendLabel: prompt.backendLabel })}</h3>
        <div class="vu-sub">
          <svg class="vu-lock" viewBox="0 0 16 16" width="13" height="13" fill="currentColor" aria-hidden="true">
            <path d="M5 7V5a3 3 0 1 1 6 0v2h1a1.5 1.5 0 0 1 1.5 1.5v5A1.5 1.5 0 0 1 12 15H4a1.5 1.5 0 0 1-1.5-1.5v-5A1.5 1.5 0 0 1 4 7h1Zm1.5 0h3V5a1.5 1.5 0 0 0-3 0v2Z" />
          </svg>
          <span>{tr("Required to {actionLabel}", { actionLabel: prompt.actionLabel })}</span>
        </div>
        {#if prompt.accountHint}
          <div class="vu-hint">{prompt.accountHint}</div>
        {/if}
      </div>

      <div class="vu-field">
        <input
          bind:this={inputEl}
          type={showSecret ? "text" : "password"}
          class="vu-input"
          placeholder={prompt.backendId === "onepassword"
            ? tr("Service account token…")
            : tr("Master password…")}
          bind:value={secret}
          autocomplete="current-password"
          required
        />
        <button
          type="button"
          class="vu-eye"
          title={showSecret ? tr("Hide password") : tr("Show password")}
          aria-label={showSecret ? tr("Hide password") : tr("Show password")}
          onclick={() => (showSecret = !showSecret)}
        >
          <i class={showSecret ? "fa-solid fa-eye-slash" : "fa-solid fa-eye"} aria-hidden="true"></i>
        </button>
      </div>

      {#if store.settings.policy.saving_passwords}
        <label class="vu-remember">
          <input type="checkbox" bind:checked={remember} disabled={busy} />
          <span>{tr("Remember in {keyringLabel}", { keyringLabel: prompt.keyringLabel })}</span>
        </label>
      {/if}

      {#if errorMsg}
        <div class="vu-err">{errorMsg}</div>
      {/if}

      {#if prompt.backendId === "bitwarden"}
        <div class="vu-signin">
          {tr("Not signed in on this computer yet, or signed out?")}
          <button
            type="button"
            class="vu-link"
            disabled={busy}
            onclick={() => void store.signInToBitwarden(prompt.profileId)}
          >{tr("Sign in, also with a 2FA code")}</button>
        </div>
      {/if}

      <div class="vu-actions">
        <button type="button" class="vu-btn secondary" disabled={busy} onclick={cancel}>
          {tr("Cancel")}
        </button>
        <button type="submit" class="vu-btn primary" disabled={busy || !secret}>
          {busy ? tr("Unlocking…") : tr("Unlock & Continue")}
        </button>
      </div>
      </form>
    </div>
  </div>
{/if}

<style>
  .vu-signin {
    font-size: 12px;
    color: var(--text-muted);
  }

  .vu-link {
    padding: 0;
    border: none;
    background: none;
    font: inherit;
    color: var(--accent-blue);
    text-decoration: underline;
    cursor: pointer;
  }

  .vu-backdrop {
    position: fixed;
    inset: 0;
    z-index: 210;
    background: rgba(0, 0, 0, 0.65);
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 20px;
  }

  .vu-modal {
    width: 100%;
    max-width: 460px;
    border-radius: 14px;
    background:
      radial-gradient(ellipse at top, color-mix(in srgb, var(--accent-blue) 12%, transparent) 0%, transparent 62%),
      var(--bg-surface);
    border: 1px solid var(--border-strong);
    box-shadow:
      0 26px 64px rgba(0, 0, 0, 0.45),
      0 4px 16px rgba(0, 0, 0, 0.25);
    padding: 22px 24px 20px;
  }

  .vu-form {
    display: flex;
    flex-direction: column;
    gap: 14px;
  }

  .vu-head {
    display: flex;
    flex-direction: column;
    gap: 5px;
  }

  .vu-head h3 {
    margin: 0;
    font-size: 16px;
    font-weight: 600;
    color: var(--text-primary);
  }

  .vu-sub {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: 12.5px;
    color: var(--text-secondary);
  }

  .vu-lock {
    color: var(--text-secondary);
    flex-shrink: 0;
  }

  .vu-hint {
    font-family: var(--font-mono);
    font-size: 11px;
    color: var(--text-muted);
    margin-top: 2px;
  }

  .vu-field {
    display: flex;
    align-items: center;
    gap: 6px;
    height: 38px;
    padding: 0 6px 0 12px;
    border-radius: 8px;
    background: var(--bg-app);
    border: 1px solid var(--border-strong);
  }

  .vu-field:focus-within {
    border-color: var(--accent-blue);
  }

  .vu-input {
    flex: 1;
    min-width: 0;
    background: transparent;
    border: none;
    outline: none;
    color: var(--text-primary);
    font-size: 13px;
  }

  .vu-eye {
    width: 28px;
    height: 28px;
    border-radius: 6px;
    color: var(--text-muted);
    display: inline-flex;
    align-items: center;
    justify-content: center;
  }

  .vu-eye:hover {
    color: var(--text-primary);
    background: var(--bg-hover);
  }

  .vu-remember {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    font-size: 12.5px;
    color: var(--text-secondary);
    cursor: pointer;
    user-select: none;
    width: fit-content;
  }

  .vu-remember input[type="checkbox"] {
    width: 14px;
    height: 14px;
    margin: 0;
    accent-color: var(--accent-blue);
    cursor: pointer;
  }

  .vu-err {
    padding: 8px 10px;
    border-radius: 7px;
    background: color-mix(in srgb, var(--status-red) 14%, transparent);
    border: 1px solid color-mix(in srgb, var(--status-red) 40%, transparent);
    color: var(--status-red);
    font-size: 12px;
  }

  .vu-actions {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: 10px;
    margin-top: 2px;
  }

  .vu-btn {
    height: 34px;
    padding: 0 16px;
    border-radius: 8px;
    font-size: 13px;
    font-weight: 600;
    border: 1px solid transparent;
  }

  .vu-btn:disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }

  .vu-btn.secondary {
    background: var(--bg-elevated);
    border-color: var(--border-strong);
    color: var(--text-primary);
  }

  .vu-btn.secondary:hover:not(:disabled) {
    background: var(--bg-hover);
  }

  .vu-btn.primary {
    background: var(--accent-blue);
    border-color: var(--accent-blue);
    color: #ffffff;
  }

  .vu-btn.primary:hover:not(:disabled) {
    background: var(--accent-blue-hover);
  }
</style>
