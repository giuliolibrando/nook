<script lang="ts">
  import { searchable } from "../lib/searchText";
  import { groupChoices } from "../lib/groupPaths";
  import { rich, tr, trn } from "../lib/i18n.svelte";
  import { getSshAgentInfo, readConnectionSessionLogs } from "../lib/api";
  import { hasSshOptions, store } from "../lib/stores.svelte";
  import type { AvailableKeyFileDto, SessionLogsDto, SshFlags } from "../lib/types";
  import { focusFirstField, modalFocus } from "../lib/modalFocus";

  const modal = $derived(store.connectionActionModal);
  const conn = $derived(modal?.connection ?? null);

  let busy = $state(false);

  // Rename state
  let renameValue = $state("");

  // Move to Group state
  let targetGroupId = $state("");

  // Several connections
  const several = $derived(store.selectedConnections());
  const sharedTags = $derived([...new Set(several.flatMap((c) => c.tags))].sort());
  let newUsername = $state("");
  let newPort = $state<number | null>(null);
  let newTags = $state("");
  let removedTags = $state<string[]>([]);
  const SSH_FLAGS = [
    ["ssh_agent_forwarding", "Agent Forwarding"],
    ["ssh_x11_forwarding", "X11 Forwarding"],
    ["ssh_compression", "Compression"],
  ] as const;
  let newSshFlags = $state<SshFlags>({});
  const withSsh = $derived(several.filter(hasSshOptions).length);
  const nothingToChange = $derived(
    !newUsername.trim() &&
      !newPort &&
      !newTags.trim() &&
      removedTags.length === 0 &&
      Object.keys(newSshFlags).length === 0,
  );

  function setSshFlag(name: keyof SshFlags, value: string): void {
    const { [name]: _, ...others } = newSshFlags;
    newSshFlags = value ? { ...others, [name]: value === "on" } : others;
  }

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
    const q = searchable(snippetFilter.trim());
    if (!q) return store.snippets;
    return store.snippets.filter(
      (s) =>
        searchable(s.name).includes(q) ||
        searchable(s.command).includes(q) ||
        searchable(s.category ?? "").includes(q),
    );
  });

  $effect(() => {
    if (!modal) return;
    const c = modal.connection;
    busy = false;
    if (modal.kind === "rename") {
      renameValue = c.name;
    } else if (modal.kind === "move" || modal.kind === "move_several") {
      targetGroupId = c.group_id ?? "";
    } else if (modal.kind === "change_several") {
      newUsername = "";
      newPort = null;
      newSshFlags = {};
      newTags = "";
      removedTags = [];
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
    if (modal && store.escapesForm(e)) {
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
    const ok =
      modal?.kind === "move_several"
        ? await store.moveConnections(several, targetGroupId || null)
        : await store.moveConnectionToGroup(conn.id, targetGroupId || null);
    busy = false;
    if (ok) close();
  }

  async function submitSeveral(e: Event): Promise<void> {
    e.preventDefault();
    if (busy || nothingToChange) return;
    busy = true;
    const ok = await store.changeConnections(several, {
      username: newUsername.trim() || null,
      port: newPort || null,
      addTags: newTags.split(",").map((t) => t.trim()).filter(Boolean),
      removeTags: removedTags,
      ssh: newSshFlags,
    });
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
  <div class="backdrop" {@attach modalFocus} onclick={close}>
    <div
      class={["dialog", modal.kind === "session_log" && "wide"]}
      {@attach (el) => focusFirstField(() => el.querySelector<HTMLElement>("input, select, textarea"))}
      onclick={(e) => e.stopPropagation()}
    >
      {#if modal.kind === "rename"}
        <header class="dlg-head">
          <h3>{tr("Rename Connection")}</h3>
          <button type="button" class="x-btn" onclick={close}>×</button>
        </header>
        <form onsubmit={submitRename} class="dlg-body">
          <label class="fld">
            <span>{tr("New name")}</span>
            <input type="text" bind:value={renameValue} required />
          </label>
          <footer class="dlg-foot">
            <button type="button" class="btn-sec" onclick={close}>{tr("Cancel")}</button>
            <button type="submit" class="btn-pri" disabled={busy || !renameValue.trim()}>
              {busy ? tr("Renaming…") : tr("Rename")}
            </button>
          </footer>
        </form>
      {:else if modal.kind === "change_several"}
        <header class="dlg-head">
          <h3>{trn(several.length, "Edit {n} connection", "Edit {n} connections")}</h3>
          <button type="button" class="x-btn" onclick={close}>×</button>
        </header>
        <form onsubmit={submitSeveral} class="dlg-body">
          <p class="hint">{tr("Empty fields stay as they are.")}</p>
          <div class="two-col">
            <label class="fld">
              <span>{tr("Username")}</span>
              <input type="text" autocapitalize="off" spellcheck="false" bind:value={newUsername} />
            </label>
            <label class="fld">
              <span>{tr("Port")}</span>
              <input type="number" min="1" max="65535" bind:value={newPort} />
            </label>
          </div>
          <label class="fld">
            <span>{tr("Add tags, separated by commas")}</span>
            <input type="text" bind:value={newTags} />
          </label>
          {#if withSsh > 0}
            <div class="three-col">
              {#each SSH_FLAGS as [name, label] (name)}
                <label class="fld">
                  <span>{tr(label)}</span>
                  <select
                    value={newSshFlags[name] === undefined ? "" : newSshFlags[name] ? "on" : "off"}
                    onchange={(e) => setSshFlag(name, e.currentTarget.value)}
                  >
                    <option value="">{tr("Leave as it is")}</option>
                    <option value="on">{tr("On")}</option>
                    <option value="off">{tr("Off")}</option>
                  </select>
                </label>
              {/each}
            </div>
            {#if withSsh < several.length}
              <p class="hint">{tr("Only the SSH and SFTP connections get these options.")}</p>
            {/if}
          {/if}
          {#if sharedTags.length > 0}
            <div class="fld">
              <span>{tr("Remove tags")}</span>
              <div class="tags">
                {#each sharedTags as tag (tag)}
                  <button
                    type="button"
                    class={["tag", removedTags.includes(tag) && "removed"]}
                    aria-pressed={removedTags.includes(tag)}
                    onclick={() =>
                      (removedTags = removedTags.includes(tag)
                        ? removedTags.filter((t) => t !== tag)
                        : [...removedTags, tag])}>{tag}</button
                  >
                {/each}
              </div>
            </div>
          {/if}
          <footer class="dlg-foot">
            <button type="button" class="btn-sec" onclick={close}>{tr("Cancel")}</button>
            <button type="submit" class="btn-pri" disabled={busy || nothingToChange}>
              {busy ? tr("Saving…") : tr("Save")}
            </button>
          </footer>
        </form>
      {:else if modal.kind === "move" || modal.kind === "move_several"}
        <header class="dlg-head">
          <h3>
            {modal.kind === "move"
              ? tr("Move \"{name}\" to Group", { name: conn.name })
              : trn(several.length, "Move {n} connection to a group", "Move {n} connections to a group")}
          </h3>
          <button type="button" class="x-btn" onclick={close}>×</button>
        </header>
        <form onsubmit={submitMove} class="dlg-body">
          <label class="fld">
            <span>{tr("Destination group")}</span>
            <select bind:value={targetGroupId}>
              <option value="">{tr("(Root — Ungrouped)")}</option>
              {#each groupChoices(store.groups) as [id, path] (id)}
                <option value={id}>{path}</option>
              {/each}
            </select>
          </label>
          <footer class="dlg-foot">
            <button type="button" class="btn-sec" onclick={close}>{tr("Cancel")}</button>
            <button type="submit" class="btn-pri" disabled={busy}>
              {busy ? tr("Moving…") : tr("Move")}
            </button>
          </footer>
        </form>
      {:else if modal.kind === "duplicate_range"}
        <header class="dlg-head">
          <h3>{tr("Duplicate as Range")}</h3>
          <button type="button" class="x-btn" onclick={close}>×</button>
        </header>
        <form onsubmit={submitRange} class="dlg-body">
          <p class="hint">{#each rich("Use <1>{placeholder}</1> where the sequence number should appear.", { placeholder: "{n}" }) as part}{#if part.tag === 1}<code>{part.text}</code>{:else}{part.text}{/if}{/each}</p>
          <label class="fld">
            <span>{tr("Name template")}</span>
            <input type="text" bind:value={rangeNameTpl} placeholder="web-{`{n}`}" required />
          </label>
          <label class="fld">
            <span>{tr("Host template")}</span>
            <input type="text" bind:value={rangeHostTpl} placeholder="10.0.1.{`{n}`}" required />
          </label>
          <div class="two-col">
            <label class="fld">
              <span>{tr("Start")}</span>
              <input type="number" min="0" max="9999" bind:value={rangeStart} required />
            </label>
            <label class="fld">
              <span>{tr("End")}</span>
              <input type="number" min="0" max="9999" bind:value={rangeEnd} required />
            </label>
          </div>
          <footer class="dlg-foot">
            <button type="button" class="btn-sec" onclick={close}>{tr("Cancel")}</button>
            <button type="submit" class="btn-pri" disabled={busy || rangeStart > rangeEnd}>
              {busy ? tr("Creating…") : tr("Create {count} Hosts", { count: Math.max(0, rangeEnd - rangeStart + 1) })}
            </button>
          </footer>
        </form>
      {:else if modal.kind === "edit_remote_file"}
        <header class="dlg-head">
          <h3>{tr("Edit Remote File — {name}", { name: conn.name })}</h3>
          <button type="button" class="x-btn" onclick={close}>×</button>
        </header>
        <form onsubmit={submitEditRemote} class="dlg-body">
          <p class="hint">{#each rich("Opens the remote file interactively with <1>$EDITOR</1> (fallback: <2>nano</2>).") as part}{#if part.tag === 1}<code>{part.text}</code>{:else if part.tag === 2}<code>{part.text}</code>{:else}{part.text}{/if}{/each}</p>
          <label class="fld">
            <span>{tr("Remote file path")}</span>
            <input type="text" bind:value={remoteFilePath} placeholder="/etc/nginx/nginx.conf" required />
          </label>
          <footer class="dlg-foot">
            <button type="button" class="btn-sec" onclick={close}>{tr("Cancel")}</button>
            <button type="submit" class="btn-pri" disabled={busy || !remoteFilePath.trim()}>
              {busy ? tr("Opening…") : tr("Open in Terminal")}
            </button>
          </footer>
        </form>
      {:else if modal.kind === "setup_key_auth"}
        <header class="dlg-head">
          <h3>{tr("Set Up Key Authentication — {name}", { name: conn.name })}</h3>
          <button type="button" class="x-btn" onclick={close}>×</button>
        </header>
        <form onsubmit={submitKeySetup} class="dlg-body">
          <p class="hint">{#each rich("Installs your SSH public key on <1>{host}</1> using <2>ssh-copy-id</2>.", { host: conn.host }) as part}{#if part.tag === 1}<code>{part.text}</code>{:else if part.tag === 2}<code>{part.text}</code>{:else}{part.text}{/if}{/each}</p>
          {#if availableKeys.length > 0}
            <label class="fld">
              <span>{tr("Detected key in ~/.ssh/")}</span>
              <select bind:value={selectedKeyPath}>
                {#each availableKeys as k (k.path)}
                  <option value={k.path}>{k.name} ({k.path})</option>
                {/each}
              </select>
            </label>
          {/if}
          <label class="fld">
            <span>{tr("Key file path")}</span>
            <input type="text" bind:value={selectedKeyPath} placeholder="~/.ssh/id_ed25519" required />
          </label>
          <footer class="dlg-foot">
            <button type="button" class="btn-sec" onclick={close}>{tr("Cancel")}</button>
            <button type="submit" class="btn-pri" disabled={busy || !selectedKeyPath.trim()}>
              {busy ? tr("Launching…") : tr("Run ssh-copy-id")}
            </button>
          </footer>
        </form>
      {:else if modal.kind === "execute_snippet"}
        <header class="dlg-head">
          <h3>{tr("Execute Snippet on {name}", { name: conn.name })}</h3>
          <button type="button" class="x-btn" onclick={close}>×</button>
        </header>
        <div class="dlg-body">
          <input
            type="text"
            class="search-inp"
            placeholder={tr("Filter snippets…")}
            bind:value={snippetFilter}
          />
          <div class="pick-list">
            {#if filteredSnippets.length === 0}
              <div class="empty-msg">{tr("No snippets available. Add snippets from the Snippets & Scripts panel.")}</div>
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
          <h3>{tr("Run Local Script on {name}", { name: conn.name })}</h3>
          <button type="button" class="x-btn" onclick={close}>×</button>
        </header>
        <form onsubmit={submitLocalScript} class="dlg-body">
          <p class="hint">{#each rich("Reads a local shell script and runs it over SSH on <1>{host}</1>.", { host: conn.host }) as part}{#if part.tag === 1}<code>{part.text}</code>{:else}{part.text}{/if}{/each}</p>
          <label class="fld">
            <span>{tr("Local script path")}</span>
            <input type="text" bind:value={localScriptPath} placeholder="/Users/me/scripts/healthcheck.sh" required />
          </label>
          <footer class="dlg-foot">
            <button type="button" class="btn-sec" onclick={close}>{tr("Cancel")}</button>
            <button type="submit" class="btn-pri" disabled={busy || !localScriptPath.trim()}>
              {busy ? tr("Running…") : tr("Run Script")}
            </button>
          </footer>
        </form>
      {:else if modal.kind === "session_log"}
        <header class="dlg-head">
          <h3>{tr("Session Logs — {name}", { name: conn.name })}</h3>
          <button type="button" class="x-btn" onclick={close}>×</button>
        </header>
        <div class="dlg-body">
          {#if logsLoading}
            <div class="empty-msg">{tr("Loading session logs…")}</div>
          {:else if sessionLogs}
            <div class="log-status">
              <span>{#each rich("Directory: <1>{log_dir}</1>", { log_dir: sessionLogs.log_dir }) as part}{#if part.tag === 1}<code>{part.text}</code>{:else}{part.text}{/if}{/each}</span>
              <span class={["log-badge", sessionLogs.logging_enabled && "on"]}>
                {sessionLogs.logging_enabled ? tr("Logging Enabled") : tr("Logging Disabled")}
              </span>
            </div>
            {#if sessionLogs.files.length === 0}
              <div class="empty-msg">
                {tr("No log files found for this connection.")}
                {#if !sessionLogs.logging_enabled}
                  {tr("Enable Session Logging in Settings → Local Shell & Logs.")}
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
              <pre class="log-tail">{sessionLogs.files[selectedLogIdx]?.tail || tr("(empty log)")}</pre>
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
              {tr("Logging Settings…")}
            </button>
            <button type="button" class="btn-pri" onclick={close}>{tr("Close")}</button>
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

  .tags {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }

  .tag {
    padding: 3px 9px;
    border-radius: 6px;
    border: 1px solid var(--border-strong);
    color: var(--text-primary);
    font-size: 12px;
  }

  .tag.removed {
    color: var(--status-red);
    border-color: var(--status-red);
    text-decoration: line-through;
  }

  .three-col {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(130px, 1fr));
    align-items: end;
    gap: 10px;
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
