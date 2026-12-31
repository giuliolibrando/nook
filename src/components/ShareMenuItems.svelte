<script lang="ts">
  import { tr } from "../lib/i18n.svelte";
  import { sessionShares } from "../lib/sessionShares.svelte";
  import { store } from "../lib/stores.svelte";
  import type { AppTab } from "../lib/types";

  interface Props {
    /** A terminal, or a workspace. */
    tab: AppTab;
    /** Closes the menu that these entries are in. */
    onclose: () => void;
  }

  let { tab, onclose }: Props = $props();

  const isTerminal = $derived(tab.kind === "terminal");
  const isWorkspace = $derived(tab.kind === "workspace");
  const shareMode = $derived(store.shareModeOf(store.findTab(tab.id) ?? tab));

  function toggle(mode: "read_only" | "read_write"): void {
    const next = shareMode === mode ? "none" : mode;
    const { id } = tab;
    onclose();
    store.setTabShareMode(id, next);
  }
</script>

<!-- What the menus of a tab and of a connection offer under Share Session. -->
{#if isTerminal && store.sharesWithPeople}
  <button
    type="button"
    class="ctx-item"
    onclick={() => {
      const { id } = tab;
      onclose();
      sessionShares.dialogTabId = id;
    }}
  >
    <svg class="ico" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35">
      <circle cx="8" cy="5.3" r="2.5" />
      <path d="M3.2 13.5a4.8 4.8 0 0 1 9.6 0" stroke-linecap="round" />
    </svg>
    <span class="lbl">{tr("With a Person…")}</span>
    {#if sessionShares.of(tab)}
      <span class="active-tag">{tr("ON")}</span>
    {/if}
  </button>
{/if}
{#if store.sharesWithAi}
  {#if isTerminal}
    {#if store.sharesWithPeople}<div class="ctx-sep"></div>{/if}
    <div class="sub-title">{tr("With AI")}</div>
  {/if}
  {#if store.givesAllToAi && tab.launch?.kind !== "bitwarden_login"}
    <div class="sub-title">{tr("Every terminal is shared, as the settings say")}</div>
  {/if}
  <button type="button" class="ctx-item" disabled={store.givesAllToAi} onclick={() => toggle("read_only")}>
    <svg class="ico" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35">
      <path d="M1.8 8s2.3-4.2 6.2-4.2S14.2 8 14.2 8s-2.3 4.2-6.2 4.2S1.8 8 1.8 8Z" />
      <circle cx="8" cy="8" r="1.7" />
    </svg>
    <span class="lbl">{isWorkspace ? tr("Share All Windows (Read-Only)") : tr("Share Session (Read-Only)")}</span>
    {#if shareMode === "read_only"}
      <span class="active-tag">{tr("ON")}</span>
    {/if}
  </button>

  <button type="button" class="ctx-item" disabled={store.givesAllToAi} onclick={() => toggle("read_write")}>
    <svg class="ico" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35">
      <circle cx="6" cy="5.5" r="2.2" />
      <path d="M2.2 13a3.8 3.8 0 0 1 7.6 0M10.4 4.2a1.8 1.8 0 0 1 0 3.4M11.6 13a3.2 3.2 0 0 0-1.4-2.6" stroke-linecap="round" />
    </svg>
    <span class="lbl">{isWorkspace ? tr("Share All Windows (Read-Write)") : tr("Share Session (Read-Write)")}</span>
    {#if shareMode === "read_write"}
      <span class="active-tag">{tr("ON")}</span>
    {/if}
  </button>

  {#if shareMode !== "none" && !store.givesAllToAi}
    <button
      type="button"
      class="ctx-item danger"
      onclick={() => {
        const { id } = tab;
        onclose();
        store.setTabShareMode(id, "none");
      }}
    >
      <svg class="ico" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35">
        <rect x="4" y="4" width="8" height="8" rx="1.4" />
      </svg>
      <span class="lbl">{tr("Stop Sharing")}</span>
    </button>
  {/if}

  {#if isTerminal}
    <button
      type="button"
      class="ctx-item"
      onclick={() => {
        const ref = tab.sessionId ?? tab.id;
        onclose();
        void store.copyText(tr("session ID"), ref);
      }}
    >
      <svg class="ico" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35">
        <path d="M6.6 9.4a2.8 2.8 0 0 0 4 0l2-2a2.8 2.8 0 0 0-4-4l-1 1M9.4 6.6a2.8 2.8 0 0 0-4 0l-2 2a2.8 2.8 0 0 0 4 4l1-1" stroke-linecap="round" />
      </svg>
      <span class="lbl">{tr("Copy Session ID")}</span>
    </button>
  {/if}

  <button
    type="button"
    class="ctx-item"
    onclick={() => {
      const target = tab;
      onclose();
      store.tabActionModal = { kind: "manage_access", tab: target };
    }}
  >
    <svg class="ico" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35">
      <path d="M8 2.2 13 4.3v3.5c0 3-2.1 5.2-5 6.2-2.9-1-5-3.2-5-6.2V4.3L8 2.2Z" stroke-linejoin="round" />
      <path d="m6 8.2 1.4 1.4L10.3 6.7" stroke-linecap="round" stroke-linejoin="round" />
    </svg>
    <span class="lbl">{tr("Manage Access…")}</span>
  </button>
{/if}

<style>
  .sub-title {
    padding: 4px 10px;
    font-size: 11px;
    color: var(--text-muted);
  }

  .ctx-item {
    width: 100%;
    height: 30px;
    padding: 0 9px;
    border-radius: 6px;
    display: flex;
    align-items: center;
    gap: 9px;
    color: var(--text-primary);
    font-size: 12.5px;
    font-weight: 450;
    text-align: left;
    transition: background-color 90ms ease;
  }

  .ctx-item:disabled {
    opacity: 0.45;
    cursor: default;
  }

  .ctx-item:hover:not(:disabled) {
    background: var(--bg-active-row);
  }

  .ico {
    width: 14px;
    height: 14px;
    color: var(--text-secondary);
    flex-shrink: 0;
  }

  .lbl {
    flex: 1;
    min-width: 0;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .active-tag {
    font-size: 10px;
    font-weight: 700;
    padding: 1px 5px;
    border-radius: 4px;
    background: rgba(47, 109, 246, 0.2);
    color: var(--accent-blue);
  }

  .ctx-sep {
    height: 1px;
    background: var(--border-subtle);
    margin: 4px 6px;
  }

  .ctx-item.danger,
  .ctx-item.danger .ico {
    color: var(--status-red);
  }

  .ctx-item.danger:hover {
    background: rgba(241, 92, 92, 0.14);
  }
</style>
