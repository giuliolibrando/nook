<script lang="ts">
  import { tr, trBackend } from "../lib/i18n.svelte";
  import TerminalView from "./TerminalView.svelte";
  import { store } from "../lib/stores.svelte";
  import type { AppTab } from "../lib/types";

  let {
    tab,
    visible,
    focused = false,
    hideMonitoringBar = false,
  }: {
    tab: AppTab;
    visible: boolean;
    focused?: boolean;
    hideMonitoringBar?: boolean;
  } = $props();

  const connection = $derived(store.connections.find((c) => c.id === tab.connectionId));
</script>

{#if tab.sessionId}
  <TerminalView {tab} {visible} {focused} {hideMonitoringBar} />
{:else}
  <div class={["session-state", !visible && "hidden"]}>
    {#if tab.status === "exited"}
      <strong>{tr("Could not connect to {title}", { title: tab.title })}</strong>
      {#if tab.error}
        <pre class="reason" role="alert">{trBackend(tab.error)}</pre>
      {/if}
      <div class="actions">
        <button type="button" class="primary" onclick={() => void store.reconnectTab(tab.id)}>
          {tr("Retry")}
        </button>
        {#if connection}
          <button type="button" onclick={() => (store.diagnosing = connection)}>{tr("Diagnose…")}</button>
          <button type="button" onclick={() => store.openEditConnectionModal(connection)}>
            {tr("Edit Connection")}
          </button>
        {/if}
        <button type="button" onclick={() => void store.closeTab(tab.id, true)}>{tr("Close")}</button>
      </div>
    {:else}
      <span class="spinner" aria-hidden="true"></span>
      <span role="status">{tr("Connecting to {title}…", { title: tab.title })}</span>
      <div class="actions">
        <button type="button" onclick={() => void store.closeTab(tab.id, true)}>{tr("Cancel")}</button>
      </div>
    {/if}
  </div>
{/if}

<style>
  .session-state {
    flex: 1;
    min-width: 0;
    min-height: 0;
    padding: 20px;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 12px;
    font-size: 13px;
    color: var(--text-secondary);
    background: var(--bg-app);
  }

  .session-state.hidden {
    display: none;
  }

  strong {
    color: var(--text-primary);
    font-size: 14px;
  }

  .reason {
    max-width: min(640px, 100%);
    max-height: 40%;
    margin: 0;
    padding: 10px 12px;
    overflow: auto;
    border-radius: 8px;
    border: 1px solid rgba(241, 92, 92, 0.35);
    background: rgba(241, 92, 92, 0.12);
    color: var(--text-primary);
    font-family: inherit;
    font-size: 12.5px;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    user-select: text;
    -webkit-user-select: text;
  }

  .actions {
    display: flex;
    flex-wrap: wrap;
    justify-content: center;
    gap: 8px;
  }

  .actions button {
    padding: 6px 12px;
    border-radius: 6px;
    border: 1px solid var(--border-strong);
    background: var(--bg-elevated);
    color: var(--text-primary);
    font-size: 12.5px;
  }

  .actions button.primary {
    border-color: transparent;
    background: var(--accent-blue);
    color: #ffffff;
  }

  .spinner {
    width: 22px;
    height: 22px;
    border-radius: 50%;
    border: 2px solid var(--border-strong);
    border-top-color: var(--accent-blue);
    animation: spin 0.9s linear infinite;
  }

  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .spinner {
      animation: none;
    }
  }
</style>
