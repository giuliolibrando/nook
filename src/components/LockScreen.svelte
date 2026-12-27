<script lang="ts">
  import { onMount, tick } from "svelte";
  import { quitApp } from "../lib/api";
  import { appLock } from "../lib/appLock.svelte";
  import { tr } from "../lib/i18n.svelte";

  let password = $state("");
  let busy = $state(false);
  let problem = $state<string | null>(null);
  let input = $state<HTMLInputElement | null>(null);

  onMount(() => {
    const before = document.activeElement;
    input?.focus();
    return () => {
      // The page behind is inert until this screen is gone.
      void tick().then(() => {
        if (before instanceof HTMLElement && before.isConnected) before.focus({ preventScroll: true });
      });
    };
  });

  async function unlock(e: SubmitEvent): Promise<void> {
    e.preventDefault();
    if (busy || !password) return;
    busy = true;
    problem = null;
    try {
      if (!(await appLock.unlock(password))) problem = tr("Wrong password");
    } catch (err) {
      problem = err instanceof Error ? err.message : String(err);
    } finally {
      busy = false;
      password = "";
      await tick();
      input?.focus();
    }
  }
</script>

<div class="lock" role="dialog" aria-modal="true" aria-labelledby="lock-title">
  <div class="drag" data-tauri-drag-region></div>
  <form onsubmit={(e) => void unlock(e)}>
    <i class="fa-solid fa-lock" aria-hidden="true"></i>
    <h1 id="lock-title">{tr("Nook is locked")}</h1>
    <input
      bind:this={input}
      bind:value={password}
      type="password"
      autocomplete="off"
      aria-label={tr("Password")}
      placeholder={tr("Password")}
      readonly={busy}
    />
    <button type="submit" class="open" disabled={busy || !password}>
      {busy ? tr("Checking…") : tr("Unlock")}
    </button>
    <p class="problem" role="alert">{problem ?? ""}</p>
    {#if appLock.askingToQuit}
      <div class="quit">
        <span>{tr("Quit Nook? The open sessions will be closed.")}</span>
        <button type="button" onclick={() => void quitApp()}>{tr("Quit")}</button>
        <button type="button" onclick={() => (appLock.askingToQuit = false)}>{tr("Cancel")}</button>
      </div>
    {/if}
  </form>
</div>

<style>
  .lock {
    position: fixed;
    inset: 0;
    z-index: 100000;
    display: flex;
    align-items: center;
    justify-content: center;
    background: var(--bg-app);
    color: var(--text-primary);
  }

  .drag {
    position: absolute;
    inset: 0 0 auto;
    height: 40px;
  }

  form {
    width: 300px;
    max-width: calc(100vw - 40px);
    display: flex;
    flex-direction: column;
    align-items: stretch;
    gap: 12px;
    text-align: center;
  }

  .fa-lock {
    align-self: center;
    font-size: 30px;
    color: var(--text-muted);
  }

  h1 {
    margin: 0 0 8px;
    font-size: 17px;
    font-weight: 600;
  }

  input {
    padding: 9px 12px;
    border: 1px solid var(--border-strong);
    border-radius: 8px;
    background: var(--bg-surface);
    color: var(--text-primary);
    font-size: 13px;
  }

  button {
    padding: 7px 14px;
    border: 1px solid var(--border-strong);
    border-radius: 8px;
    color: var(--text-primary);
    font-size: 12.5px;
  }

  .open {
    padding: 9px 14px;
    border-color: transparent;
    background: var(--accent-blue);
    color: #fff;
  }

  button:disabled {
    opacity: 0.5;
  }

  .problem {
    min-height: 34px;
    margin: 0;
    font-size: 12.5px;
    color: var(--status-red);
    overflow-wrap: anywhere;
  }

  .quit {
    display: flex;
    flex-wrap: wrap;
    justify-content: center;
    gap: 8px;
    font-size: 12.5px;
  }

  .quit span {
    flex-basis: 100%;
  }
</style>
