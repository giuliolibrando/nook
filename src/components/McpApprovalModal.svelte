<script lang="ts">
  import { onDestroy, onMount } from "svelte";
  import { onMcpApprovalRequest, resolveMcpApproval } from "../lib/api";
  import type { McpApprovalRequestEvent } from "../lib/types";

  let queue = $state<McpApprovalRequestEvent[]>([]);
  let busy = $state(false);
  let unlisten: (() => void) | null = null;

  const active = $derived(queue[0] ?? null);
  const cleanedDetail = $derived(
    active ? active.detail.replace(/[\r\n]+$/, "") : "",
  );
  const boxLabel = $derived(
    active?.kind === "open" ? "CONNECTION DETAILS" : "COMMAND TO SEND",
  );

  onMount(async () => {
    unlisten = await onMcpApprovalRequest((ev) => {
      queue = [...queue, ev];
    });
  });

  onDestroy(() => {
    unlisten?.();
  });

  async function decide(decision: "allow_once" | "allow_all" | "deny"): Promise<void> {
    const req = active;
    if (!req || busy) return;
    busy = true;
    try {
      await resolveMcpApproval(req.request_id, decision);
    } finally {
      queue = queue.slice(1);
      busy = false;
    }
  }
</script>

{#if active}
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="mcp-backdrop" onclick={() => void decide("deny")}>
    <div
      class="mcp-modal"
      role="dialog"
      aria-modal="true"
      aria-labelledby="mcp-approval-title"
      tabindex="-1"
      onclick={(e) => e.stopPropagation()}
      onkeydown={(e) => {
        if (e.key === "Escape") void decide("deny");
      }}
    >
      <div class="mcp-head">
        <h3 id="mcp-approval-title">{active.title}</h3>
        <div class="mcp-sub">
          <svg class="mcp-shield" viewBox="0 0 16 16" width="13" height="13" fill="currentColor" aria-hidden="true">
            <path d="M8 1.5 2.5 3.7v4.1c0 3.3 2.3 5.8 5.5 6.7 3.2-.9 5.5-3.4 5.5-6.7V3.7L8 1.5Zm-.8 9.1L4.9 8.3l1-1 1.3 1.3 3-3 1 1-4 4Z" />
          </svg>
          <span>
            MCP permission request
            {#if queue.length > 1}
              · {queue.length - 1} more pending
            {/if}
          </span>
        </div>
      </div>

      <div class="cmd-card">
        <div class="cmd-head">
          <span class="cmd-badge" aria-hidden="true">&gt;_</span>
          <span>{boxLabel}</span>
        </div>
        <pre class="cmd-body">{#if active.kind !== "open"}<span class="cmd-prompt">$ </span>{/if}{cleanedDetail}</pre>
      </div>

      <div class="mcp-actions">
        <button
          type="button"
          class="mcp-btn deny"
          disabled={busy}
          onclick={() => void decide("deny")}
        >
          Deny
        </button>
        {#if active.allow_all_supported}
          <button
            type="button"
            class="mcp-btn secondary"
            disabled={busy}
            onclick={() => void decide("allow_all")}
          >
            Allow All
          </button>
        {/if}
        <button
          type="button"
          class="mcp-btn primary"
          disabled={busy}
          onclick={() => void decide("allow_once")}
        >
          Allow Once
        </button>
      </div>
    </div>
  </div>
{/if}

<style>
  .mcp-backdrop {
    position: fixed;
    inset: 0;
    z-index: 200;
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
    background:
      radial-gradient(ellipse at top, rgba(47, 109, 246, 0.14) 0%, rgba(22, 23, 28, 0) 62%),
      #16171c;
    border: 1px solid rgba(255, 255, 255, 0.12);
    box-shadow:
      0 26px 64px rgba(0, 0, 0, 0.7),
      0 4px 16px rgba(0, 0, 0, 0.45);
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
    color: #f4f4f6;
    line-height: 1.3;
  }

  .mcp-sub {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: 12.5px;
    color: #9ca3af;
  }

  .mcp-shield {
    color: #9ca3af;
    flex-shrink: 0;
  }

  .cmd-card {
    border-radius: 9px;
    border: 1px solid rgba(255, 255, 255, 0.1);
    background: #121317;
    overflow: hidden;
  }

  .cmd-head {
    display: flex;
    align-items: center;
    gap: 7px;
    padding: 8px 12px;
    background: #1a1c22;
    border-bottom: 1px solid rgba(255, 255, 255, 0.07);
    font-size: 10.5px;
    font-weight: 600;
    letter-spacing: 0.06em;
    color: #9ca3af;
  }

  .cmd-badge {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    padding: 1px 4px;
    border-radius: 4px;
    background: rgba(255, 255, 255, 0.14);
    color: #d4d4d8;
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
    color: #f1f5f9;
    white-space: pre-wrap;
    word-break: break-all;
  }

  .cmd-prompt {
    color: #4ade80;
    user-select: none;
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
    background: rgba(239, 68, 68, 0.14);
    border-color: rgba(239, 68, 68, 0.35);
    color: #f87171;
  }

  .mcp-btn.deny:hover:not(:disabled) {
    background: rgba(239, 68, 68, 0.24);
  }

  .mcp-btn.secondary {
    background: #23252d;
    border-color: rgba(255, 255, 255, 0.12);
    color: #e4e4e7;
  }

  .mcp-btn.secondary:hover:not(:disabled) {
    background: #2c2f3a;
  }

  .mcp-btn.primary {
    background: #2f6df6;
    border-color: #2f6df6;
    color: #ffffff;
  }

  .mcp-btn.primary:hover:not(:disabled) {
    background: #3b78ff;
  }
</style>
