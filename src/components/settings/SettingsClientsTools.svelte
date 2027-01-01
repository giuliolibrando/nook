<script lang="ts">
  import { tr, trBackend } from "../../lib/i18n.svelte";
  import { onMount } from "svelte";
  import { detectClientsTools } from "../../lib/api";
  import { store } from "../../lib/stores.svelte";
  import type { ClientsToolsDto, DetectedToolDto } from "../../lib/types";

  interface Props {
    embedded?: boolean;
  }

  let { embedded = false }: Props = $props();

  let data = $state<ClientsToolsDto | null>(null);
  let loading = $state(true);
  /** The missing tool whose installation is shown. */
  let shownId = $state<string | null>(null);

  onMount(() => {
    void refresh();
  });

  async function refresh(): Promise<void> {
    loading = true;
    try {
      data = await detectClientsTools();
    } catch (err) {
      store.showToast(err instanceof Error ? err.message : String(err), "error");
    } finally {
      loading = false;
    }
  }
</script>

{#if embedded}
  <div class="sub-head">
    <div>
      <h4>{tr("Clients & Tools")}</h4>
      <p class="sec-sub">{tr("Detected local binaries, remote clients, and CLI tools")}</p>
    </div>
    <button type="button" class="s-btn-subtle" disabled={loading} onclick={() => void refresh()}>
      {loading ? tr("Scanning…") : tr("↻ Rescan")}
    </button>
  </div>
{:else}
  <div class="sec-head">
    <div>
      <h3>{tr("Clients & Tools")}</h3>
      <p class="sec-sub">{tr("Manage external binaries, remote clients, and CLI tools")}</p>
    </div>
    <button type="button" class="s-btn-subtle" disabled={loading} onclick={() => void refresh()}>
      {loading ? tr("Scanning…") : tr("↻ Rescan")}
    </button>
  </div>
{/if}

{#snippet toolRow(tool: DetectedToolDto)}
  <div class="tool-row">
    <span class={["tool-mark", tool.installed ? "ok" : "missing"]}>
      {tool.installed ? "✓" : "×"}
    </span>
    <div class="s-meta">
      <strong>{trBackend(tool.label)}</strong>
      <span class={tool.path ? "mono-sub" : ""}>
        {tool.installed ? (tool.path ?? tr("Installed")) : tr("Not installed")}
      </span>
    </div>
    <div class="tool-badges">
      {#if tool.installed}
        {#if tool.version}
          <span class="pill-tag">{tool.version}</span>
        {/if}
        <span class="pill-tag muted">{tool.source}</span>
      {:else}
        <button
          type="button"
          class="s-btn-subtle"
          aria-expanded={shownId === tool.id}
          onclick={() => (shownId = shownId === tool.id ? null : tool.id)}
        >
          {tr("Install…")}
        </button>
      {/if}
    </div>
  </div>
  {#if !tool.installed && shownId === tool.id}
    <div class="how">
      {#if tool.install_hint}
        <p>{trBackend(tool.install_hint)}</p>
      {:else if tool.install_commands.length === 0}
        <p>{tr("Install via your system package manager")}</p>
      {/if}
      {#each tool.install_commands as command}
        <div class="command">
          <code>{command}</code>
          <button type="button" class="s-btn-subtle" onclick={() => void store.copyText(tr("install command"), command)}>
            {tr("Copy")}
          </button>
        </div>
      {/each}
      {#if tool.install_page}
        <button type="button" class="s-btn-subtle" onclick={() => void store.openReleaseUrl(tool.install_page ?? "")}>
          {tr("Open {address}", { address: new URL(tool.install_page).host })}
        </button>
      {/if}
    </div>
  {/if}
{/snippet}

{#if loading && !data}
  <div class="s-card">
    <div class="s-empty">{tr("Scanning system binaries and CLI tools…")}</div>
  </div>
{:else if data}
  <div class="s-card">
    <div class="s-card-title">{tr("Core Clients")}</div>
    {#each data.core_clients as tool (tool.id)}
      {@render toolRow(tool)}
    {/each}
  </div>

  <div class="s-card">
    <div class="s-card-title">{tr("Container Orchestration")}</div>
    {#each data.container_clients as tool (tool.id)}
      {@render toolRow(tool)}
    {/each}
  </div>
{/if}

<style>
  .sub-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    margin: 22px 0 12px;
  }

  .sub-head h4 {
    margin: 0;
    font-size: 14.5px;
    font-weight: 600;
    color: var(--text-primary);
  }
  .tool-row {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 11px 16px;
    border-top: 1px solid color-mix(in srgb, var(--text-primary) 5.5%, transparent);
  }

  .tool-row:first-of-type {
    border-top: none;
  }

  .tool-mark {
    width: 16px;
    text-align: center;
    font-size: 13px;
    font-weight: 700;
    flex-shrink: 0;
  }

  .tool-mark.ok {
    color: var(--status-green);
  }

  .tool-mark.missing {
    color: var(--status-red);
  }

  .mono-sub {
    font-family: var(--font-mono);
    font-size: 11px;
  }

  .tool-badges {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-shrink: 0;
  }

  .pill-tag {
    font-size: 11.5px;
    padding: 3px 8px;
    border-radius: 5px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-subtle);
    color: var(--text-primary);
    max-width: 160px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .pill-tag.muted {
    color: var(--text-secondary);
  }

  .how {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 8px;
    padding: 0 16px 12px 44px;
  }

  .how p {
    margin: 0;
    font-size: 11.5px;
    color: var(--text-secondary);
  }

  .command {
    display: flex;
    align-items: center;
    gap: 8px;
    width: 100%;
  }

  .command code {
    flex: 1;
    min-width: 0;
    padding: 7px 10px;
    border-radius: 7px;
    background: var(--bg-app);
    border: 1px solid var(--border-subtle);
    font-family: var(--font-mono);
    font-size: 11.5px;
    color: var(--text-primary);
    overflow-wrap: anywhere;
    user-select: text;
  }
</style>
