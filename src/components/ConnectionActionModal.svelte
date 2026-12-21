<script lang="ts">
  import { getSshAgentInfo, readConnectionSessionLogs } from "../lib/api";
  import { store } from "../lib/stores.svelte";
  import type { AvailableKeyFileDto, SessionLogsDto } from "../lib/types";

  const modal = $derived(store.connectionActionModal);
  const conn = $derived(modal?.connection ?? null);

  let busy = $state(false);

  // Rename state
  let renameValue = $state("");

  // Move to Group state
  let targetGroupId = $state("");

  // Duplicate as Range state
  let rangeNameTpl = $state("");
  let rangeHostTpl = $state("");
  let rangeStart = $state(1);
  let rangeEnd = $state(3);

  // Edit Remote File state
  let remoteFilePath = $state("/etc/");

  // Setup Key Auth state
  let availableKeys = $state<AvailableKeyFileDto[]>([]);
  let selectedKeyPath = $state("~/.ssh/id_ed25519");

  // Execute Snippet state
  let snippetFilter = $state("");

  // Run Local Script state
  let localScriptPath = $state("");

  // Session Log state
  let sessionLogs = $state<SessionLogsDto | null>(null);
  let selectedLogIdx = $state(0);
  let logsLoading = $state(false);

  const filteredSnippets = $derived.by(() => {
    const q = snippetFilter.trim().toLowerCase();
    if (!q) return store.snippets;
    return store.snippets.filter(
      (s) =>
        s.name.toLowerCase().includes(q) ||
        s.command.toLowerCase().includes(q) ||
        (s.category ?? "").toLowerCase().includes(q),
    );
  });

  $effect(() => {
    if (!modal) return;
    const c = modal.connection;
    busy = false;
    if (modal.kind === "rename") {
      renameValue = c.name;
    } else if (modal.kind === "move") {
      targetGroupId = c.group_id ?? "";
    } else if (modal.kind === "duplicate_range") {
      rangeNameTpl = `${c.name}-{n}`;
      rangeHostTpl = c.host.replace(/\d+$/, "{n}");
      if (!rangeHostTpl.includes("{n}")) rangeHostTpl = c.host;
      rangeStart = 1;
      rangeEnd = 3;
    } else if (modal.kind === "edit_remote_file") {
      remoteFilePath = "/etc/hosts";
    } else if (modal.kind === "setup_key_auth") {
      selectedKeyPath = c.ssh_key_path || "~/.ssh/id_ed25519";
      void getSshAgentInfo()
        .then((info) => {
          availableKeys = info.available_keys;
          if (!c.ssh_key_path && info.available_keys.length > 0) {
            selectedKeyPath = info.available_keys[0].path;
          }
        })
        .catch(() => {});
    } else if (modal.kind === "execute_snippet") {
      snippetFilter = "";
    } else if (modal.kind === "run_local_script") {
      localScriptPath = "";
    } else if (modal.kind === "session_log") {
      logsLoading = true;
      selectedLogIdx = 0;
      sessionLogs = null;
      void readConnectionSessionLogs(c.id)
        .then((res) => {
          sessionLogs = res;
        })
        .catch((err) => {
          store.showToast(err instanceof Error ? err.message : String(err), "error");
        })
        .finally(() => {
          logsLoading = false;
        });
    }
  });

  function close(): void {
    store.connectionActionModal = null;
  }

  function handleKeydown(e: KeyboardEvent): void {
    if (e.key === "Escape" && modal) {
      e.preventDefault();
      close();
    }
  }

  async function submitRename(e: Event): Promise<void> {
    e.preventDefault();
    if (!conn || !renameValue.trim() || busy) return;
    busy = true;
    const ok = await store.renameConnectionById(conn.id, renameValue);
    busy = false;
    if (ok) close();
  }

  async function submitMove(e: Event): Promise<void> {
    e.preventDefault();
    if (!conn || busy) return;
    busy = true;
    const ok = await store.moveConnectionToGroup(conn.id, targetGroupId || null);
    busy = false;
    if (ok) close();
  }

  async function submitRange(e: Event): Promise<void> {
    e.preventDefault();
    if (!conn || busy) return;
    busy = true;
    const ok = await store.duplicateConnectionRangeById(
      conn.id,
      rangeNameTpl,
      rangeHostTpl,
      Number(rangeStart),
      Number(rangeEnd),
    );
    busy = false;
    if (ok) close();
  }

  async function submitEditRemote(e: Event): Promise<void> {
    e.preventDefault();
    if (!conn || !remoteFilePath.trim() || busy) return;
    busy = true;
    const ok = await store.openConnectionTool(conn, "edit_remote_file", remoteFilePath.trim());
    busy = false;
    if (ok) close();
  }

  async function submitKeySetup(e: Event): Promise<void> {
    e.preventDefault();
    if (!conn || !selectedKeyPath.trim() || busy) return;
    busy = true;
    const ok = await store.openConnectionTool(conn, "setup_key_auth", selectedKeyPath.trim());
    busy = false;
    if (ok) close();
  }

  async function submitLocalScript(e: Event): Promise<void> {
    e.preventDefault();
    if (!conn || !localScriptPath.trim() || busy) return;
    busy = true;
    const ok = await store.openConnectionTool(conn, "run_local_script", localScriptPath.trim());
    busy = false;
    if (ok) close();
  }
</script>

<svelte:window onkeydown={handleKeydown} />

{#if modal && conn}
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="backdrop" onclick={close}>
    <div
      class={["dialog", modal.kind === "session_log" && "wide"]}
      onclick={(e) => e.stopPropagation()}
    >
      {#if modal.kind === "rename"}
        <header class="dlg-head">
          <h3>Rename Connection</h3>
          <button type="button" class="x-btn" onclick={close}>×</button>
        </header>
        <form onsubmit={submitRename} class="dlg-body">
          <label class="fld">
            <span>New name</span>
            <input type="text" bind:value={renameValue} required />
          </label>
          <footer class="dlg-foot">
            <button type="button" class="btn-sec" onclick={close}>Cancel</button>
            <button type="submit" class="btn-pri" disabled={busy || !renameValue.trim()}>
              {busy ? "Renaming…" : "Rename"}
            </button>
          </footer>
        </form>
      {:else if modal.kind === "move"}
        <header class="dlg-head">
          <h3>Move "{conn.name}" to Group</h3>
          <button type="button" class="x-btn" onclick={close}>×</button>
        </header>
        <form onsubmit={submitMove} class="dlg-body">
          <label class="fld">
            <span>Destination group</span>
            <select bind:value={targetGroupId}>
              <option value="">(Root — Ungrouped)</option>
              {#each store.groups as g (g.id)}
                <option value={g.id}>{g.name}</option>
              {/each}
            </select>
          </label>
          <footer class="dlg-foot">
            <button type="button" class="btn-sec" onclick={close}>Cancel</button>
            <button type="submit" class="btn-pri" disabled={busy}>
              {busy ? "Moving…" : "Move"}
            </button>
          </footer>
        </form>
      {:else if modal.kind === "duplicate_range"}
        <header class="dlg-head">
          <h3>Duplicate as Range</h3>
          <button type="button" class="x-btn" onclick={close}>×</button>
        </header>
        <form onsubmit={submitRange} class="dlg-body">
          <p class="hint">Use <code>{"{n}"}</code> where the sequence number should appear.</p>
          <label class="fld">
            <span>Name template</span>
            <input type="text" bind:value={rangeNameTpl} placeholder="web-{`{n}`}" required />
          </label>
          <label class="fld">
            <span>Host template</span>
            <input type="text" bind:value={rangeHostTpl} placeholder="10.0.1.{`{n}`}" required />
          </label>
          <div class="two-col">
            <label class="fld">
              <span>Start</span>
              <input type="number" min="0" max="9999" bind:value={rangeStart} required />
            </label>
            <label class="fld">
              <span>End</span>
              <input type="number" min="0" max="9999" bind:value={rangeEnd} required />
            </label>
          </div>
          <footer class="dlg-foot">
            <button type="button" class="btn-sec" onclick={close}>Cancel</button>
            <button type="submit" class="btn-pri" disabled={busy || rangeStart > rangeEnd}>
              {busy ? "Creating…" : `Create ${Math.max(0, rangeEnd - rangeStart + 1)} Hosts`}
            </button>
          </footer>
        </form>
      {:else if modal.kind === "edit_remote_file"}
        <header class="dlg-head">
          <h3>Edit Remote File — {conn.name}</h3>
          <button type="button" class="x-btn" onclick={close}>×</button>
        </header>
        <form onsubmit={submitEditRemote} class="dlg-body">
          <p class="hint">Opens the remote file interactively with <code>$EDITOR</code> (fallback: <code>nano</code>).</p>
          <label class="fld">
            <span>Remote file path</span>
            <input type="text" bind:value={remoteFilePath} placeholder="/etc/nginx/nginx.conf" required />
          </label>
          <footer class="dlg-foot">
            <button type="button" class="btn-sec" onclick={close}>Cancel</button>
            <button type="submit" class="btn-pri" disabled={busy || !remoteFilePath.trim()}>
              {busy ? "Opening…" : "Open in Terminal"}
            </button>
          </footer>
        </form>
      {:else if modal.kind === "setup_key_auth"}
        <header class="dlg-head">
          <h3>Set Up Key Authentication — {conn.name}</h3>
          <button type="button" class="x-btn" onclick={close}>×</button>
        </header>
        <form onsubmit={submitKeySetup} class="dlg-body">
          <p class="hint">Installs your SSH public key on <code>{conn.host}</code> using <code>ssh-copy-id</code>.</p>
          {#if availableKeys.length > 0}
            <label class="fld">
              <span>Detected key in ~/.ssh/</span>
              <select bind:value={selectedKeyPath}>
                {#each availableKeys as k (k.path)}
                  <option value={k.path}>{k.name} ({k.path})</option>
                {/each}
              </select>
            </label>
          {/if}
          <label class="fld">
            <span>Key file path</span>
            <input type="text" bind:value={selectedKeyPath} placeholder="~/.ssh/id_ed25519" required />
          </label>
          <footer class="dlg-foot">
            <button type="button" class="btn-sec" onclick={close}>Cancel</button>
            <button type="submit" class="btn-pri" disabled={busy || !selectedKeyPath.trim()}>
              {busy ? "Launching…" : "Run ssh-copy-id"}
            </button>
          </footer>
        </form>
      {:else if modal.kind === "execute_snippet"}
        <header class="dlg-head">
          <h3>Execute Snippet on {conn.name}</h3>
          <button type="button" class="x-btn" onclick={close}>×</button>
        </header>
        <div class="dlg-body">
          <input
            type="text"
            class="search-inp"
            placeholder="Filter snippets…"
            bind:value={snippetFilter}
          />
          <div class="pick-list">
            {#if filteredSnippets.length === 0}
              <div class="empty-msg">No snippets available. Add snippets from the Snippets &amp; Scripts panel.</div>
            {:else}
              {#each filteredSnippets as snip (snip.id)}
                <button
                  type="button"
                  class="snip-row"
                  onclick={() => {
                    const target = conn;
                    close();
                    void store.executeSnippetOnConnection(target, snip);
                  }}
                >
                  <strong>{snip.name}</strong>
                  <code>{snip.command}</code>
                </button>
              {/each}
            {/if}
          </div>
        </div>
      {:else if modal.kind === "run_local_script"}
        <header class="dlg-head">
          <h3>Run Local Script on {conn.name}</h3>
          <button type="button" class="x-btn" onclick={close}>×</button>
        </header>
        <form onsubmit={submitLocalScript} class="dlg-body">
          <p class="hint">Reads a local shell script and runs it over SSH on <code>{conn.host}</code>.</p>
          <label class="fld">
            <span>Local script path</span>
            <input type="text" bind:value={localScriptPath} placeholder="/Users/me/scripts/healthcheck.sh" required />
          </label>
          <footer class="dlg-foot">
            <button type="button" class="btn-sec" onclick={close}>Cancel</button>
            <button type="submit" class="btn-pri" disabled={busy || !localScriptPath.trim()}>
              {busy ? "Running…" : "Run Script"}
            </button>
          </footer>
        </form>
      {:else if modal.kind === "session_log"}
        <header class="dlg-head">
          <h3>Session Logs — {conn.name}</h3>
          <button type="button" class="x-btn" onclick={close}>×</button>
        </header>
        <div class="dlg-body">
          {#if logsLoading}
            <div class="empty-msg">Loading session logs…</div>
          {:else if sessionLogs}
            <div class="log-status">
              <span>Directory: <code>{sessionLogs.log_dir}</code></span>
              <span class={["log-badge", sessionLogs.logging_enabled && "on"]}>
                {sessionLogs.logging_enabled ? "Logging Enabled" : "Logging Disabled"}
              </span>
            </div>
            {#if sessionLogs.files.length === 0}
              <div class="empty-msg">
                No log files found for this connection.
                {#if !sessionLogs.logging_enabled}
                  Enable Session Logging in Settings → Local Shell &amp; Logs.
                {/if}
              </div>
            {:else}
              <div class="log-tabs">
                {#each sessionLogs.files as file, idx (file.path)}
                  <button
                    type="button"
                    class={["log-tab", selectedLogIdx === idx && "active"]}
                    onclick={() => (selectedLogIdx = idx)}
                  >
                    {file.filename}
                  </button>
                {/each}
              </div>
              <pre class="log-tail">{sessionLogs.files[selectedLogIdx]?.tail || "(empty log)"}</pre>
            {/if}
          {/if}
          <footer class="dlg-foot">
            <button
              type="button"
              class="btn-sec"
              onclick={() => {
                close();
                store.openSettingsTab();
              }}
            >
              Logging Settings…
            </button>
            <button type="button" class="btn-pri" onclick={close}>Close</button>
          </footer>
        </div>
      {/if}
    </div>
  </div>
{/if}

<style>
  .backdrop {
    position: fixed;
    inset: 0;
    z-index: 110;
    background: rgba(0, 0, 0, 0.58);
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 20px;
  }

  .dialog {
    width: 100%;
    max-width: 440px;
    border-radius: 12px;
    background: var(--bg-surface);
    border: 1px solid var(--border-strong);
    box-shadow: 0 24px 60px rgba(0, 0, 0, 0.65);
    overflow: hidden;
  }

  .dialog.wide {
    max-width: 680px;
  }

  .dlg-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 14px 16px;
    border-bottom: 1px solid var(--border-subtle);
  }

  .dlg-head h3 {
    margin: 0;
    font-size: 14.5px;
    font-weight: 600;
    color: var(--text-primary);
  }

  .x-btn {
    width: 24px;
    height: 24px;
    border-radius: 6px;
    color: var(--text-muted);
    font-size: 16px;
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .x-btn:hover {
    background: var(--bg-hover);
    color: var(--text-primary);
  }

  .dlg-body {
    padding: 16px;
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .hint {
    margin: 0;
    font-size: 12px;
    color: var(--text-secondary);
  }

  .hint code {
    font-family: var(--font-mono);
    font-size: 11.5px;
    background: var(--bg-app);
    padding: 1px 5px;
    border-radius: 4px;
  }

  .fld {
    display: flex;
    flex-direction: column;
    gap: 5px;
  }

  .fld span {
    font-size: 12px;
    font-weight: 500;
    color: var(--text-secondary);
  }

  .fld input,
  .fld select,
  .search-inp {
    height: 33px;
    padding: 0 10px;
    border-radius: 7px;
    background: var(--bg-app);
    border: 1px solid var(--border-strong);
    color: var(--text-primary);
    font-size: 12.5px;
    outline: none;
  }

  .fld input:focus,
  .fld select:focus,
  .search-inp:focus {
    border-color: var(--accent-blue);
  }

  .two-col {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 10px;
  }

  .dlg-foot {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
    margin-top: 4px;
  }

  .btn-sec {
    height: 31px;
    padding: 0 13px;
    border-radius: 7px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-strong);
    color: var(--text-primary);
    font-size: 12.5px;
    font-weight: 500;
  }

  .btn-pri {
    height: 31px;
    padding: 0 14px;
    border-radius: 7px;
    background: var(--accent-blue);
    color: #ffffff;
    font-size: 12.5px;
    font-weight: 500;
  }

  .btn-pri:hover:not(:disabled) {
    background: var(--accent-blue-hover);
  }

  .btn-pri:disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }

  .pick-list {
    max-height: 280px;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .snip-row {
    padding: 9px 11px;
    border-radius: 7px;
    background: var(--bg-app);
    border: 1px solid var(--border-subtle);
    text-align: left;
    display: flex;
    flex-direction: column;
    gap: 3px;
  }

  .snip-row:hover {
    border-color: var(--accent-blue);
    background: var(--bg-hover);
  }

  .snip-row strong {
    font-size: 12.5px;
    color: var(--text-primary);
  }

  .snip-row code {
    font-family: var(--font-mono);
    font-size: 11px;
    color: var(--text-muted);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .empty-msg {
    padding: 18px 12px;
    text-align: center;
    font-size: 12.5px;
    color: var(--text-muted);
    background: var(--bg-app);
    border-radius: 8px;
    border: 1px solid var(--border-subtle);
  }

  .log-status {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    font-size: 11.5px;
    color: var(--text-muted);
  }

  .log-status code {
    font-family: var(--font-mono);
    font-size: 11px;
    color: var(--text-secondary);
  }

  .log-badge {
    padding: 2px 8px;
    border-radius: 99px;
    background: var(--bg-elevated);
    color: var(--text-muted);
    font-weight: 600;
    font-size: 11px;
  }

  .log-badge.on {
    background: rgba(56, 211, 153, 0.16);
    color: var(--status-green);
  }

  .log-tabs {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }

  .log-tab {
    padding: 4px 9px;
    border-radius: 6px;
    background: var(--bg-app);
    border: 1px solid var(--border-subtle);
    font-family: var(--font-mono);
    font-size: 11px;
    color: var(--text-secondary);
  }

  .log-tab.active {
    border-color: var(--accent-blue);
    color: var(--text-primary);
  }

  .log-tail {
    margin: 0;
    padding: 10px 12px;
    max-height: 260px;
    overflow: auto;
    border-radius: 8px;
    background: var(--bg-app);
    border: 1px solid var(--border-subtle);
    font-family: var(--font-mono);
    font-size: 11px;
    line-height: 1.45;
    color: var(--text-secondary);
    white-space: pre-wrap;
    word-break: break-all;
    -webkit-user-select: text;
    user-select: text;
  }
</style>
