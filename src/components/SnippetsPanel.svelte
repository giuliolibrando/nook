<script lang="ts">
  import { store } from "../lib/stores.svelte";
  import type { SnippetDto } from "../lib/types";

  const DEFAULT_FOLDER = "General";
  const STORAGE_KEY = "nook.snippetFolders";

  function loadStoredFolders(): string[] {
    try {
      const raw = typeof localStorage !== "undefined" ? localStorage.getItem(STORAGE_KEY) : null;
      if (!raw) return [];
      const parsed = JSON.parse(raw);
      return Array.isArray(parsed) ? parsed.filter((x): x is string => typeof x === "string") : [];
    } catch {
      return [];
    }
  }

  function saveStoredFolders(folders: string[]): void {
    try {
      if (typeof localStorage !== "undefined") {
        localStorage.setItem(STORAGE_KEY, JSON.stringify(folders));
      }
    } catch {
      // Ignore storage quota errors.
    }
  }

  let query = $state("");
  let editorOpen = $state(false);
  let folderEditorOpen = $state(false);
  let newFolderName = $state("");
  let customFolders = $state<string[]>(loadStoredFolders());
  let collapsedFolders = $state<Record<string, boolean>>({});
  let folderMenu = $state<{ x: number; y: number; folder: string } | null>(null);
  let renamingFolder = $state<string | null>(null);
  let renameFolderValue = $state("");

  let editingId = $state<string | null>(null);
  let name = $state("");
  let category = $state("");
  let creatingInlineFolder = $state(false);
  let command = $state("");
  let description = $state("");
  let busy = $state(false);

  const allFolders = $derived.by(() => {
    const set = new Set<string>(customFolders);
    for (const s of store.snippets) {
      const cat = s.category?.trim();
      if (cat) set.add(cat);
    }
    return Array.from(set).sort((a, b) => a.localeCompare(b));
  });

  const filtered = $derived.by(() => {
    const q = query.trim().toLowerCase();
    if (!q) return store.snippets;
    return store.snippets.filter(
      (s) =>
        s.name.toLowerCase().includes(q) ||
        s.command.toLowerCase().includes(q) ||
        (s.category?.toLowerCase().includes(q) ?? false) ||
        (s.description?.toLowerCase().includes(q) ?? false),
    );
  });

  const groupedFolders = $derived.by(() => {
    const map = new Map<string, SnippetDto[]>();
    if (!query.trim()) {
      for (const f of customFolders) {
        if (!map.has(f)) map.set(f, []);
      }
    }
    for (const s of filtered) {
      const folder = s.category?.trim() || DEFAULT_FOLDER;
      const list = map.get(folder) ?? [];
      list.push(s);
      map.set(folder, list);
    }
    return Array.from(map.entries())
      .map(([folder, items]) => ({ folder, items }))
      .sort((a, b) => {
        if (a.folder === DEFAULT_FOLDER) return 1;
        if (b.folder === DEFAULT_FOLDER) return -1;
        return a.folder.localeCompare(b.folder);
      });
  });

  function isFolderOpen(folder: string): boolean {
    if (query.trim().length > 0) return true;
    return !collapsedFolders[folder];
  }

  function toggleFolder(folder: string): void {
    collapsedFolders = {
      ...collapsedFolders,
      [folder]: !collapsedFolders[folder],
    };
  }

  function startNew(prefillFolder = ""): void {
    editingId = null;
    name = "";
    category = prefillFolder;
    creatingInlineFolder = false;
    command = "";
    description = "";
    folderEditorOpen = false;
    editorOpen = true;
  }

  function startEdit(s: SnippetDto): void {
    editingId = s.id;
    name = s.name;
    category = s.category ?? "";
    creatingInlineFolder = false;
    command = s.command;
    description = s.description ?? "";
    folderEditorOpen = false;
    editorOpen = true;
  }

  function createFolder(e: Event): void {
    e.preventDefault();
    const trimmed = newFolderName.trim();
    if (!trimmed) return;
    if (!customFolders.includes(trimmed)) {
      customFolders = [...customFolders, trimmed];
      saveStoredFolders(customFolders);
    }
    collapsedFolders = { ...collapsedFolders, [trimmed]: false };
    newFolderName = "";
    folderEditorOpen = false;
    store.showToast(`Folder "${trimmed}" created`);
  }

  function openFolderMenu(e: MouseEvent, folder: string): void {
    e.preventDefault();
    e.stopPropagation();
    store.contextMenu = null;
    store.groupContextMenu = null;
    store.tabContextMenu = null;
    const vw = typeof window !== "undefined" ? window.innerWidth : 1280;
    const vh = typeof window !== "undefined" ? window.innerHeight : 800;
    const x = Math.min(Math.max(8, e.clientX), Math.max(8, vw - 180));
    const y = Math.min(Math.max(8, e.clientY), Math.max(8, vh - 96));
    folderMenu = { x, y, folder };
  }

  function startRenameFolder(folder: string): void {
    folderMenu = null;
    renamingFolder = folder;
    renameFolderValue = folder === DEFAULT_FOLDER ? "" : folder;
  }

  async function commitRenameFolder(): Promise<void> {
    const oldFolder = renamingFolder;
    const nextName = renameFolderValue.trim();
    renamingFolder = null;
    renameFolderValue = "";
    if (!oldFolder || !nextName || nextName === oldFolder) return;

    if (customFolders.includes(oldFolder)) {
      customFolders = Array.from(
        new Set(customFolders.map((f) => (f === oldFolder ? nextName : f))),
      );
      saveStoredFolders(customFolders);
    } else if (!customFolders.includes(nextName)) {
      customFolders = [...customFolders, nextName];
      saveStoredFolders(customFolders);
    }

    const targets = store.snippets.filter(
      (s) => (s.category?.trim() || DEFAULT_FOLDER) === oldFolder,
    );
    for (const s of targets) {
      await store.persistSnippet({
        id: s.id,
        name: s.name,
        command: s.command,
        category: nextName,
        description: s.description,
        tags: s.tags,
        confirm_before_run: s.confirm_before_run,
      });
    }
    collapsedFolders = { ...collapsedFolders, [nextName]: false };
    store.showToast(`Folder renamed to "${nextName}"`);
  }

  async function deleteFolder(folder: string): Promise<void> {
    folderMenu = null;
    if (folder === DEFAULT_FOLDER) return;

    customFolders = customFolders.filter((f) => f !== folder);
    saveStoredFolders(customFolders);

    const targets = store.snippets.filter((s) => (s.category?.trim() ?? "") === folder);
    for (const s of targets) {
      await store.persistSnippet({
        id: s.id,
        name: s.name,
        command: s.command,
        category: null,
        description: s.description,
        tags: s.tags,
        confirm_before_run: s.confirm_before_run,
      });
    }
    store.showToast(
      targets.length > 0
        ? `Folder "${folder}" deleted (${targets.length} snippet${targets.length === 1 ? "" : "s"} moved to ${DEFAULT_FOLDER})`
        : `Folder "${folder}" deleted`,
    );
  }

  async function save(e: Event): Promise<void> {
    e.preventDefault();
    if (!name.trim() || !command.trim() || busy) return;
    busy = true;
    const folderVal = category.trim() || null;
    const ok = await store.persistSnippet({
      id: editingId,
      name: name.trim(),
      command: command.trim(),
      category: folderVal,
      description: description.trim() || null,
      tags: [],
      confirm_before_run: false,
    });
    busy = false;
    if (ok) {
      if (folderVal) {
        collapsedFolders = { ...collapsedFolders, [folderVal]: false };
      }
      editorOpen = false;
      creatingInlineFolder = false;
    }
  }
</script>

<svelte:window
  onclick={() => {
    if (folderMenu) folderMenu = null;
  }}
  onkeydown={(e) => {
    if (e.key === "Escape") {
      if (folderMenu) folderMenu = null;
      if (renamingFolder) renamingFolder = null;
    }
  }}
/>

<div class="panel">
  <div class="panel-header">
    <span class="panel-title">Snippets &amp; Scripts</span>
    <div class="header-actions">
      <button
        type="button"
        class="hdr-btn"
        onclick={() => startNew()}
        title="New Snippet"
      >
        <svg viewBox="0 0 16 16" width="11" height="11" fill="none" stroke="currentColor" stroke-width="1.8">
          <path d="M8 3.2v9.6M3.2 8h9.6" stroke-linecap="round" />
        </svg>
        <span>Snippet</span>
      </button>
      <button
        type="button"
        class={["hdr-btn", folderEditorOpen && "active"]}
        onclick={() => {
          editorOpen = false;
          folderEditorOpen = !folderEditorOpen;
        }}
        title="New Folder"
      >
        <svg viewBox="0 0 16 16" width="12" height="12" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linejoin="round">
          <path d="M2 4.3A1.2 1.2 0 0 1 3.2 3.1h3l1.3 1.3h5.3A1.2 1.2 0 0 1 14 5.6v6.2a1.2 1.2 0 0 1-1.2 1.2H3.2A1.2 1.2 0 0 1 2 11.8V4.3Z" />
        </svg>
        <span>Folder</span>
      </button>
    </div>
  </div>

  <div class="search-wrap">
    <div class="search-box">
      <input type="text" placeholder="Filter snippets..." bind:value={query} />
      {#if query}
        <button type="button" class="clear-x" aria-label="Clear filter" onclick={() => (query = "")}>
          ×
        </button>
      {:else}
        <svg class="search-ico" viewBox="0 0 16 16" width="13" height="13" fill="none" stroke="currentColor" stroke-width="1.5">
          <circle cx="7.2" cy="7.2" r="4.6" />
          <path d="M10.8 10.8 14 14" stroke-linecap="round" />
        </svg>
      {/if}
    </div>
  </div>

  {#if folderEditorOpen}
    <form class="editor folder-form" onsubmit={createFolder}>
      <span class="field-lbl">New Folder Name</span>
      <input
        type="text"
        placeholder="e.g. Docker & Containers"
        bind:value={newFolderName}
        required
      />
      <div class="editor-actions">
        <button type="button" class="btn-ghost" onclick={() => (folderEditorOpen = false)}>
          Cancel
        </button>
        <button type="submit" class="btn-primary">Create</button>
      </div>
    </form>
  {/if}

  {#if editorOpen}
    <form class="editor" onsubmit={save}>
      <input type="text" placeholder="Snippet name" bind:value={name} required />

      <span class="field-lbl">Folder / Category</span>
      {#if creatingInlineFolder}
        <div class="inline-folder-row">
          <input
            type="text"
            placeholder="New folder name…"
            bind:value={category}
          />
          <button
            type="button"
            class="btn-ghost sm"
            onclick={() => (creatingInlineFolder = false)}
          >
            List
          </button>
        </div>
      {:else}
        <div class="folder-select-wrap">
          <svg class="sel-ico" viewBox="0 0 16 16" width="13" height="13" fill="none" stroke="currentColor" stroke-width="1.35" stroke-linejoin="round">
            <path d="M2 4.3A1.2 1.2 0 0 1 3.2 3.1h3l1.3 1.3h5.3A1.2 1.2 0 0 1 14 5.6v6.2a1.2 1.2 0 0 1-1.2 1.2H3.2A1.2 1.2 0 0 1 2 11.8V4.3Z" />
          </svg>
          <select
            class="folder-select"
            value={category}
            onchange={(e) => {
              const v = e.currentTarget.value;
              if (v === "__new__") {
                category = "";
                creatingInlineFolder = true;
              } else {
                category = v;
              }
            }}
          >
            <option value="">Select or create folder...</option>
            {#each allFolders as f (f)}
              <option value={f}>{f}</option>
            {/each}
            <option value="__new__">+ Create new folder…</option>
          </select>
        </div>
      {/if}

      <textarea
        rows="3"
        placeholder="Command to send (e.g. docker ps -a)"
        bind:value={command}
        required
      ></textarea>
      <input type="text" placeholder="Description (optional)" bind:value={description} />
      <div class="editor-actions">
        <button type="button" class="btn-ghost" onclick={() => (editorOpen = false)}>Cancel</button>
        <button type="submit" class="btn-primary" disabled={busy}>
          {editingId ? "Update" : "Save"}
        </button>
      </div>
    </form>
  {/if}

  <div class="list">
    {#if groupedFolders.length === 0}
      <div class="empty">
        {#if query}
          No matching snippets.
        {:else}
          No saved snippets yet. Click <strong>+ Snippet</strong> to create reusable commands for your terminals.
        {/if}
      </div>
    {:else}
      {#each groupedFolders as group (group.folder)}
        <div class="folder-block">
          {#if renamingFolder === group.folder}
            <form
              class="folder-rename-row"
              onsubmit={(e) => {
                e.preventDefault();
                void commitRenameFolder();
              }}
            >
              <svg class="folder-ico" viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.35" stroke-linejoin="round">
                <path d="M2 4.2A1.2 1.2 0 0 1 3.2 3h3.2l1.4 1.5h5A1.2 1.2 0 0 1 14 5.7v6.1a1.2 1.2 0 0 1-1.2 1.2H3.2A1.2 1.2 0 0 1 2 11.8V4.2Z" />
              </svg>
              <input
                type="text"
                class="folder-rename-input"
                placeholder="Folder name…"
                bind:value={renameFolderValue}
                onblur={() => void commitRenameFolder()}
                onkeydown={(e) => {
                  if (e.key === "Escape") {
                    e.stopPropagation();
                    renamingFolder = null;
                  }
                }}
              />
            </form>
          {:else}
            <button
              type="button"
              class="folder-row"
              onclick={() => toggleFolder(group.folder)}
              oncontextmenu={(e) => openFolderMenu(e, group.folder)}
            >
              <svg class={["chev", isFolderOpen(group.folder) && "open"]} viewBox="0 0 12 12" width="10" height="10" fill="none" stroke="currentColor" stroke-width="1.6">
                <path d="M4.2 2.8 7.8 6l-3.6 3.2" stroke-linecap="round" stroke-linejoin="round" />
              </svg>
              <svg class="folder-ico" viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.35" stroke-linejoin="round">
                <path d="M2 4.2A1.2 1.2 0 0 1 3.2 3h3.2l1.4 1.5h5A1.2 1.2 0 0 1 14 5.7v6.1a1.2 1.2 0 0 1-1.2 1.2H3.2A1.2 1.2 0 0 1 2 11.8V4.2Z" />
              </svg>
              <span class="folder-name">{group.folder}</span>
              <span class="folder-count">{group.items.length}</span>
            </button>
          {/if}

          {#if isFolderOpen(group.folder)}
            <div class="folder-children">
              {#if group.items.length === 0}
                <button
                  type="button"
                  class="empty-folder-add"
                  onclick={() => startNew(group.folder)}
                >
                  + Add snippet to {group.folder}
                </button>
              {:else}
                {#each group.items as s (s.id)}
                  <div class="snippet-card">
                    <div class="snippet-top">
                      <span class="snippet-name">{s.name}</span>
                      <div class="snippet-btns">
                        <button
                          type="button"
                          class="mini-btn run"
                          title="Run in active terminal (sends Enter)"
                          aria-label={`Run ${s.name}`}
                          onclick={() => void store.runSnippetInActiveTerminal(s, true)}
                        >
                          <svg viewBox="0 0 16 16" width="12" height="12" fill="currentColor">
                            <path d="M4.5 3.1 12.6 8l-8.1 4.9V3.1Z" />
                          </svg>
                        </button>
                        <button
                          type="button"
                          class="mini-btn"
                          title="Paste into active terminal (no Enter)"
                          aria-label={`Paste ${s.name}`}
                          onclick={() => void store.runSnippetInActiveTerminal(s, false)}
                        >
                          <svg viewBox="0 0 16 16" width="13" height="13" fill="none" stroke="currentColor" stroke-width="1.35" stroke-linecap="round" stroke-linejoin="round">
                            <rect x="2" y="2.8" width="9.5" height="8.2" rx="1.3" />
                            <path d="m4.5 5.6 1.8 1.4-1.8 1.4M7.5 8.4h2" />
                            <rect x="8.8" y="8.6" width="5.2" height="5" rx="0.9" fill="var(--bg-surface)" />
                          </svg>
                        </button>
                        <button
                          type="button"
                          class="mini-btn"
                          title="Edit snippet"
                          aria-label={`Edit ${s.name}`}
                          onclick={() => startEdit(s)}
                        >
                          <svg viewBox="0 0 16 16" width="12.5" height="12.5" fill="none" stroke="currentColor" stroke-width="1.35" stroke-linejoin="round">
                            <path d="M11.2 2.6a1.6 1.6 0 0 1 2.2 2.2L5.6 12.6l-3 .8.8-3 7.8-7.8Z" />
                          </svg>
                        </button>
                        <button
                          type="button"
                          class="mini-btn danger"
                          title="Delete snippet"
                          aria-label={`Delete ${s.name}`}
                          onclick={() => void store.removeSnippet(s.id)}
                        >
                          <svg viewBox="0 0 16 16" width="12.5" height="12.5" fill="none" stroke="currentColor" stroke-width="1.35" stroke-linecap="round" stroke-linejoin="round">
                            <path d="M3 4.5h10M6 4.5V3.1a.8.8 0 0 1 .8-.8h2.4a.8.8 0 0 1 .8.8v1.4M4.3 4.5l.6 8.3a1.2 1.2 0 0 0 1.2 1.1h3.8a1.2 1.2 0 0 0 1.2-1.1l.6-8.3" />
                          </svg>
                        </button>
                      </div>
                    </div>
                    <code class="snippet-cmd">{s.command}</code>
                    {#if s.description}
                      <p class="snippet-desc">{s.description}</p>
                    {/if}
                  </div>
                {/each}
              {/if}
            </div>
          {/if}
        </div>
      {/each}
    {/if}
  </div>

  {#if folderMenu}
    <!-- svelte-ignore a11y_click_events_have_key_events -->
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div
      class="folder-ctx-menu"
      style="left: {folderMenu.x}px; top: {folderMenu.y}px"
      onclick={(e) => e.stopPropagation()}
      oncontextmenu={(e) => e.preventDefault()}
    >
      <button
        type="button"
        class="ctx-item"
        onclick={() => {
          if (folderMenu) startRenameFolder(folderMenu.folder);
        }}
      >
        <svg class="ctx-ico" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35">
          <path d="M5.5 3h5M5.5 13h5M8 3v10" stroke-linecap="round" />
        </svg>
        <span class="ctx-lbl">Rename…</span>
      </button>

      <div class="ctx-sep"></div>

      <button
        type="button"
        class="ctx-item danger"
        disabled={folderMenu.folder === DEFAULT_FOLDER}
        onclick={() => {
          if (folderMenu) void deleteFolder(folderMenu.folder);
        }}
      >
        <svg class="ctx-ico" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35" stroke-linecap="round" stroke-linejoin="round">
          <path d="M3 4.5h10M6 4.5V3.1a.8.8 0 0 1 .8-.8h2.4a.8.8 0 0 1 .8.8v1.4M4.3 4.5l.6 8.3a1.2 1.2 0 0 0 1.2 1.1h3.8a1.2 1.2 0 0 0 1.2-1.1l.6-8.3" />
        </svg>
        <span class="ctx-lbl">Delete</span>
      </button>
    </div>
  {/if}
</div>

<style>
  .panel {
    display: flex;
    flex-direction: column;
    flex: 1;
    min-height: 0;
  }

  .panel-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 6px;
    padding: 10px 10px 6px;
  }

  .panel-title {
    font-size: 11px;
    font-weight: 700;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    color: var(--text-secondary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .header-actions {
    display: flex;
    align-items: center;
    gap: 5px;
    flex-shrink: 0;
  }

  .hdr-btn {
    height: 25px;
    padding: 0 8px;
    border-radius: 6px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    color: var(--text-primary);
    font-size: 11.5px;
    font-weight: 500;
    display: inline-flex;
    align-items: center;
    gap: 5px;
  }

  .hdr-btn:hover,
  .hdr-btn.active {
    background: var(--bg-elevated);
    border-color: var(--border-strong);
  }

  .search-wrap {
    padding: 4px 10px 8px;
  }

  .search-box {
    display: flex;
    align-items: center;
    height: 30px;
    padding: 0 9px;
    border-radius: 7px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    gap: 6px;
  }

  .search-box:focus-within {
    border-color: var(--border-strong);
  }

  .search-box input {
    flex: 1;
    min-width: 0;
    background: transparent;
    border: none;
    outline: none;
    color: var(--text-primary);
    font-size: 12.2px;
  }

  .search-ico,
  .clear-x {
    color: var(--text-muted);
    flex-shrink: 0;
  }

  .clear-x {
    font-size: 15px;
    line-height: 1;
  }

  .clear-x:hover {
    color: var(--text-primary);
  }

  .editor {
    margin: 0 10px 10px;
    padding: 10px;
    border-radius: 9px;
    background: var(--bg-surface);
    border: 1px solid var(--border-strong);
    display: flex;
    flex-direction: column;
    gap: 7px;
  }

  .field-lbl {
    font-size: 11.5px;
    font-weight: 500;
    color: var(--text-secondary);
    margin-top: 1px;
  }

  .editor input,
  .editor textarea {
    width: 100%;
    padding: 6px 9px;
    border-radius: 6px;
    background: var(--bg-app);
    border: 1px solid var(--border-subtle);
    color: var(--text-primary);
    font-size: 12px;
    outline: none;
    resize: vertical;
  }

  .editor textarea {
    font-family: var(--font-mono);
  }

  .editor input:focus,
  .editor textarea:focus {
    border-color: var(--accent-blue);
  }

  .folder-select-wrap {
    position: relative;
    display: flex;
    align-items: center;
    background: var(--bg-app);
    border: 1px solid var(--border-subtle);
    border-radius: 6px;
    padding-left: 8px;
  }

  .folder-select-wrap:focus-within {
    border-color: var(--accent-blue);
  }

  .sel-ico {
    color: var(--text-muted);
    flex-shrink: 0;
  }

  .folder-select {
    flex: 1;
    min-width: 0;
    height: 30px;
    padding: 0 8px;
    background: transparent;
    border: none;
    outline: none;
    color: var(--text-primary);
    font-size: 12px;
    cursor: pointer;
  }

  .inline-folder-row {
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .editor-actions {
    display: flex;
    justify-content: flex-end;
    gap: 7px;
    margin-top: 2px;
  }

  .btn-ghost {
    padding: 5px 10px;
    border-radius: 6px;
    font-size: 12px;
    color: var(--text-secondary);
  }

  .btn-ghost.sm {
    padding: 5px 8px;
    font-size: 11.5px;
    flex-shrink: 0;
  }

  .btn-ghost:hover {
    background: var(--bg-elevated);
    color: var(--text-primary);
  }

  .btn-primary {
    padding: 5px 12px;
    border-radius: 6px;
    background: var(--accent-blue);
    color: #fff;
    font-size: 12px;
    font-weight: 500;
  }

  .btn-primary:hover:not(:disabled) {
    background: var(--accent-blue-hover);
  }

  .list {
    flex: 1;
    overflow-y: auto;
    padding: 2px 8px 12px;
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .empty {
    padding: 22px 12px;
    text-align: center;
    color: var(--text-muted);
    font-size: 12px;
    line-height: 1.5;
  }

  .folder-block {
    display: flex;
    flex-direction: column;
  }

  .folder-row {
    width: 100%;
    height: 30px;
    padding: 0 6px;
    border-radius: 6px;
    display: flex;
    align-items: center;
    gap: 7px;
    color: var(--text-primary);
    text-align: left;
  }

  .folder-row:hover {
    background: var(--bg-hover);
  }

  .chev {
    color: var(--text-muted);
    transition: transform 140ms ease;
    flex-shrink: 0;
  }

  .chev.open {
    transform: rotate(90deg);
  }

  .folder-ico {
    color: var(--text-secondary);
    flex-shrink: 0;
  }

  .folder-name {
    flex: 1;
    min-width: 0;
    font-size: 12.6px;
    font-weight: 500;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .folder-count {
    min-width: 19px;
    height: 18px;
    padding: 0 6px;
    border-radius: 999px;
    background: rgba(255, 255, 255, 0.06);
    color: var(--text-muted);
    font-size: 11px;
    font-weight: 600;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }

  .folder-children {
    margin: 4px 0 6px 10px;
    padding-left: 11px;
    border-left: 1px solid var(--border-subtle);
    display: flex;
    flex-direction: column;
    gap: 7px;
  }

  .empty-folder-add {
    width: 100%;
    padding: 8px 10px;
    border-radius: 7px;
    border: 1px dashed var(--border-subtle);
    color: var(--text-muted);
    font-size: 11.5px;
    text-align: left;
  }

  .empty-folder-add:hover {
    border-color: var(--border-strong);
    color: var(--text-primary);
    background: var(--bg-surface);
  }

  .snippet-card {
    padding: 9px 10px;
    border-radius: 8px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .snippet-card:hover {
    border-color: var(--border-strong);
  }

  .snippet-top {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 6px;
  }

  .snippet-name {
    font-size: 12.6px;
    font-weight: 600;
    color: var(--text-primary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    min-width: 0;
  }

  .snippet-btns {
    display: flex;
    align-items: center;
    gap: 3px;
    flex-shrink: 0;
  }

  .mini-btn {
    width: 22px;
    height: 22px;
    border-radius: 5px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: var(--text-secondary);
  }

  .mini-btn:hover {
    background: var(--bg-elevated);
    color: var(--text-primary);
  }

  .mini-btn.run:hover {
    background: rgba(56, 211, 153, 0.16);
    color: var(--status-green);
  }

  .mini-btn.danger:hover {
    background: rgba(241, 92, 92, 0.16);
    color: var(--status-red);
  }

  .snippet-cmd {
    display: block;
    font-family: var(--font-mono);
    font-size: 11.8px;
    color: #c8c8d4;
    background: var(--bg-app);
    border: 1px solid rgba(255, 255, 255, 0.04);
    padding: 6px 8px;
    border-radius: 6px;
    white-space: pre-wrap;
    word-break: break-all;
  }

  .snippet-desc {
    margin: 0;
    font-size: 11px;
    color: var(--text-muted);
  }

  .folder-rename-row {
    display: flex;
    align-items: center;
    gap: 7px;
    height: 30px;
    padding: 0 6px;
  }

  .folder-rename-input {
    flex: 1;
    min-width: 0;
    height: 24px;
    padding: 0 7px;
    border-radius: 5px;
    background: var(--bg-app);
    border: 1px solid var(--accent-blue);
    color: var(--text-primary);
    font-size: 12.2px;
    outline: none;
  }

  .folder-ctx-menu {
    position: fixed;
    z-index: 95;
    min-width: 168px;
    padding: 5px;
    border-radius: 10px;
    background: var(--bg-surface);
    border: 1px solid var(--border-strong);
    box-shadow:
      0 18px 42px rgba(0, 0, 0, 0.55),
      0 2px 8px rgba(0, 0, 0, 0.35);
    display: flex;
    flex-direction: column;
    gap: 1px;
    backdrop-filter: blur(14px);
  }

  .ctx-item {
    width: 100%;
    height: 29px;
    padding: 0 9px;
    border-radius: 6px;
    display: flex;
    align-items: center;
    gap: 9px;
    color: var(--text-primary);
    font-size: 12.5px;
    font-weight: 450;
    text-align: left;
  }

  .ctx-item:hover:not(:disabled) {
    background: var(--bg-active-row);
  }

  .ctx-item:disabled {
    opacity: 0.38;
    cursor: not-allowed;
  }

  .ctx-ico {
    width: 14px;
    height: 14px;
    color: var(--text-secondary);
    flex-shrink: 0;
  }

  .ctx-lbl {
    flex: 1;
  }

  .ctx-sep {
    height: 1px;
    background: var(--border-subtle);
    margin: 4px 6px;
  }

  .ctx-item.danger {
    color: var(--status-red);
  }

  .ctx-item.danger .ctx-ico {
    color: var(--status-red);
  }

  .ctx-item.danger:hover:not(:disabled) {
    background: rgba(241, 92, 92, 0.14);
  }
</style>
