<script lang="ts">
  import { searchable } from "../lib/searchText";
  import { tr, trn } from "../lib/i18n.svelte";
  import { store } from "../lib/stores.svelte";
  import type { WorkspaceDto, WorkspaceLayout } from "../lib/types";

  const SHARE_ITEMS = [
    { mode: "read_only", get label() { return tr("Share with AI (Read-Only)"); } },
    { mode: "read_write", get label() { return tr("Share with AI (Read-Write)"); } },
  ] as const;

  let query = $state("");
  let sortAsc = $state<boolean | null>(null);
  let favoritesOnly = $state(false);
  let selectedId = $state<string | null>(null);
  let ctxMenu = $state<{ x: number; y: number; ws: WorkspaceDto } | null>(null);

  const visibleWorkspaces = $derived.by(() => {
    const q = searchable(query.trim());
    let list = store.workspaces.filter((w) => {
      if (favoritesOnly && !w.favorite) return false;
      if (q && !searchable(w.name).includes(q)) return false;
      return true;
    });
    if (sortAsc !== null) {
      list = [...list].sort((a, b) =>
        sortAsc ? a.name.localeCompare(b.name) : b.name.localeCompare(a.name),
      );
    }
    return list;
  });

  function cycleSort(): void {
    if (sortAsc === null) sortAsc = true;
    else if (sortAsc) sortAsc = false;
    else sortAsc = null;
  }

  function openMenu(e: MouseEvent, ws: WorkspaceDto): void {
    e.preventDefault();
    e.stopPropagation();
    selectedId = ws.id;
    const vw = typeof window !== "undefined" ? window.innerWidth : 1280;
    const vh = typeof window !== "undefined" ? window.innerHeight : 800;
    const x = Math.min(Math.max(8, e.clientX), Math.max(8, vw - 250));
    const y = Math.min(Math.max(8, e.clientY), Math.max(8, vh - 380));
    ctxMenu = { x, y, ws };
  }

  function findOpenWorkspaceTab(wsId: string) {
    return store.tabs.find((t) => t.kind === "workspace" && t.workspaceId === wsId) ?? null;
  }

  const menuShareMode = $derived.by(() => {
    const openTab = ctxMenu ? findOpenWorkspaceTab(ctxMenu.ws.id) : null;
    return openTab ? store.shareModeOf(openTab) : "none";
  });

  function layoutTooltip(layout: WorkspaceLayout): string {
    switch (layout) {
      case "dual_horizontal":
        return tr("Dual Horizontal Split");
      case "triple_horizontal":
        return tr("Triple Horizontal Split");
      case "grid_2x2":
        return tr("2x2 Grid Layout");
      case "split_stack":
        return tr("Split Stack Layout");
      case "custom":
        return tr("Custom Layout");
    }
  }
</script>

<svelte:window
  onpointerdown={() => {
    if (ctxMenu) ctxMenu = null;
  }}
  onkeydown={(e) => {
    if (e.key === "Escape" && ctxMenu) ctxMenu = null;
  }}
/>

<div class="ws-panel">
  <div class="search-row">
    <div class="search-box">
      <svg
        class="search-icon"
        viewBox="0 0 16 16"
        width="13"
        height="13"
        fill="none"
        stroke="currentColor"
        stroke-width="1.5"
      >
        <circle cx="7.2" cy="7.2" r="4.6" />
        <path d="M10.8 10.8 14 14" stroke-linecap="round" />
      </svg>
      <input type="text" placeholder={tr("Search...")} bind:value={query} />
      {#if query}
        <button type="button" class="clear-btn" aria-label={tr("Clear search")} onclick={() => (query = "")}>
          ×
        </button>
      {/if}
    </div>

    <button
      type="button"
      class={["tool-btn", sortAsc !== null && "active"]}
      title={tr("Sort workspaces")}
      aria-label={tr("Sort workspaces")}
      onclick={cycleSort}
    >
      <svg viewBox="0 0 16 16" width="13" height="13" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round">
        <path d="M5 3.5v9M3 10.5l2 2 2-2M11 12.5v-9M9 5.5l2-2 2 2" />
      </svg>
    </button>

    <button
      type="button"
      class={["tool-btn", favoritesOnly && "active"]}
      title={favoritesOnly ? tr("Show all workspaces") : tr("Show favorites only")}
      aria-label={tr("Filter favorite workspaces")}
      onclick={() => (favoritesOnly = !favoritesOnly)}
    >
      <svg viewBox="0 0 16 16" width="13" height="13" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round">
        <path d="M2.5 4h11M4.5 8h7M6.5 12h3" />
      </svg>
    </button>

    <button
      type="button"
      class="tool-btn add-ws-btn"
      title={tr("New Workspace")}
      aria-label={tr("New Workspace")}
      onclick={() => store.openNewWorkspaceModal()}
    >
      <svg viewBox="0 0 16 16" width="13" height="13" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round">
        <path d="M8 3.2v9.6M3.2 8h9.6" />
      </svg>
    </button>
  </div>

  <div class="ws-list">
    {#if visibleWorkspaces.length === 0}
      <div class="ws-empty">
        {#if query || favoritesOnly}
          {tr("No matching workspaces.")}
        {:else}
          <span>{tr("No workspaces yet.")}</span>
          <button
            type="button"
            class="ws-empty-cta"
            onclick={() => store.openNewWorkspaceModal()}
          >
            {tr("+ New Workspace")}
          </button>
        {/if}
      </div>
    {:else}
      {#each visibleWorkspaces as ws (ws.id)}
        <button
          type="button"
          class={["ws-row", selectedId === ws.id && "selected"]}
          title={`${ws.name} — ${layoutTooltip(ws.layout)} (${trn(ws.connectionIds.length, "{n} host", "{n} hosts")})\n${tr("Double-click to launch · Right-click for options")}`}
          onclick={() => (selectedId = ws.id)}
          ondblclick={() => void store.openWorkspace(ws)}
          oncontextmenu={(e) => openMenu(e, ws)}
        >
          <span class="ws-ico" aria-hidden="true">
            {#if ws.layout === "dual_horizontal"}
              <svg viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.3">
                <rect x="2" y="2.5" width="12" height="11" rx="1.5" />
                <path d="M2 8h12" />
              </svg>
            {:else if ws.layout === "triple_horizontal"}
              <svg viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.3">
                <rect x="2" y="2.5" width="12" height="11" rx="1.5" />
                <path d="M2 6.2h12M2 9.8h12" />
              </svg>
            {:else if ws.layout === "grid_2x2"}
              <svg viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.3">
                <rect x="2" y="2.5" width="12" height="11" rx="1.5" />
                <path d="M8 2.5v11M2 8h12" />
              </svg>
            {:else}
              <svg viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.3">
                <rect x="2" y="2.5" width="12" height="11" rx="1.5" />
                <path d="M2 8h12M8 8v5.5" />
              </svg>
            {/if}
          </span>
          <span class="ws-name">{ws.name}</span>
          {#if ws.favorite}
            <span class="ws-star" title={tr("Favorite")}>★</span>
          {/if}
        </button>
      {/each}
    {/if}
  </div>

  <div class="ws-footer">
    <span class="ws-count">
      {trn(store.workspaces.length, "{n} workspace", "{n} workspaces")}
    </span>
  </div>
</div>

{#if ctxMenu}
  <div
    class="ws-ctx-menu"
    role="menu"
    tabindex="-1"
    style={`left: ${ctxMenu.x}px; top: ${ctxMenu.y}px;`}
    onpointerdown={(e) => e.stopPropagation()}
    oncontextmenu={(e) => e.preventDefault()}
  >
    <button
      type="button"
      role="menuitem"
      class="wctx-item"
      onclick={() => {
        const target = ctxMenu!.ws;
        ctxMenu = null;
        void store.openWorkspace(target);
      }}
    >
      <i class="fa-solid fa-play wctx-ico" aria-hidden="true"></i>
      <span>{tr("Open Workspace")}</span>
    </button>

    <button
      type="button"
      role="menuitem"
      class="wctx-item"
      onclick={() => {
        const target = ctxMenu!.ws;
        ctxMenu = null;
        void store.openWorkspaceInTabs(target);
      }}
    >
      <i class="fa-solid fa-table-columns wctx-ico" aria-hidden="true"></i>
      <span>{tr("Open All in Separate Tabs")}</span>
    </button>

    {#if findOpenWorkspaceTab(ctxMenu.ws.id)}
      <button
        type="button"
        role="menuitem"
        class="wctx-item"
        onclick={() => {
          const openTab = findOpenWorkspaceTab(ctxMenu!.ws.id);
          ctxMenu = null;
          if (openTab) store.toggleTabBroadcast(openTab.id);
        }}
      >
        <svg
          class={["wctx-svg", findOpenWorkspaceTab(ctxMenu.ws.id)?.broadcast && "accent-on"]}
          viewBox="0 0 16 16"
          width="14"
          height="14"
          fill="none"
          stroke="currentColor"
          stroke-width="1.35"
          aria-hidden="true"
        >
          <circle cx="8" cy="8" r="1.4" fill="currentColor" stroke="none" />
          <path d="M5.4 5.4a3.7 3.7 0 0 0 0 5.2M10.6 5.4a3.7 3.7 0 0 1 0 5.2M3.4 3.4a6.5 6.5 0 0 0 0 9.2M12.6 3.4a6.5 6.5 0 0 1 0 9.2" stroke-linecap="round" />
        </svg>
        <span class="wctx-lbl">{tr("Broadcast Command")}</span>
        {#if findOpenWorkspaceTab(ctxMenu.ws.id)?.broadcast}
          <span class="wctx-on">{tr("ON")}</span>
        {/if}
      </button>
      {#each store.sharesWithAi ? SHARE_ITEMS : [] as share (share.mode)}
        <button
          type="button"
          role="menuitem"
          class="wctx-item"
          disabled={store.givesAllToAi}
          onclick={() => {
            const openTab = findOpenWorkspaceTab(ctxMenu!.ws.id);
            ctxMenu = null;
            if (openTab) {
              store.setTabShareMode(
                openTab.id,
                store.shareModeOf(openTab) === share.mode ? "none" : share.mode,
              );
            }
          }}
        >
          <svg
            class={["wctx-svg", menuShareMode === share.mode && "accent-on"]}
            viewBox="0 0 16 16"
            width="14"
            height="14"
            fill="none"
            stroke="currentColor"
            stroke-width="1.35"
            aria-hidden="true"
          >
            <circle cx="12" cy="3.5" r="1.7" />
            <circle cx="4" cy="8" r="1.7" />
            <circle cx="12" cy="12.5" r="1.7" />
            <path d="m5.5 7.1 5-2.7M5.5 8.9l5 2.7" />
          </svg>
          <span class="wctx-lbl">{share.label}</span>
          {#if menuShareMode === share.mode}
            <span class="wctx-on">{tr("ON")}</span>
          {/if}
        </button>
      {/each}
    {/if}

    <div class="wctx-sep"></div>

    <button
      type="button"
      role="menuitem"
      class="wctx-item"
      onclick={() => {
        const target = ctxMenu!.ws;
        ctxMenu = null;
        store.openEditWorkspaceModal(target);
      }}
    >
      <i class="fa-solid fa-pen wctx-ico" aria-hidden="true"></i>
      <span>{tr("Edit…")}</span>
    </button>

    <button
      type="button"
      role="menuitem"
      class="wctx-item"
      onclick={() => {
        const target = ctxMenu!.ws;
        ctxMenu = null;
        store.cloneWorkspace(target);
      }}
    >
      <i class="fa-regular fa-clone wctx-ico" aria-hidden="true"></i>
      <span>{tr("Clone")}</span>
    </button>

    <button
      type="button"
      role="menuitem"
      class="wctx-item"
      onclick={() => {
        const target = ctxMenu!.ws;
        ctxMenu = null;
        void store.exportWorkspaceLayout(target);
      }}
    >
      <i class="fa-solid fa-file-export wctx-ico" aria-hidden="true"></i>
      <span>{tr("Export Layout…")}</span>
    </button>

    <button
      type="button"
      role="menuitem"
      class="wctx-item"
      onclick={() => {
        const target = ctxMenu!.ws;
        ctxMenu = null;
        store.toggleWorkspaceFavorite(target.id);
      }}
    >
      <i class={ctxMenu.ws.favorite ? "fa-solid fa-star wctx-ico star" : "fa-regular fa-star wctx-ico"} aria-hidden="true"></i>
      <span>{ctxMenu.ws.favorite ? tr("Remove from Favorites") : tr("Add to Favorites")}</span>
    </button>

    <div class="wctx-sep"></div>

    <button
      type="button"
      role="menuitem"
      class="wctx-item danger"
      onclick={() => {
        const target = ctxMenu!.ws;
        ctxMenu = null;
        void store.requestDeleteWorkspace(target);
      }}
    >
      <i class="fa-regular fa-trash-can wctx-ico" aria-hidden="true"></i>
      <span>{tr("Delete")}</span>
    </button>
  </div>
{/if}

<style>
  .ws-panel {
    flex: 1;
    display: flex;
    flex-direction: column;
    min-height: 0;
  }

  .search-row {
    display: flex;
    align-items: center;
    gap: 5px;
    padding: 10px 10px 8px;
  }

  .search-box {
    flex: 1;
    position: relative;
    display: flex;
    align-items: center;
    min-width: 0;
  }

  .search-icon {
    position: absolute;
    left: 9px;
    color: var(--text-muted);
    pointer-events: none;
  }

  .search-box input {
    width: 100%;
    height: 30px;
    padding: 0 24px 0 28px;
    border-radius: 7px;
    background: var(--bg-app);
    border: 1px solid var(--border-subtle);
    color: var(--text-primary);
    font-size: 12.5px;
    outline: none;
  }

  .search-box input:focus {
    border-color: var(--accent-blue);
  }

  .clear-btn {
    position: absolute;
    right: 6px;
    width: 16px;
    height: 16px;
    border-radius: 4px;
    color: var(--text-muted);
    font-size: 13px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
  }

  .tool-btn {
    width: 28px;
    height: 30px;
    border-radius: 7px;
    background: var(--bg-app);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }

  .tool-btn:hover {
    background: var(--bg-hover);
    color: var(--text-primary);
  }

  .tool-btn.active {
    border-color: var(--accent-blue);
    color: var(--accent-blue);
  }

  .ws-list {
    flex: 1;
    overflow-y: auto;
    padding: 2px 8px 10px;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .ws-empty {
    padding: 24px 12px;
    text-align: center;
    font-size: 12px;
    color: var(--text-muted);
    line-height: 1.5;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 10px;
  }

  .ws-empty-cta {
    height: 28px;
    padding: 0 12px;
    border-radius: 6px;
    background: var(--accent-blue);
    color: #ffffff;
    font-size: 12px;
    font-weight: 500;
  }

  .ws-empty-cta:hover {
    background: var(--accent-blue-hover);
  }

  .ws-row {
    width: 100%;
    padding: var(--sidebar-row-margin, 7px) 10px;
    border-radius: 7px;
    display: flex;
    align-items: center;
    gap: 9px;
    color: var(--text-secondary);
    font-size: var(--sidebar-font-size, 13px);
    text-align: left;
    transition: background-color 100ms ease, color 100ms ease;
  }

  .ws-row:hover {
    background: var(--bg-hover);
    color: var(--text-primary);
  }

  .ws-row.selected {
    background: var(--bg-active-row);
    color: var(--text-primary);
  }

  .ws-ico {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: var(--text-muted);
    flex-shrink: 0;
  }

  .ws-row:hover .ws-ico,
  .ws-row.selected .ws-ico {
    color: var(--text-secondary);
  }

  .ws-name {
    flex: 1;
    min-width: 0;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .ws-star {
    color: var(--status-amber);
    font-size: 11px;
    flex-shrink: 0;
  }

  .ws-footer {
    height: 34px;
    padding: 0 10px 0 12px;
    border-top: 1px solid var(--border-subtle);
    display: flex;
    align-items: center;
    justify-content: space-between;
    font-size: 11.5px;
    color: var(--text-muted);
  }

  .ws-ctx-menu {
    position: fixed;
    z-index: 160;
    min-width: 196px;
    padding: 5px;
    border-radius: 10px;
    background: var(--bg-surface);
    border: 1px solid var(--border-strong);
    box-shadow: 0 16px 40px rgba(0, 0, 0, 0.62);
    display: flex;
    flex-direction: column;
    gap: 1px;
  }

  .wctx-item {
    width: 100%;
    padding: 6px 10px;
    border-radius: 6px;
    border: none;
    background: transparent;
    color: var(--text-primary);
    font-size: 12.5px;
    display: flex;
    align-items: center;
    gap: 9px;
    text-align: left;
    cursor: pointer;
    transition: background-color 90ms ease, color 90ms ease;
  }

  .wctx-item:disabled {
    opacity: 0.45;
    cursor: default;
  }

  .wctx-item:hover:not(:disabled) {
    background: var(--accent-blue);
    color: #ffffff;
  }

  .wctx-item.danger {
    color: var(--status-red);
  }

  .wctx-item.danger:hover {
    background: rgba(239, 68, 68, 0.22);
    color: var(--status-red);
  }

  .wctx-ico {
    width: 14px;
    text-align: center;
    font-size: 12px;
    opacity: 0.88;
  }

  .wctx-ico.star {
    color: var(--status-amber);
  }

  .wctx-svg {
    flex-shrink: 0;
    opacity: 0.88;
  }

  .wctx-svg.accent-on {
    color: var(--accent-blue);
    opacity: 1;
  }

  .wctx-lbl {
    flex: 1;
  }

  .wctx-on {
    font-size: 9.5px;
    font-weight: 700;
    padding: 1px 6px;
    border-radius: 999px;
    background: color-mix(in srgb, var(--accent-blue) 26%, transparent);
    color: var(--text-primary);
    letter-spacing: 0.04em;
  }

  .wctx-sep {
    height: 1px;
    margin: 4px 6px;
    background: var(--border-subtle);
  }
</style>
