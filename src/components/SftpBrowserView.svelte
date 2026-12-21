<script lang="ts">
  import { onMount } from "svelte";
  import {
    sftpDeleteLocal,
    sftpDeleteRemote,
    sftpDownload,
    sftpListLocal,
    sftpListRemote,
    sftpMkdirLocal,
    sftpMkdirRemote,
    sftpRenameLocal,
    sftpRenameRemote,
    sftpUpload,
  } from "../lib/api";
  import { store } from "../lib/stores.svelte";
  import type { AppTab, DirListingDto, FileEntryDto } from "../lib/types";

  let {
    tab,
    visible,
  }: {
    tab: AppTab;
    visible: boolean;
  } = $props();

  const conn = $derived(
    tab.connectionId ? store.connections.find((c) => c.id === tab.connectionId) ?? null : null,
  );

  let showHidden = $state(false);
  let transferBusy = $state(false);
  let transferNote = $state<string | null>(null);

  // Local pane state
  let localListing = $state<DirListingDto | null>(null);
  let localPathInput = $state("");
  let localFilter = $state("");
  let localLoading = $state(false);
  let localError = $state<string | null>(null);
  let selectedLocal = $state<FileEntryDto | null>(null);

  // Remote pane state
  let remoteListing = $state<DirListingDto | null>(null);
  let remotePathInput = $state("");
  let remoteFilter = $state("");
  let remoteLoading = $state(false);
  let remoteError = $state<string | null>(null);
  let selectedRemote = $state<FileEntryDto | null>(null);

  // Inline modal prompt for Mkdir / Rename
  let inlinePrompt = $state<{
    side: "local" | "remote";
    mode: "mkdir" | "rename";
    label: string;
    value: string;
    originalPath?: string;
  } | null>(null);

  const visibleLocalEntries = $derived.by(() => {
    const entries = localListing?.entries ?? [];
    const q = localFilter.trim().toLowerCase();
    return entries.filter((e) => {
      if (!showHidden && e.name.startsWith(".")) return false;
      if (q && !e.name.toLowerCase().includes(q)) return false;
      return true;
    });
  });

  const visibleRemoteEntries = $derived.by(() => {
    const entries = remoteListing?.entries ?? [];
    const q = remoteFilter.trim().toLowerCase();
    return entries.filter((e) => {
      if (!showHidden && e.name.startsWith(".")) return false;
      if (q && !e.name.toLowerCase().includes(q)) return false;
      return true;
    });
  });

  function formatSize(bytes: number, isDir: boolean): string {
    if (isDir) return "—";
    if (bytes < 1024) return `${bytes} B`;
    if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
    if (bytes < 1024 * 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
    return `${(bytes / (1024 * 1024 * 1024)).toFixed(2)} GB`;
  }

  function joinPath(dir: string, name: string): string {
    if (dir === "/") return `/${name}`;
    return `${dir.replace(/\/+$/, "")}/${name}`;
  }

  async function refreshLocal(path: string | null = localListing?.path ?? null): Promise<void> {
    localLoading = true;
    localError = null;
    try {
      const res = await sftpListLocal(path);
      localListing = res;
      localPathInput = res.path;
      selectedLocal = null;
    } catch (err) {
      localError = err instanceof Error ? err.message : String(err);
    } finally {
      localLoading = false;
    }
  }

  async function refreshRemote(path: string | null = remoteListing?.path ?? null): Promise<void> {
    if (!tab.connectionId) return;
    remoteLoading = true;
    remoteError = null;
    try {
      const res = await sftpListRemote(tab.connectionId, path);
      remoteListing = res;
      remotePathInput = res.path;
      selectedRemote = null;
    } catch (err) {
      remoteError = err instanceof Error ? err.message : String(err);
    } finally {
      remoteLoading = false;
    }
  }

  async function handleUpload(): Promise<void> {
    if (!tab.connectionId || !selectedLocal || !remoteListing || transferBusy) return;
    transferBusy = true;
    transferNote = `Uploading ${selectedLocal.name} → ${remoteListing.path}…`;
    try {
      const dest = await sftpUpload(
        tab.connectionId,
        selectedLocal.path,
        remoteListing.path,
        selectedLocal.is_dir,
      );
      store.showToast(`Uploaded to ${dest}`);
      await refreshRemote(remoteListing.path);
    } catch (err) {
      store.showToast(err instanceof Error ? err.message : String(err), "error");
    } finally {
      transferBusy = false;
      transferNote = null;
    }
  }

  async function handleDownload(): Promise<void> {
    if (!tab.connectionId || !selectedRemote || !localListing || transferBusy) return;
    transferBusy = true;
    transferNote = `Downloading ${selectedRemote.name} → ${localListing.path}…`;
    try {
      const dest = await sftpDownload(
        tab.connectionId,
        selectedRemote.path,
        localListing.path,
        selectedRemote.is_dir,
      );
      store.showToast(`Downloaded to ${dest}`);
      await refreshLocal(localListing.path);
    } catch (err) {
      store.showToast(err instanceof Error ? err.message : String(err), "error");
    } finally {
      transferBusy = false;
      transferNote = null;
    }
  }

  async function handleDelete(side: "local" | "remote"): Promise<void> {
    if (transferBusy) return;
    const entry = side === "local" ? selectedLocal : selectedRemote;
    if (!entry) return;

    transferBusy = true;
    transferNote = `Deleting ${entry.name}…`;
    try {
      if (side === "local") {
        await sftpDeleteLocal(entry.path);
        store.showToast(`Deleted local "${entry.name}"`);
        await refreshLocal();
      } else if (tab.connectionId) {
        await sftpDeleteRemote(tab.connectionId, entry.path, entry.is_dir);
        store.showToast(`Deleted remote "${entry.name}"`);
        await refreshRemote();
      }
    } catch (err) {
      store.showToast(err instanceof Error ? err.message : String(err), "error");
    } finally {
      transferBusy = false;
      transferNote = null;
    }
  }

  function openMkdir(side: "local" | "remote"): void {
    inlinePrompt = {
      side,
      mode: "mkdir",
      label: side === "local" ? "New local folder name" : "New remote folder name",
      value: "",
    };
  }

  function openRename(side: "local" | "remote"): void {
    const entry = side === "local" ? selectedLocal : selectedRemote;
    if (!entry) return;
    inlinePrompt = {
      side,
      mode: "rename",
      label: `Rename "${entry.name}" to`,
      value: entry.name,
      originalPath: entry.path,
    };
  }

  async function submitPrompt(e: Event): Promise<void> {
    e.preventDefault();
    if (!inlinePrompt || !inlinePrompt.value.trim() || transferBusy) return;
    const prompt = inlinePrompt;
    const name = prompt.value.trim();
    inlinePrompt = null;

    transferBusy = true;
    try {
      if (prompt.side === "local" && localListing) {
        const target = joinPath(localListing.path, name);
        if (prompt.mode === "mkdir") {
          await sftpMkdirLocal(target);
          store.showToast(`Created folder "${name}"`);
        } else if (prompt.originalPath) {
          await sftpRenameLocal(prompt.originalPath, target);
          store.showToast(`Renamed to "${name}"`);
        }
        await refreshLocal();
      } else if (prompt.side === "remote" && remoteListing && tab.connectionId) {
        const target = joinPath(remoteListing.path, name);
        if (prompt.mode === "mkdir") {
          await sftpMkdirRemote(tab.connectionId, target);
          store.showToast(`Created remote folder "${name}"`);
        } else if (prompt.originalPath) {
          await sftpRenameRemote(tab.connectionId, prompt.originalPath, target);
          store.showToast(`Renamed remote item to "${name}"`);
        }
        await refreshRemote();
      }
    } catch (err) {
      store.showToast(err instanceof Error ? err.message : String(err), "error");
    } finally {
      transferBusy = false;
    }
  }

  onMount(() => {
    void Promise.all([refreshLocal(null), refreshRemote(null)]);
  });
</script>

<div class={["sftp-root", !visible && "hidden"]}>
  <header class="sftp-topbar">
    <div class="host-info">
      <span class="proto-pill">SFTP</span>
      <strong>{conn?.name ?? tab.title}</strong>
      <span class="host-sub">{tab.commandPreview ?? ""}</span>
    </div>

    <div class="top-actions">
      {#if transferNote}
        <span class="transfer-pill">{transferNote}</span>
      {/if}

      <button
        class={["tb-btn", showHidden && "active"]}
        title="Show hidden dot-files"
        onclick={() => (showHidden = !showHidden)}
      >
        {showHidden ? "Hidden: On" : "Hidden: Off"}
      </button>

      {#if conn && conn.protocol === "ssh"}
        <button
          class="tb-btn"
          title="Open SSH terminal to this host"
          onclick={() => void store.openConnection(conn)}
        >
          SSH Terminal
        </button>
      {/if}

      <button
        class="tb-btn"
        title="Refresh both panes"
        onclick={() => void Promise.all([refreshLocal(), refreshRemote()])}
      >
        Refresh Both
      </button>
    </div>
  </header>

  {#if inlinePrompt}
    <form class="inline-prompt" onsubmit={submitPrompt}>
      <span class="prompt-label">{inlinePrompt.label}:</span>
      <input
        type="text"
        bind:value={inlinePrompt.value}
        placeholder="folder-name"
        onkeydown={(e) => {
          if (e.key === "Escape") inlinePrompt = null;
        }}
      />
      <button type="submit" class="tb-btn primary">Apply</button>
      <button type="button" class="tb-btn" onclick={() => (inlinePrompt = null)}>Cancel</button>
    </form>
  {/if}

  <div class="dual-panes">
    <!-- LOCAL PANE -->
    <section class="pane">
      <div class="pane-header">
        <span class="pane-label">LOCAL</span>
        <form
          class="path-form"
          onsubmit={(e) => {
            e.preventDefault();
            void refreshLocal(localPathInput);
          }}
        >
          <button
            type="button"
            class="mini-btn"
            title="Parent directory"
            disabled={!localListing?.parent}
            onclick={() => localListing?.parent && void refreshLocal(localListing.parent)}
          >
            ↑
          </button>
          <input type="text" class="path-input" bind:value={localPathInput} />
          <button
            type="button"
            class="mini-btn"
            title="New folder"
            onclick={() => openMkdir("local")}
          >
            +Dir
          </button>
          <button
            type="button"
            class="mini-btn"
            title="Refresh local"
            onclick={() => void refreshLocal()}
          >
            ↻
          </button>
        </form>
      </div>

      <div class="pane-actions">
        <input
          type="search"
          class="filter-input"
          placeholder="Filter local files…"
          bind:value={localFilter}
        />
        <button
          class="act-btn primary"
          disabled={!selectedLocal || !remoteListing || transferBusy}
          onclick={() => void handleUpload()}
          title="Upload selected item to remote directory"
        >
          Upload →
        </button>
        <button
          class="act-btn"
          disabled={!selectedLocal || transferBusy}
          onclick={() => openRename("local")}
        >
          Rename
        </button>
        <button
          class="act-btn danger"
          disabled={!selectedLocal || transferBusy}
          onclick={() => void handleDelete("local")}
        >
          Delete
        </button>
      </div>

      <div class="table-wrap">
        {#if localError}
          <div class="pane-msg error">{localError}</div>
        {:else if localLoading && !localListing}
          <div class="pane-msg">Loading local directory…</div>
        {:else if visibleLocalEntries.length === 0}
          <div class="pane-msg">Empty folder</div>
        {:else}
          <table>
            <thead>
              <tr>
                <th>Name</th>
                <th class="num">Size</th>
                <th>Modified</th>
                <th>Perms</th>
              </tr>
            </thead>
            <tbody>
              {#each visibleLocalEntries as entry (entry.path)}
                <tr
                  class={[selectedLocal?.path === entry.path && "selected"]}
                  onclick={() => (selectedLocal = entry)}
                  ondblclick={() => {
                    if (entry.is_dir) void refreshLocal(entry.path);
                  }}
                >
                  <td class="name-cell" title={entry.path}>
                    <span class={["entry-badge", entry.is_dir ? "dir" : "file"]}>
                      {entry.is_dir ? "D" : entry.is_symlink ? "L" : "F"}
                    </span>
                    <span class="entry-name">{entry.name}</span>
                  </td>
                  <td class="num mono">{formatSize(entry.size, entry.is_dir)}</td>
                  <td class="mono muted">{entry.modified}</td>
                  <td class="mono muted">{entry.permissions}</td>
                </tr>
              {/each}
            </tbody>
          </table>
        {/if}
      </div>
    </section>

    <!-- REMOTE PANE -->
    <section class="pane">
      <div class="pane-header">
        <span class="pane-label remote">REMOTE</span>
        <form
          class="path-form"
          onsubmit={(e) => {
            e.preventDefault();
            void refreshRemote(remotePathInput);
          }}
        >
          <button
            type="button"
            class="mini-btn"
            title="Parent directory"
            disabled={!remoteListing?.parent}
            onclick={() => remoteListing?.parent && void refreshRemote(remoteListing.parent)}
          >
            ↑
          </button>
          <input type="text" class="path-input" bind:value={remotePathInput} />
          <button
            type="button"
            class="mini-btn"
            title="New remote folder"
            disabled={!remoteListing}
            onclick={() => openMkdir("remote")}
          >
            +Dir
          </button>
          <button
            type="button"
            class="mini-btn"
            title="Refresh remote"
            onclick={() => void refreshRemote()}
          >
            ↻
          </button>
        </form>
      </div>

      <div class="pane-actions">
        <input
          type="search"
          class="filter-input"
          placeholder="Filter remote files…"
          bind:value={remoteFilter}
        />
        <button
          class="act-btn primary"
          disabled={!selectedRemote || !localListing || transferBusy}
          onclick={() => void handleDownload()}
          title="Download selected item to local directory"
        >
          ← Download
        </button>
        <button
          class="act-btn"
          disabled={!selectedRemote || transferBusy}
          onclick={() => openRename("remote")}
        >
          Rename
        </button>
        <button
          class="act-btn danger"
          disabled={!selectedRemote || transferBusy}
          onclick={() => void handleDelete("remote")}
        >
          Delete
        </button>
      </div>

      <div class="table-wrap">
        {#if remoteError}
          <div class="pane-msg error">
            <strong>SFTP connection error</strong>
            <span>{remoteError}</span>
            <button class="act-btn" onclick={() => void refreshRemote(null)}>Retry</button>
          </div>
        {:else if remoteLoading && !remoteListing}
          <div class="pane-msg">Connecting via SFTP…</div>
        {:else if visibleRemoteEntries.length === 0}
          <div class="pane-msg">Empty directory</div>
        {:else}
          <table>
            <thead>
              <tr>
                <th>Name</th>
                <th class="num">Size</th>
                <th>Modified</th>
                <th>Perms</th>
              </tr>
            </thead>
            <tbody>
              {#each visibleRemoteEntries as entry (entry.path)}
                <tr
                  class={[selectedRemote?.path === entry.path && "selected"]}
                  onclick={() => (selectedRemote = entry)}
                  ondblclick={() => {
                    if (entry.is_dir) void refreshRemote(entry.path);
                  }}
                >
                  <td class="name-cell" title={entry.path}>
                    <span class={["entry-badge", entry.is_dir ? "dir" : "file"]}>
                      {entry.is_dir ? "D" : entry.is_symlink ? "L" : "F"}
                    </span>
                    <span class="entry-name">{entry.name}</span>
                  </td>
                  <td class="num mono">{formatSize(entry.size, entry.is_dir)}</td>
                  <td class="mono muted">{entry.modified}</td>
                  <td class="mono muted">{entry.permissions}</td>
                </tr>
              {/each}
            </tbody>
          </table>
        {/if}
      </div>
    </section>
  </div>
</div>

<style>
  .sftp-root {
    flex: 1;
    display: flex;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
    background: var(--bg-app);
  }

  .sftp-root.hidden {
    display: none;
  }

  .sftp-topbar {
    height: 40px;
    padding: 0 12px;
    background: var(--bg-chrome);
    border-bottom: 1px solid var(--border-subtle);
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    flex-shrink: 0;
  }

  .host-info {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
  }

  .host-info strong {
    font-size: 13px;
    font-weight: 600;
    white-space: nowrap;
  }

  .host-sub {
    font-size: 11.5px;
    font-family: var(--font-mono);
    color: var(--text-muted);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .proto-pill {
    font-size: 10px;
    font-weight: 700;
    padding: 2px 6px;
    border-radius: 5px;
    background: rgba(56, 211, 153, 0.16);
    color: var(--status-green);
    letter-spacing: 0.04em;
  }

  .top-actions {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-shrink: 0;
  }

  .transfer-pill {
    font-size: 11.5px;
    color: #93c5fd;
    background: rgba(47, 109, 246, 0.16);
    padding: 3px 9px;
    border-radius: 99px;
  }

  .tb-btn {
    height: 26px;
    padding: 0 9px;
    border-radius: 6px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
    font-size: 11.5px;
    font-weight: 500;
  }

  .tb-btn:hover {
    background: var(--bg-elevated);
    color: var(--text-primary);
  }

  .tb-btn.active,
  .tb-btn.primary {
    background: rgba(47, 109, 246, 0.22);
    border-color: var(--accent-blue);
    color: #fff;
  }

  .inline-prompt {
    padding: 8px 12px;
    background: #1a1a20;
    border-bottom: 1px solid var(--border-strong);
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .prompt-label {
    font-size: 12px;
    color: var(--text-secondary);
  }

  .inline-prompt input {
    width: 240px;
    height: 28px;
    padding: 0 9px;
    border-radius: 6px;
    background: var(--bg-app);
    border: 1px solid var(--border-strong);
    color: var(--text-primary);
    font-size: 12.5px;
    outline: none;
  }

  .inline-prompt input:focus {
    border-color: var(--accent-blue);
  }

  .dual-panes {
    flex: 1;
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    min-height: 0;
  }

  .pane {
    display: flex;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
    border-right: 1px solid var(--border-subtle);
  }

  .pane:last-child {
    border-right: none;
  }

  .pane-header {
    padding: 8px 10px 6px;
    display: flex;
    align-items: center;
    gap: 8px;
    border-bottom: 1px solid var(--border-subtle);
    background: var(--bg-surface);
  }

  .pane-label {
    font-size: 10px;
    font-weight: 700;
    letter-spacing: 0.05em;
    padding: 2px 6px;
    border-radius: 4px;
    background: rgba(255, 255, 255, 0.08);
    color: var(--text-secondary);
    flex-shrink: 0;
  }

  .pane-label.remote {
    background: rgba(47, 109, 246, 0.2);
    color: #93c5fd;
  }

  .path-form {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 4px;
  }

  .path-input {
    flex: 1;
    min-width: 0;
    height: 26px;
    padding: 0 8px;
    border-radius: 5px;
    background: var(--bg-app);
    border: 1px solid var(--border-subtle);
    color: var(--text-primary);
    font-family: var(--font-mono);
    font-size: 11.5px;
    outline: none;
  }

  .path-input:focus {
    border-color: var(--accent-blue);
  }

  .mini-btn {
    height: 26px;
    padding: 0 7px;
    border-radius: 5px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
    font-size: 11px;
    flex-shrink: 0;
  }

  .mini-btn:hover:not(:disabled) {
    color: var(--text-primary);
    border-color: var(--border-strong);
  }

  .mini-btn:disabled {
    opacity: 0.4;
    cursor: not-allowed;
  }

  .pane-actions {
    padding: 6px 10px;
    display: flex;
    align-items: center;
    gap: 6px;
    border-bottom: 1px solid var(--border-subtle);
    background: #141418;
  }

  .filter-input {
    flex: 1;
    min-width: 80px;
    height: 26px;
    padding: 0 8px;
    border-radius: 5px;
    background: var(--bg-app);
    border: 1px solid var(--border-subtle);
    color: var(--text-primary);
    font-size: 11.5px;
    outline: none;
  }

  .filter-input:focus {
    border-color: var(--accent-blue);
  }

  .act-btn {
    height: 26px;
    padding: 0 9px;
    border-radius: 5px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-subtle);
    color: var(--text-primary);
    font-size: 11.5px;
    font-weight: 500;
    white-space: nowrap;
  }

  .act-btn.primary {
    background: var(--accent-blue);
    border-color: var(--accent-blue);
    color: #fff;
  }

  .act-btn.danger {
    color: #fca5a5;
  }

  .act-btn:disabled {
    opacity: 0.42;
    cursor: not-allowed;
  }

  .table-wrap {
    flex: 1;
    overflow: auto;
    min-height: 0;
  }

  table {
    width: 100%;
    border-collapse: collapse;
    font-size: 12px;
  }

  thead th {
    position: sticky;
    top: 0;
    background: #15151a;
    color: var(--text-muted);
    font-weight: 600;
    font-size: 11px;
    text-align: left;
    padding: 6px 10px;
    border-bottom: 1px solid var(--border-subtle);
  }

  tbody tr {
    cursor: pointer;
    border-bottom: 1px solid rgba(255, 255, 255, 0.03);
  }

  tbody tr:hover {
    background: var(--bg-hover);
  }

  tbody tr.selected {
    background: rgba(47, 109, 246, 0.2);
  }

  td {
    padding: 5px 10px;
    white-space: nowrap;
  }

  .name-cell {
    display: flex;
    align-items: center;
    gap: 7px;
    max-width: 260px;
  }

  .entry-name {
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .entry-badge {
    width: 17px;
    height: 17px;
    border-radius: 4px;
    font-size: 10px;
    font-weight: 700;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }

  .entry-badge.dir {
    background: rgba(245, 185, 66, 0.16);
    color: #fcd34d;
  }

  .entry-badge.file {
    background: rgba(255, 255, 255, 0.07);
    color: var(--text-secondary);
  }

  .num {
    text-align: right;
  }

  .mono {
    font-family: var(--font-mono);
    font-size: 11px;
  }

  .muted {
    color: var(--text-muted);
  }

  .pane-msg {
    padding: 28px 18px;
    color: var(--text-muted);
    font-size: 12.5px;
    display: flex;
    flex-direction: column;
    align-items: center;
    text-align: center;
    gap: 8px;
  }

  .pane-msg.error {
    color: #fca5a5;
  }
</style>
