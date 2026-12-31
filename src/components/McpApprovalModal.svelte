<script lang="ts">
  import { tr, trBackend, trn } from "../lib/i18n.svelte";
  import { onDestroy, onMount, tick } from "svelte";
  import { onMcpApprovalExpired, onMcpApprovalRequest, resolveMcpApproval } from "../lib/api";
  import { store } from "../lib/stores.svelte";
  import { visibleText } from "../lib/visibleText";
  import type { McpApprovalRequestEvent } from "../lib/types";
  import { modalFocus } from "../lib/modalFocus";

  let queue = $state<McpApprovalRequestEvent[]>([]);
  let busy = $state(false);
  let unlisten: (() => void)[] = [];
  let modalEl = $state<HTMLDivElement | null>(null);

  const active = $derived(queue[0] ?? null);
  const cleanedDetail = $derived(
    active ? visibleText(active.detail, active.kind !== "open") : "",
  );
  /** The rest of a long text is seen only by scrolling. */
  const lineCount = $derived(cleanedDetail.split("\n").length);
  const boxLabel = $derived(
    active?.kind === "open" ? tr("CONNECTION DETAILS") : tr("COMMAND TO SEND"),
  );

  const terminal = $derived.by(() => {
    const sessionId = active?.session_id;
    return sessionId ? store.sessionTabs().find((t) => t.sessionId === sessionId) : undefined;
  });
  /** The production system that the request is about. */
  const production = $derived(
    active?.production ?? (terminal && store.isProduction(terminal) ? terminal.title : null),
  );
  /** The workspace the terminal is in, as several of its windows may ask at once. */
  const workspace = $derived(terminal ? store.workspaceOf(terminal.id) : undefined);

  onMount(async () => {
    unlisten = await Promise.all([
      onMcpApprovalRequest((ev) => {
        queue = [...queue, ev];
      }),
      // Answered in another window, or too late to answer.
      onMcpApprovalExpired((id) => {
        queue = queue.filter((r) => r.request_id !== id);
      }),
    ]);
  });

  onDestroy(() => {
    for (const stop of unlisten) stop();
    store.mcpApprovalOpen = false;
  });

  const activeId = $derived(active?.request_id ?? null);
  const isOpen = $derived(activeId !== null);

  $effect(() => {
    if (!isOpen) return;
    const previouslyFocused = document.activeElement;
    store.mcpApprovalOpen = true;
    return () => {
      store.mcpApprovalOpen = false;
      // The page behind is inert until the dialog is gone.
      void tick().then(() => {
        if (previouslyFocused instanceof HTMLElement) previouslyFocused.focus();
      });
    };
  });

  // The dialog itself, not a button: a key typed for something else must not allow a request.
  $effect(() => {
    if (activeId !== null) modalEl?.focus();
  });

  function handleKeydown(e: KeyboardEvent): void {
    // No key may reach the page or the forms behind.
    e.stopPropagation();
    if (e.key === "Escape") {
      e.preventDefault();
      void decide("deny");
    }
  }

  async function decide(decision: "allow_once" | "allow_all" | "deny"): Promise<void> {
    const req = active;
    if (!req || busy) return;
    busy = true;
    try {
      await resolveMcpApproval(req.request_id, decision);
    } finally {
      queue = queue.filter((r) => r.request_id !== req.request_id);
      busy = false;
    }
  }
</script>

{#if active}
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="mcp-backdrop" {@attach modalFocus} onclick={() => void decide("deny")}>
    <div
      bind:this={modalEl}
      class="mcp-modal"
      role="dialog"
      aria-modal="true"
      aria-labelledby="mcp-approval-title"
      tabindex="-1"
      onclick={(e) => e.stopPropagation()}
      onkeydown={handleKeydown}
    >
      <div class="mcp-head">
        <h3 id="mcp-approval-title">{visibleText(trBackend(active.title))}</h3>
        <div class="mcp-sub">
          <svg class="mcp-shield" viewBox="0 0 16 16" width="13" height="13" fill="currentColor" aria-hidden="true">
            <path d="M8 1.5 2.5 3.7v4.1c0 3.3 2.3 5.8 5.5 6.7 3.2-.9 5.5-3.4 5.5-6.7V3.7L8 1.5Zm-.8 9.1L4.9 8.3l1-1 1.3 1.3 3-3 1 1-4 4Z" />
          </svg>
          <span>
            {tr("MCP permission request")}
            {#if workspace}
              {tr("· Workspace \"{title}\"", { title: workspace.title })}
            {/if}
            {#if queue.length > 1}
              {tr("· {count} more pending", { count: queue.length - 1 })}
            {/if}
          </span>
        </div>
      </div>

      <div class="cmd-card">
        <div class="cmd-head">
          <span class="cmd-badge" aria-hidden="true">&gt;_</span>
          <span>{boxLabel}</span>
          {#if lineCount > 1}
            <span class="cmd-lines">{trn(lineCount, "{n} line", "{n} lines")}</span>
          {/if}
        </div>
        <pre class="cmd-body">{#if active.kind !== "open"}<span class="cmd-prompt">$ </span>{/if}{cleanedDetail}</pre>
      </div>

      {#if production}
        <p class="mcp-note production">{tr("{target} is a production system.", { target: visibleText(production) })}</p>
      {/if}

      {#if active.allow_all_supported}
        <p id="mcp-allow-all-note" class="mcp-note">
          {tr("\"{button}\" lets every program of your user account type in this terminal, not only the one that asks, until the terminal is closed or no longer shared.", { button: tr("Allow All") })}
        </p>
      {/if}

      <div class="mcp-actions">
        <button
          type="button"
          class="mcp-btn deny"
          disabled={busy}
          onclick={() => void decide("deny")}
        >
          {tr("Deny")}
        </button>
        {#if active.allow_all_supported}
          <button
            type="button"
            class="mcp-btn secondary"
            aria-describedby="mcp-allow-all-note"
            disabled={busy}
            onclick={() => void decide("allow_all")}
          >
            {tr("Allow All")}
          </button>
        {/if}
        <button
          type="button"
          class="mcp-btn primary"
          disabled={busy}
          onclick={() => void decide("allow_once")}
        >
          {tr("Allow Once")}
        </button>
      </div>
    </div>
  </div>
{/if}

<style>
  .mcp-backdrop {
    position: fixed;
    inset: 0;
    z-index: 410;
    background: rgba(0, 0, 0, 0.65);
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 20px;
  }

  .mcp-modal {
    width: 100%;
    max-width: 560px;
    border-radius: 14px;
    outline: none;
    background:
      radial-gradient(ellipse at top, color-mix(in srgb, var(--accent-blue) 12%, transparent) 0%, transparent 62%),
      var(--bg-surface);
    border: 1px solid var(--border-strong);
    box-shadow:
      0 26px 64px rgba(0, 0, 0, 0.45),
      0 4px 16px rgba(0, 0, 0, 0.25);
    padding: 22px 24px 20px;
    display: flex;
    flex-direction: column;
    gap: 16px;
  }

  .mcp-head {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .mcp-head h3 {
    margin: 0;
    font-size: 16px;
    font-weight: 600;
    color: var(--text-primary);
    line-height: 1.3;
  }

  .mcp-sub {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: 12.5px;
    color: var(--text-secondary);
  }

  .mcp-shield {
    color: var(--text-secondary);
    flex-shrink: 0;
  }

  .cmd-card {
    border-radius: 9px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-app);
    overflow: hidden;
  }

  .cmd-head {
    display: flex;
    align-items: center;
    gap: 7px;
    padding: 8px 12px;
    background: var(--bg-chrome);
    border-bottom: 1px solid var(--border-subtle);
    font-size: 10.5px;
    font-weight: 600;
    letter-spacing: 0.06em;
    color: var(--text-secondary);
  }

  .cmd-lines {
    margin-left: auto;
    color: var(--status-amber);
  }

  .cmd-badge {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    padding: 1px 4px;
    border-radius: 4px;
    background: var(--bg-elevated);
    color: var(--text-primary);
    font-family: var(--font-mono);
    font-size: 9.5px;
    line-height: 1.2;
  }

  .cmd-body {
    margin: 0;
    max-height: 200px;
    overflow: auto;
    padding: 12px 14px;
    font-family: var(--font-mono);
    font-size: 13px;
    line-height: 1.45;
    color: var(--text-primary);
    white-space: pre-wrap;
    word-break: break-all;
  }

  .cmd-prompt {
    color: var(--status-green);
    user-select: none;
  }

  .mcp-note.production {
    color: var(--status-red);
    font-weight: 600;
  }

  .mcp-note {
    margin: 0;
    font-size: 12.5px;
    line-height: 1.45;
    color: var(--text-secondary);
  }

  .mcp-actions {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: 10px;
    margin-top: 2px;
  }

  .mcp-btn {
    height: 34px;
    padding: 0 16px;
    border-radius: 8px;
    font-size: 13px;
    font-weight: 600;
    border: 1px solid transparent;
    transition: background-color 120ms ease, border-color 120ms ease;
  }

  .mcp-btn:disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }

  .mcp-btn.deny {
    background: color-mix(in srgb, var(--status-red) 14%, transparent);
    border-color: color-mix(in srgb, var(--status-red) 40%, transparent);
    color: var(--status-red);
  }

  .mcp-btn.deny:hover:not(:disabled) {
    background: color-mix(in srgb, var(--status-red) 24%, transparent);
  }

  .mcp-btn.secondary {
    background: var(--bg-elevated);
    border-color: var(--border-strong);
    color: var(--text-primary);
  }

  .mcp-btn.secondary:hover:not(:disabled) {
    background: var(--bg-hover);
  }

  .mcp-btn.primary {
    background: var(--accent-blue);
    border-color: var(--accent-blue);
    color: #ffffff;
  }

  .mcp-btn.primary:hover:not(:disabled) {
    background: var(--accent-blue-hover);
  }
</style>
