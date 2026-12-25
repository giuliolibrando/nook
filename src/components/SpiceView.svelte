<script lang="ts">
  import { onDestroy, onMount } from "svelte";
  import { checkConnectionSecret, closeDesktopSession, startSpiceSession } from "../lib/api";
  import { tr, trBackend } from "../lib/i18n.svelte";
  import { store } from "../lib/stores.svelte";
  import type { AppTab } from "../lib/types";

  let { tab, visible }: { tab: AppTab; visible: boolean } = $props();

  /** `open` means that the viewer runs: only its own window knows whether the login worked. */
  type Phase = "auth" | "opening" | "open" | "ended";

  const cfg = $derived(tab.desktopConfig);

  let phase = $state<Phase>("auth");
  let sessionId = $state<string | null>(null);
  let errorMessage = $state<string | null>(null);
  let closing = $state(false);
  let password = $state("");
  let savePassword = $state(false);
  let hasSavedPassword = $state(false);
  let passwordEl = $state<HTMLInputElement | null>(null);

  let destroyed = false;
  /** Grows with every session and its end: what an older one still reports is ignored. */
  let attempt = 0;

  function end(error: string | null): void {
    attempt += 1;
    sessionId = null;
    closing = false;
    errorMessage = error;
    phase = "ended";
    store.updateTabState(tab.id, { sessionId: undefined, status: "exited" });
    void store.loadHistory();
  }

  async function open(): Promise<void> {
    if (!cfg || destroyed || phase === "opening" || phase === "open") return;
    attempt += 1;
    const mine = attempt;
    errorMessage = null;
    phase = "opening";
    store.updateTabState(tab.id, { status: "connecting" });
    const save = Boolean(cfg.connectionId && password && savePassword);
    try {
      const started = await startSpiceSession(
        {
          connection_id: cfg.connectionId,
          host: cfg.host,
          port: cfg.port,
          password: password || null,
          use_vault_credentials: !password && hasSavedPassword,
          save_password_to_vault: save,
        },
        (event) => {
          if (mine === attempt) end(event.error && trBackend(event.error));
        },
      );
      if (started.vault_warning) {
        store.showToast(tr("Password not saved: {vault_warning}", { vault_warning: trBackend(started.vault_warning) }), "error");
      } else if (save) {
        hasSavedPassword = true;
        savePassword = false;
        password = "";
      }
      if (destroyed || mine !== attempt) {
        // The tab was closed, or the viewer ended, before there was a session to close.
        void closeDesktopSession(started.session_id).catch(() => {});
        return;
      }
      sessionId = started.session_id;
      phase = "open";
      store.updateTabState(tab.id, {
        sessionId: started.session_id,
        status: "connected",
        commandPreview: started.target_preview,
      });
      void store.loadHistory();
    } catch (err) {
      if (mine === attempt) end(err instanceof Error ? err.message : String(err));
    }
  }

  /** The viewer reports its own end. */
  async function closeViewer(): Promise<void> {
    if (!sessionId) return;
    closing = true;
    try {
      await closeDesktopSession(sessionId);
    } catch (err) {
      closing = false;
      store.showToast(err instanceof Error ? err.message : String(err), "error");
    }
  }

  function askPassword(): void {
    phase = "auth";
    requestAnimationFrame(() => passwordEl?.focus());
  }

  onMount(() => {
    if (cfg?.connectionId) {
      void checkConnectionSecret(cfg.connectionId)
        .then((info) => {
          hasSavedPassword = info.has_password;
          if (info.has_password || info.password_source === "none") void open();
          else askPassword();
        })
        .catch(askPassword);
      return;
    }
    password = store.consumeDesktopPassword(tab.id) ?? "";
    if (password) void open();
    else askPassword();
  });

  onDestroy(() => {
    destroyed = true;
    if (sessionId) void closeDesktopSession(sessionId);
  });
</script>

<div class={["spice-root", !visible && "hidden"]}>
  {#if phase === "auth"}
    <form
      class="card"
      onsubmit={(e) => {
        e.preventDefault();
        void open();
      }}
    >
      <div class="text">
        <strong>{tab.title}</strong>
        <span>SPICE · {cfg?.host}:{cfg?.port}</span>
      </div>
      <label class="field">
        <span>{hasSavedPassword ? tr("Password") : tr("Password (leave empty if none)")}</span>
        <input
          bind:this={passwordEl}
          type="password"
          placeholder={hasSavedPassword ? tr("Using the saved password") : tr("Enter password")}
          autocomplete="current-password"
          bind:value={password}
        />
      </label>
      {#if cfg?.connectionId && store.settings.policy.saving_passwords}
        <label class="check">
          <input type="checkbox" bind:checked={savePassword} />
          <span>{tr("Save password to Vault")}</span>
        </label>
      {/if}
      <div class="actions">
        <button type="button" class="btn" onclick={() => void store.closeTab(tab.id)}>{tr("Close")}</button>
        <button type="submit" class="btn primary">{tr("Connect")}</button>
      </div>
    </form>
  {:else}
    <div class="card" role="status">
      <div class="text">
        {#if phase === "opening"}
          <strong>{tr("Connecting to {title}…", { title: tab.title })}</strong>
        {:else if phase === "open"}
          <strong>{tr("\"{title}\" is open in its own window", { title: tab.title })}</strong>
        {:else}
          <strong>{errorMessage ? tr("The desktop is not open") : tr("The viewer was closed")}</strong>
        {/if}
        {#if errorMessage}
          <span class="error">{errorMessage}</span>
        {:else}
          <span>{tab.commandPreview}</span>
        {/if}
        {#if phase === "open"}
          <span>{tr("The SPICE viewer shows the desktop. Closing this tab closes it too.")}</span>
        {/if}
      </div>
      {#if phase === "open"}
        <button type="button" class="btn" disabled={closing} onclick={() => void closeViewer()}>
          {tr("Close Viewer")}
        </button>
      {:else if phase === "ended"}
        <div class="actions">
          <button type="button" class="btn" onclick={askPassword}>{tr("Credentials")}</button>
          <button type="button" class="btn primary" onclick={() => void open()}>{tr("Reconnect")}</button>
          <button type="button" class="btn" onclick={() => void store.closeTab(tab.id)}>{tr("Close Tab")}</button>
        </div>
      {/if}
    </div>
  {/if}
</div>

<style>
  .spice-root {
    flex: 1;
    display: flex;
    align-items: center;
    justify-content: center;
    min-width: 0;
    min-height: 0;
    padding: 20px;
    overflow: auto;
    background: var(--bg-app);
  }

  .spice-root.hidden {
    display: none;
  }

  .card {
    width: min(440px, 100%);
    display: flex;
    flex-direction: column;
    gap: 14px;
    padding: 20px 22px;
    background: var(--bg-surface);
    border: 1px solid var(--border-strong);
    border-radius: 12px;
  }

  .text {
    display: flex;
    flex-direction: column;
    gap: 5px;
  }

  .text strong {
    font-size: 14px;
    color: var(--text-primary);
  }

  .text span {
    font-size: 12px;
    line-height: 1.45;
    color: var(--text-muted);
    overflow-wrap: anywhere;
    user-select: text;
  }

  .text .error {
    color: var(--status-red);
  }

  .field {
    display: flex;
    flex-direction: column;
    gap: 5px;
    font-size: 11.5px;
    font-weight: 500;
    color: var(--text-secondary);
  }

  .field input {
    height: 34px;
    padding: 0 10px;
    border-radius: 7px;
    background: var(--bg-app);
    border: 1px solid var(--border-strong);
    color: var(--text-primary);
    font-size: 13px;
    outline: none;
  }

  .field input:focus {
    border-color: var(--accent-blue);
  }

  .check {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: 12px;
    color: var(--text-secondary);
  }

  .check input {
    accent-color: var(--accent-blue);
  }

  .actions {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
  }

  .btn {
    height: 32px;
    padding: 0 13px;
    border-radius: 7px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-strong);
    color: var(--text-primary);
    font-size: 12.5px;
    font-weight: 500;
  }

  .btn:hover {
    background: var(--bg-active-row);
  }

  .btn:disabled {
    opacity: 0.6;
  }

  .btn.primary {
    background: var(--accent-blue);
    border-color: var(--accent-blue);
    color: #fff;
  }

  .btn.primary:hover {
    background: var(--accent-blue-hover);
  }
</style>
