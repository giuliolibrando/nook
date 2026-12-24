<script lang="ts">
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
  let activeHintTool = $state<DetectedToolDto | null>(null);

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

  async function copyHint(text: string): Promise<void> {
    try {
      await navigator.clipboard.writeText(text);
      store.showToast("Install command copied");
    } catch {
      store.showToast("Unable to copy to clipboard", "error");
    }
  }
</script>

{#if embedded}
  <div class="sub-head">
    <div>
      <h4>Clients &amp; Tools</h4>
      <p class="sec-sub">Detected local binaries, remote clients, and CLI tools</p>
    </div>
    <button type="button" class="s-btn-subtle" disabled={loading} onclick={() => void refresh()}>
      {loading ? "Scanning…" : "↻ Rescan"}
    </button>
  </div>
{:else}
  <div class="sec-head">
    <div>
      <h3>Clients &amp; Tools</h3>
      <p class="sec-sub">Manage external binaries, remote clients, and CLI tools</p>
    </div>
    <button type="button" class="s-btn-subtle" disabled={loading} onclick={() => void refresh()}>
      {loading ? "Scanning…" : "↻ Rescan"}
    </button>
  </div>
{/if}

{#if activeHintTool}
  <div class="hint-banner">
    <div class="hint-text">
      <strong>Install {activeHintTool.label}</strong>
      <code>{activeHintTool.install_hint ?? "Install via your system package manager"}</code>
    </div>
    <div class="hint-actions">
      {#if activeHintTool.install_hint}
        <button
          type="button"
          class="s-btn-subtle"
          onclick={() => void copyHint(activeHintTool?.install_hint ?? "")}
        >
          Copy
        </button>
      {/if}
      <button type="button" class="s-btn-subtle" onclick={() => (activeHintTool = null)}>
        Dismiss
      </button>
    </div>
  </div>
{/if}

{#if loading && !data}
  <div class="s-card">
    <div class="s-empty">Scanning system binaries and CLI tools…</div>
  </div>
{:else if data}
  <div class="s-card">
    <div class="s-card-title">Core Clients</div>
    {#each data.core_clients as tool (tool.id)}
      <div class="tool-row">
        <span class={["tool-mark", tool.installed ? "ok" : "missing"]}>
          {tool.installed ? "✓" : "×"}
        </span>
        <div class="s-meta">
          <strong>{tool.label}</strong>
          <span class={tool.path ? "mono-sub" : ""}>
            {tool.installed ? (tool.path ?? "Installed") : "Not installed"}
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
              onclick={() => (activeHintTool = tool)}
            >
              Install…
            </button>
          {/if}
        </div>
      </div>
    {/each}
  </div>

  <div class="s-card">
    <div class="s-card-title">Zero Trust Clients</div>
    {#each data.zero_trust_clients as tool (tool.id)}
      <div class="tool-row">
        <span class={["tool-mark", tool.installed ? "ok" : "missing"]}>
          {tool.installed ? "✓" : "×"}
        </span>
        <div class="s-meta">
          <strong>{tool.label}</strong>
          <span class={tool.path ? "mono-sub" : ""}>
            {tool.installed ? (tool.path ?? "Installed") : "Not installed"}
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
              onclick={() => (activeHintTool = tool)}
            >
              Install…
            </button>
          {/if}
        </div>
      </div>
    {/each}
  </div>

  <div class="s-card">
    <div class="s-card-title">Container Orchestration</div>
    {#each data.container_clients as tool (tool.id)}
      <div class="tool-row">
        <span class={["tool-mark", tool.installed ? "ok" : "missing"]}>
          {tool.installed ? "✓" : "×"}
        </span>
        <div class="s-meta">
          <strong>{tool.label}</strong>
          <span class={tool.path ? "mono-sub" : ""}>
            {tool.installed ? (tool.path ?? "Installed") : "Not installed"}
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
              onclick={() => (activeHintTool = tool)}
            >
              Install…
            </button>
          {/if}
        </div>
      </div>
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

  .hint-banner {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 12px 14px;
    margin-bottom: 14px;
    border-radius: 9px;
    background: rgba(47, 109, 246, 0.1);
    border: 1px solid rgba(47, 109, 246, 0.35);
  }

  .hint-text strong {
    display: block;
    font-size: 12.5px;
    color: var(--text-primary);
    margin-bottom: 3px;
  }

  .hint-text code {
    font-family: var(--font-mono);
    font-size: 11.5px;
    color: var(--text-secondary);
    word-break: break-all;
  }

  .hint-actions {
    display: flex;
    gap: 6px;
    flex-shrink: 0;
  }
</style>
