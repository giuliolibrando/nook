<script lang="ts">
  import { store } from "../lib/stores.svelte";

  let accepting = $state(false);
  let errorMsg = $state<string | null>(null);

  const prompt = $derived(store.hostKeyPrompt);
  const isRevoked = $derived(prompt?.status === "revoked");
  const isChanged = $derived(prompt?.status === "changed" || isRevoked);
  // Quoted, because a shell would expand the brackets of `[host]:port`.
  const removeCommand = $derived(
    `ssh-keygen -R '${prompt?.known_hosts_name}'` +
      (prompt?.known_hosts_file && !prompt.known_hosts_file.endsWith("/.ssh/known_hosts")
        ? ` -f '${prompt.known_hosts_file}'`
        : ""),
  );

  async function handleAccept(): Promise<void> {
    if (!prompt || isChanged || accepting) return;
    accepting = true;
    errorMsg = null;
    try {
      await store.confirmHostKeyPrompt();
    } catch (err) {
      errorMsg = err instanceof Error ? err.message : String(err);
    } finally {
      accepting = false;
    }
  }

  function handleCancel(): void {
    errorMsg = null;
    store.cancelHostKeyPrompt();
  }

  function handleKeydown(e: KeyboardEvent): void {
    if (!prompt || e.key !== "Escape" || e.defaultPrevented || store.mcpApprovalOpen) return;
    e.preventDefault();
    handleCancel();
  }
</script>

<svelte:window onkeydown={handleKeydown} />

{#if prompt}
  <div
    class="hk-backdrop"
    role="dialog"
    aria-modal="true"
    aria-labelledby="hk-title"
  >
    <div class={["hk-modal", isChanged && "changed"]}>
      <div class="hk-header">
        <div class={["hk-icon", isChanged ? "danger" : "warn"]} aria-hidden="true">
          {#if isChanged}
            <i class="fa-solid fa-triangle-exclamation"></i>
          {:else}
            <i class="fa-solid fa-shield-halved"></i>
          {/if}
        </div>
        <div class="hk-heading">
          <h2 id="hk-title">
            {#if isRevoked}
              Host Key Revoked — Connection Blocked
            {:else if isChanged}
              Host Key Changed — Connection Blocked
            {:else if prompt.is_jump_host}
              Verify Jump Host Key
            {:else}
              Verify SSH Host Key
            {/if}
          </h2>
          <p class="hk-sub">
            {#if isRevoked}
              The key of <strong>{prompt.host}:{prompt.port}</strong> is marked as revoked in <code>known_hosts</code>. Do not connect until its administrator has replaced it.
            {:else if isChanged}
              The remote host identification for <strong>{prompt.host}:{prompt.port}</strong> does not match the key stored in <code>known_hosts</code>. This could indicate a man-in-the-middle attack or a reinstalled server.
            {:else}
              The authenticity of {prompt.is_jump_host ? "jump host" : "host"} <strong>{prompt.host}:{prompt.port}</strong> cannot be established. Confirm the fingerprint before connecting.
            {/if}
          </p>
        </div>
      </div>

      <div class="hk-details">
        <div class="hk-row">
          <span class="hk-label">{prompt.is_jump_host ? "Jump Host" : "Host"}</span>
          <code class="hk-val">{prompt.host}:{prompt.port}</code>
        </div>
        {#if prompt.key_type}
          <div class="hk-row">
            <span class="hk-label">Key Type</span>
            <code class="hk-val">{prompt.key_type}</code>
          </div>
        {/if}
        {#if prompt.fingerprint}
          <div class="hk-row">
            <span class="hk-label">{isChanged ? "Presented Fingerprint" : "SHA-256 Fingerprint"}</span>
            <code class={["hk-val", isChanged && "danger-text"]}>{prompt.fingerprint}</code>
          </div>
        {/if}
        {#if isChanged && prompt.expected_fingerprint}
          <div class="hk-row">
            <span class="hk-label">Expected Fingerprint</span>
            <code class="hk-val">{prompt.expected_fingerprint}</code>
          </div>
        {/if}
      </div>

      {#if isChanged && !isRevoked}
        <p class="hk-note">
          Remove the old entry with <code>{removeCommand}</code> only if you intentionally rebuilt this server.
        </p>
      {/if}

      {#if errorMsg}
        <div class="hk-err" role="alert">{errorMsg}</div>
      {/if}

      <div class="hk-footer">
        <button type="button" class="hk-btn" onclick={handleCancel}>
          {isChanged ? "Close" : "Cancel"}
        </button>
        {#if !isChanged}
          <button
            type="button"
            class="hk-btn primary"
            disabled={accepting}
            onclick={() => void handleAccept()}
          >
            {accepting ? "Saving…" : "Accept & Connect"}
          </button>
        {/if}
      </div>
    </div>
  </div>
{/if}

<style>
  .hk-backdrop {
    position: fixed;
    inset: 0;
    z-index: 260;
    background: rgba(0, 0, 0, 0.62);
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 20px;
  }

  .hk-modal {
    width: 100%;
    max-width: 520px;
    border-radius: 12px;
    background: var(--bg-chrome);
    border: 1px solid var(--border-strong);
    box-shadow: 0 24px 64px rgba(0, 0, 0, 0.55);
    padding: 20px;
    display: flex;
    flex-direction: column;
    gap: 14px;
    color: var(--text-primary);
  }

  .hk-modal.changed {
    border-color: var(--accent-red);
  }

  .hk-header {
    display: flex;
    align-items: flex-start;
    gap: 12px;
  }

  .hk-icon {
    width: 36px;
    height: 36px;
    border-radius: 9px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    font-size: 16px;
    flex-shrink: 0;
  }

  .hk-icon.warn {
    background: rgba(47, 109, 246, 0.16);
    color: var(--accent-blue);
  }

  .hk-icon.danger {
    background: rgba(239, 68, 68, 0.18);
    color: var(--accent-red);
  }

  .hk-heading h2 {
    margin: 0 0 4px;
    font-size: 15px;
    font-weight: 600;
  }

  .hk-sub {
    margin: 0;
    font-size: 12.5px;
    line-height: 1.45;
    color: var(--text-secondary);
  }

  .hk-details {
    background: var(--bg-app);
    border: 1px solid var(--border-subtle);
    border-radius: 8px;
    padding: 10px 12px;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .hk-row {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .hk-label {
    font-size: 10.5px;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    color: var(--text-muted);
  }

  .hk-val {
    font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace;
    font-size: 12px;
    color: var(--text-primary);
    word-break: break-all;
  }

  .hk-val.danger-text {
    color: var(--accent-red);
  }

  .hk-note {
    margin: 0;
    font-size: 12px;
    line-height: 1.45;
    color: var(--text-secondary);
  }

  .hk-err {
    padding: 8px 10px;
    border-radius: 6px;
    background: rgba(239, 68, 68, 0.14);
    border: 1px solid var(--accent-red);
    color: var(--accent-red);
    font-size: 12px;
  }

  .hk-footer {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
    margin-top: 2px;
  }

  .hk-btn {
    height: 32px;
    padding: 0 14px;
    border-radius: 7px;
    border: 1px solid var(--border-strong);
    background: var(--bg-app);
    color: var(--text-primary);
    font-size: 12.5px;
    font-weight: 500;
    cursor: pointer;
  }

  .hk-btn:hover {
    background: var(--bg-hover);
  }

  .hk-btn.primary {
    background: var(--accent-blue);
    border-color: var(--accent-blue);
    color: #ffffff;
  }

  .hk-btn.primary:hover:not(:disabled) {
    background: var(--accent-blue-hover);
  }

  .hk-btn:disabled {
    opacity: 0.5;
    cursor: not-allowed;
  }
</style>
