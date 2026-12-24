<script lang="ts">
  import { untrack } from "svelte";
  import { openExternalUrl, probeWebPage } from "../lib/api";
  import { store } from "../lib/stores.svelte";
  import type { AppTab, SessionStatus } from "../lib/types";

  let {
    tab,
    visible,
  }: {
    tab: AppTab;
    visible: boolean;
  } = $props();

  const initialUrl = $derived(tab.webConfig?.url ?? "https://example.com");

  let addressInput = $state("");
  let activeUrl = $state("");
  let frameKey = $state(0);
  let loadProblem = $state<string | null>(null);
  let probeId = 0;

  $effect(() => {
    if (!activeUrl && initialUrl) {
      activeUrl = initialUrl;
      addressInput = initialUrl;
    }
  });

  // The frame does not say why a page stays blank, so the backend checks the same address.
  $effect(() => {
    const url = activeUrl;
    void frameKey;
    if (!url) return;
    const id = ++probeId;
    // Only the address starts a new check, not the tab updates made here.
    const setStatus = (status: SessionStatus) =>
      untrack(() => store.updateTabState(tab.id, { status }));
    loadProblem = null;
    setStatus("connecting");
    probeWebPage(url).then(
      () => {
        if (id === probeId) setStatus("connected");
      },
      (err) => {
        if (id !== probeId) return;
        loadProblem = err instanceof Error ? err.message : String(err);
        setStatus("exited");
      },
    );
  });

  function normalizeAddress(raw: string): string {
    const trimmed = raw.trim();
    if (!trimmed) return activeUrl;
    if (trimmed.startsWith("http://") || trimmed.startsWith("https://")) {
      return trimmed;
    }
    return `https://${trimmed}`;
  }

  function navigate(e: Event): void {
    e.preventDefault();
    const next = normalizeAddress(addressInput);
    activeUrl = next;
    addressInput = next;
    frameKey += 1;
  }

  function reload(): void {
    frameKey += 1;
  }

  async function launchExternal(): Promise<void> {
    try {
      await openExternalUrl(activeUrl || initialUrl);
      store.showToast("Opened in system browser");
    } catch (err) {
      store.showToast(err instanceof Error ? err.message : String(err), "error");
    }
  }

  async function copyUrl(): Promise<void> {
    try {
      await navigator.clipboard.writeText(activeUrl || initialUrl);
      store.showToast("URL copied to clipboard");
    } catch {
      store.showToast("Could not copy URL", "error");
    }
  }
</script>

<div class={["web-root", !visible && "hidden"]}>
  <header class="web-bar">
    <button class="bar-btn" title="Reload" onclick={reload}>↻</button>

    <form class="addr-form" onsubmit={navigate}>
      <span class="scheme-dot">{activeUrl.startsWith("https://") ? "🔒" : "🌐"}</span>
      <input
        type="text"
        class="addr-input"
        placeholder="https://…"
        bind:value={addressInput}
      />
      <button type="submit" class="bar-btn">Go</button>
    </form>

    <button class="bar-btn" title="Copy URL" onclick={() => void copyUrl()}>Copy URL</button>
    <button
      class="bar-btn primary"
      title="Open in default system browser"
      onclick={() => void launchExternal()}
    >
      Open External ↗
    </button>
  </header>

  {#if tab.webConfig?.socksPort}
    <div class="tunnel-banner">
      <span class="tunnel-dot"></span>
      <span>
        SOCKS5 tunnel active on <code>socks5://127.0.0.1:{tab.webConfig.socksPort}</code>
      </span>
      <div class="tunnel-actions">
        <button
          type="button"
          class="bar-btn"
          onclick={() =>
            void store.copyText("SOCKS5 proxy", `socks5://127.0.0.1:${tab.webConfig?.socksPort}`)}
        >
          Copy Proxy
        </button>
        {#if tab.webConfig.tunnelTabId}
          <button
            type="button"
            class="bar-btn danger"
            onclick={() => {
              const tId = tab.webConfig?.tunnelTabId;
              if (tId) void store.closeTab(tId);
              void store.closeTab(tab.id);
            }}
          >
            Stop Tunnel
          </button>
        {/if}
      </div>
    </div>
  {/if}

  {#if loadProblem}
    <div class="embed-note" role="alert">
      <span>{loadProblem}</span>
      <button class="bar-btn" onclick={reload}>Retry</button>
    </div>
  {/if}

  <div class="frame-host">
    {#key frameKey}
      <iframe
        title={tab.title}
        src={activeUrl || initialUrl}
        class="web-frame"
        referrerpolicy="no-referrer"
      ></iframe>
    {/key}
  </div>
</div>

<style>
  .web-root {
    flex: 1;
    display: flex;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
    background: var(--bg-app);
  }

  .web-root.hidden {
    display: none;
  }

  .tunnel-banner {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 6px 12px;
    background: rgba(34, 197, 94, 0.1);
    border-bottom: 1px solid rgba(34, 197, 94, 0.25);
    font-size: 11.5px;
    color: var(--text-primary);
  }

  .tunnel-banner code {
    font-family: var(--font-mono);
    font-size: 11px;
    color: #86efac;
  }

  .tunnel-dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: #22c55e;
    flex-shrink: 0;
  }

  .tunnel-actions {
    margin-left: auto;
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .bar-btn.danger {
    color: #fca5a5;
    border-color: rgba(241, 92, 92, 0.4);
  }

  .web-bar {
    height: 40px;
    padding: 0 10px;
    background: var(--bg-chrome);
    border-bottom: 1px solid var(--border-subtle);
    display: flex;
    align-items: center;
    gap: 6px;
    flex-shrink: 0;
  }

  .addr-form {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 6px;
    background: var(--bg-app);
    border: 1px solid var(--border-strong);
    border-radius: 7px;
    padding: 0 4px 0 9px;
    height: 28px;
  }

  .addr-form:focus-within {
    border-color: var(--accent-blue);
  }

  .scheme-dot {
    font-size: 11px;
    flex-shrink: 0;
  }

  .addr-input {
    flex: 1;
    min-width: 0;
    background: transparent;
    border: none;
    color: var(--text-primary);
    font-family: var(--font-mono);
    font-size: 12px;
    outline: none;
  }

  .bar-btn {
    height: 26px;
    padding: 0 9px;
    border-radius: 6px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
    font-size: 11.5px;
    font-weight: 500;
    white-space: nowrap;
  }

  .bar-btn:hover {
    background: var(--bg-elevated);
    color: var(--text-primary);
  }

  .bar-btn.primary {
    background: var(--accent-blue);
    border-color: var(--accent-blue);
    color: #fff;
  }

  .embed-note {
    padding: 5px 12px;
    background: rgba(47, 109, 246, 0.1);
    border-bottom: 1px solid rgba(47, 109, 246, 0.25);
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    font-size: 11.5px;
    color: var(--text-secondary);
  }

  .frame-host {
    flex: 1;
    min-height: 0;
    background: #fff;
  }

  .web-frame {
    width: 100%;
    height: 100%;
    border: none;
    display: block;
  }
</style>
