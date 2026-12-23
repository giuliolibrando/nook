<script lang="ts">
  import { store } from "../lib/stores.svelte";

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
      errorMsg = "Could not unlock vault. Check your master password and try again.";
      requestAnimationFrame(() => inputEl?.select());
    }
  }
</script>

{#if prompt}
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="vu-backdrop" onclick={cancel}>
    <div
      class="vu-modal"
      role="dialog"
      aria-modal="true"
      aria-labelledby="vu-title"
      tabindex="-1"
      onclick={(e) => e.stopPropagation()}
      onkeydown={(e) => {
        if (e.key === "Escape") cancel();
      }}
    >
      <form class="vu-form" onsubmit={submit}>
      <div class="vu-head">
        <h3 id="vu-title">Unlock "{prompt.backendLabel}"</h3>
        <div class="vu-sub">
          <svg class="vu-lock" viewBox="0 0 16 16" width="13" height="13" fill="currentColor" aria-hidden="true">
            <path d="M5 7V5a3 3 0 1 1 6 0v2h1a1.5 1.5 0 0 1 1.5 1.5v5A1.5 1.5 0 0 1 12 15H4a1.5 1.5 0 0 1-1.5-1.5v-5A1.5 1.5 0 0 1 4 7h1Zm1.5 0h3V5a1.5 1.5 0 0 0-3 0v2Z" />
          </svg>
          <span>Required to {prompt.actionLabel}</span>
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
            ? "Service account token…"
            : "Master password…"}
          bind:value={secret}
          autocomplete="current-password"
          required
        />
        <button
          type="button"
          class="vu-eye"
          title={showSecret ? "Hide password" : "Show password"}
          aria-label={showSecret ? "Hide password" : "Show password"}
          onclick={() => (showSecret = !showSecret)}
        >
          <i class={showSecret ? "fa-solid fa-eye-slash" : "fa-solid fa-eye"} aria-hidden="true"></i>
        </button>
      </div>

      <label class="vu-remember">
        <input type="checkbox" bind:checked={remember} disabled={busy} />
        <span>Remember in {prompt.keyringLabel}</span>
      </label>

      {#if errorMsg}
        <div class="vu-err">{errorMsg}</div>
      {/if}

      <div class="vu-actions">
        <button type="button" class="vu-btn secondary" disabled={busy} onclick={cancel}>
          Cancel
        </button>
        <button type="submit" class="vu-btn primary" disabled={busy || !secret}>
          {busy ? "Unlocking…" : "Unlock & Continue"}
        </button>
      </div>
      </form>
    </div>
  </div>
{/if}

<style>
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
      radial-gradient(ellipse at top, rgba(47, 109, 246, 0.14) 0%, rgba(22, 23, 28, 0) 62%),
      #16171c;
    border: 1px solid rgba(255, 255, 255, 0.12);
    box-shadow:
      0 26px 64px rgba(0, 0, 0, 0.7),
      0 4px 16px rgba(0, 0, 0, 0.45);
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
    color: #f4f4f6;
  }

  .vu-sub {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: 12.5px;
    color: #9ca3af;
  }

  .vu-lock {
    color: #9ca3af;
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
    background: #121317;
    border: 1px solid rgba(255, 255, 255, 0.14);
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
    color: #f4f4f6;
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
    background: rgba(255, 255, 255, 0.06);
  }

  .vu-remember {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    font-size: 12.5px;
    color: rgba(255, 255, 255, 0.72);
    cursor: pointer;
    user-select: none;
    width: fit-content;
  }

  .vu-remember input[type="checkbox"] {
    width: 14px;
    height: 14px;
    margin: 0;
    accent-color: #2f6df6;
    cursor: pointer;
  }

  .vu-err {
    padding: 8px 10px;
    border-radius: 7px;
    background: rgba(239, 68, 68, 0.14);
    border: 1px solid rgba(239, 68, 68, 0.35);
    color: #fca5a5;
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
    background: #23252d;
    border-color: rgba(255, 255, 255, 0.12);
    color: #e4e4e7;
  }

  .vu-btn.secondary:hover:not(:disabled) {
    background: #2c2f3a;
  }

  .vu-btn.primary {
    background: #2f6df6;
    border-color: #2f6df6;
    color: #ffffff;
  }

  .vu-btn.primary:hover:not(:disabled) {
    background: #3b78ff;
  }
</style>
