<script lang="ts">
  import { tr, trn } from "../lib/i18n.svelte";
  import { flushSync, untrack } from "svelte";
  import { addressOf } from "../lib/protocol";
  import RowBlock from "./RowBlock.svelte";
  import TreeNode from "./TreeNode.svelte";
  import EnvironmentBadge from "./EnvironmentBadge.svelte";
  import ConnectionIcon from "./ConnectionIcon.svelte";
  import SnippetsPanel from "./SnippetsPanel.svelte";
  import ActivitiesPanel from "./ActivitiesPanel.svelte";
  import WorkspacesPanel from "./WorkspacesPanel.svelte";
  import { store } from "../lib/stores.svelte";
  import { rowBlocks } from "../lib/rowBlocks";
  import { focusClickedRow, handleSearchKey, handleTreeKey } from "../lib/treeKeys";

  let { searchInput = $bindable<HTMLInputElement | null>(null) } = $props();

  let list = $state<HTMLElement | null>(null);
  let searchInputValue = $state(store.searchQuery);
  let searchDebounceTimer: ReturnType<typeof setTimeout> | null = null;

  $effect(() => {
    const ext = store.searchQuery;
    untrack(() => {
      if (ext === "" && !searchDebounceTimer && searchInputValue !== "") {
        searchInputValue = "";
      }
    });
  });

  function applySearchImmediate(val: string): void {
    if (searchDebounceTimer) {
      clearTimeout(searchDebounceTimer);
      searchDebounceTimer = null;
    }
    searchInputValue = val;
    store.searchQuery = val;
  }

  function handleSearchInput(val: string): void {
    searchInputValue = val;
    if (searchDebounceTimer) clearTimeout(searchDebounceTimer);
    if (!val.trim()) {
      store.searchQuery = "";
      return;
    }
    searchDebounceTimer = setTimeout(() => {
      store.searchQuery = val;
      searchDebounceTimer = null;
    }, 120);
  }

  const tree = $derived(store.buildTree());
  const showsConnections = $derived(!["snippets", "activities", "workspaces"].includes(store.activeRail));
  const activeIds = $derived(store.activeConnectionIds());
  const sharedIds = $derived(store.sharedConnectionIds());
  const availableTags = $derived(store.availableFilterTags());
  const filtersActive = $derived(store.hasActiveFilters());
  const searchActive = $derived(store.searchQuery.trim().length > 0);

  let resizing = $state(false);
  let filterMenuOpen = $state(false);
  let dragOverRoot = $state(false);
  // Dropped on a group, which keeps the event for itself.
  $effect(() => {
    if (!store.draggingConnectionId) dragOverRoot = false;
  });
  let dragOverUngroupedId = $state<string | null>(null);

  const TYPE_FILTERS: { id: "active" | "proxmox" | "ssh" | "vnc_rdp"; label: string }[] = [
    { id: "active", get label() { return tr("Active Sessions"); } },
    { id: "proxmox", get label() { return tr("Proxmox (PVE)"); } },
    { id: "ssh", label: "SSH" },
    { id: "vnc_rdp", label: "VNC / RDP / SPICE" },
  ];

  function handleWindowClick(): void {
    if (filterMenuOpen) {
      filterMenuOpen = false;
    }
  }

  function handleWindowKeydown(e: KeyboardEvent): void {
    if (e.key === "Escape" && filterMenuOpen) {
      filterMenuOpen = false;
      return;
    }
    if (
      (e.key === "Backspace" || e.key === "Delete") &&
      store.activeRail === "connections" &&
      store.sidebarOpen &&
      store.selectedConnectionId &&
      !store.connectionModalOpen &&
      !store.groupModalOpen &&
      !store.folderForm &&
      !store.quickConnectOpen &&
      !store.commandPaletteOpen &&
      !store.settingsOpen
    ) {
      const target = e.target as HTMLElement | null;
      const inEditable =
        target &&
        (target.tagName === "INPUT" ||
          target.tagName === "TEXTAREA" ||
          target.tagName === "SELECT" ||
          target.isContentEditable ||
          target.closest(".xterm"));
      if (!inEditable && target?.closest(".sidebar") && !target.closest("[data-group]")) {
        const selected = store.selectedConnections();
        if (selected.length > 0) {
          e.preventDefault();
          void store.removeConnections(selected);
        }
      }
    }
  }

  function startResize(e: MouseEvent): void {
    e.preventDefault();
    resizing = true;
    const startX = e.clientX;
    const startWidth = store.sidebarWidth;

    const onMove = (ev: MouseEvent) => {
      const next = Math.min(440, Math.max(210, startWidth + (ev.clientX - startX)));
      store.sidebarWidth = next;
    };

    const onUp = () => {
      resizing = false;
      window.removeEventListener("mousemove", onMove);
      window.removeEventListener("mouseup", onUp);
      // Otherwise the next reading of the settings brings the old width back.
      if (store.sidebarWidth !== startWidth && !store.settingsError) {
        void store.persistSettings({ ...store.settings, ui_sidebar_width: store.sidebarWidth }, true);
      }
    };

    window.addEventListener("mousemove", onMove);
    window.addEventListener("mouseup", onUp);
  }

  const sortLabel = $derived(
    store.sortMode === "order" ? tr("saved order") : store.sortMode === "name-asc" ? tr("name, A–Z") : tr("name, Z–A"),
  );
</script>

<svelte:window onclick={handleWindowClick} onkeydown={handleWindowKeydown} />

{#if store.sidebarOpen && !store.settingsOpen}
  <aside class={["sidebar", showsConnections && "apart"]} style="width: {store.sidebarWidth}px">
    {#if store.activeRail === "snippets"}
      <SnippetsPanel />
    {:else if store.activeRail === "activities"}
      <ActivitiesPanel />
    {:else if store.activeRail === "workspaces"}
      <WorkspacesPanel />
    {:else}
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
          <input
            bind:this={searchInput}
            type="text"
            placeholder={tr("Search...")}
            value={searchInputValue}
            oninput={(e) => handleSearchInput(e.currentTarget.value)}
            onkeydown={(e) => {
              if (e.key === "Enter" || e.key === "ArrowDown") {
                // What was just typed counts too.
                flushSync(() => applySearchImmediate(searchInputValue));
                handleSearchKey(e, list);
              } else if (e.key === "Escape" && searchInputValue) {
                e.stopPropagation();
                applySearchImmediate("");
              }
            }}
          />
          {#if searchInputValue}
            <button
              class="clear-btn"
              aria-label={tr("Clear search")}
              onclick={() => applySearchImmediate("")}
            >
              ×
            </button>
          {/if}
        </div>

        <button
          class={["tool-btn", store.sortMode !== "order" && "active"]}
          title={tr("Sort connections ({sortMode})", { sortMode: sortLabel })}
          aria-label={tr("Sort connections")}
          onclick={() => store.cycleSortMode()}
        >
          <svg viewBox="0 0 16 16" width="13" height="13" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round">
            <path d="M5 3.5v9M3 10.5l2 2 2-2M11 12.5v-9M9 5.5l2-2 2 2" />
          </svg>
        </button>

        <div class="filter-anchor">
          <button
            class={["tool-btn", (filtersActive || filterMenuOpen) && "active"]}
            title={tr("Filter connections")}
            aria-label={tr("Filter connections")}
            aria-expanded={filterMenuOpen}
            onclick={(e) => {
              e.stopPropagation();
              filterMenuOpen = !filterMenuOpen;
            }}
          >
            <svg viewBox="0 0 16 16" width="13" height="13" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round">
              <path d="M2.5 4h11M4.5 8h7M6.5 12h3" />
            </svg>
          </button>

          {#if filterMenuOpen}
            <!-- svelte-ignore a11y_click_events_have_key_events -->
            <!-- svelte-ignore a11y_no_static_element_interactions -->
            <div class="filter-popover" onclick={(e) => e.stopPropagation()}>
              <div class="fp-section">
                <div class="fp-head">{tr("FILTER BY TYPE")}</div>
                <button
                  type="button"
                  class={["fp-item", !filtersActive && "checked"]}
                  onclick={() => store.clearAllFilters()}
                >
                  <span class={["fp-check", !filtersActive && "on"]}>
                    {#if !filtersActive}
                      <svg viewBox="0 0 12 12" width="10" height="10" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
                        <path d="M2.2 6.4 4.8 9l5-5.6" />
                      </svg>
                    {/if}
                  </span>
                  <span>{tr("All")}</span>
                </button>

                {#each TYPE_FILTERS as item (item.id)}
                  <button
                    type="button"
                    class={["fp-item", store.filterTypes.includes(item.id) && "checked"]}
                    onclick={() => store.toggleFilterType(item.id)}
                  >
                    <span class={["fp-box", store.filterTypes.includes(item.id) && "on"]}>
                      {#if store.filterTypes.includes(item.id)}
                        <svg viewBox="0 0 12 12" width="9" height="9" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                          <path d="M2.2 6.4 4.8 9l5-5.6" />
                        </svg>
                      {/if}
                    </span>
                    <span>{item.label}</span>
                  </button>
                {/each}
              </div>

              <div class="fp-divider"></div>

              <div class="fp-section">
                <div class="fp-head">{tr("STATUS & TAGS")}</div>
                <button
                  type="button"
                  class={["fp-item", store.filterFavorites && "checked"]}
                  onclick={() => (store.filterFavorites = !store.filterFavorites)}
                >
                  <span class={["fp-box", store.filterFavorites && "on"]}>
                    {#if store.filterFavorites}
                      <svg viewBox="0 0 12 12" width="9" height="9" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                        <path d="M2.2 6.4 4.8 9l5-5.6" />
                      </svg>
                    {/if}
                  </span>
                  <span>{tr("Favorites / Starred")}</span>
                </button>

                <div class="fp-tags">
                {#each availableTags as tag (tag)}
                  <button
                    type="button"
                    class={["fp-item", store.filterTags.includes(tag) && "checked"]}
                    onclick={() => store.toggleFilterTag(tag)}
                  >
                    <span class={["fp-box", store.filterTags.includes(tag) && "on"]}>
                      {#if store.filterTags.includes(tag)}
                        <svg viewBox="0 0 12 12" width="9" height="9" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                          <path d="M2.2 6.4 4.8 9l5-5.6" />
                        </svg>
                      {/if}
                    </span>
                    <span class="fp-tag-label">{tag}</span>
                  </button>
                {/each}
                </div>
              </div>

              <div class="fp-footer">
                <button
                  type="button"
                  class="fp-clear"
                  onclick={() => {
                    store.clearAllFilters();
                    filterMenuOpen = false;
                  }}
                >
                  {tr("Clear Filters")}
                </button>
                <button
                  type="button"
                  class="fp-reset"
                  onclick={() => store.clearAllFilters()}
                >
                  {tr("Reset")}
                </button>
              </div>
            </div>
          {/if}
        </div>
      </div>

      <!-- svelte-ignore a11y_no_static_element_interactions, a11y_click_events_have_key_events -->
      <div
        bind:this={list}
        class={["tree-scroll", dragOverRoot && "drag-root"]}
        onclick={focusClickedRow}
        onkeydown={handleTreeKey}
        ondragover={(e) => {
          if (!store.draggingConnectionId) return;
          e.preventDefault();
          dragOverRoot = true;
        }}
        ondragleave={(e) => {
          if (e.target === e.currentTarget) dragOverRoot = false;
        }}
        ondrop={(e) => {
          e.preventDefault();
          dragOverRoot = false;
          const draggedId = store.draggingConnectionId || e.dataTransfer?.getData("text/plain");
          store.draggingConnectionId = null;
          if (!draggedId) return;
          void store.dropConnections(draggedId, null, null);
        }}
      >
        {#if store.loading}
          <div class="empty-state">{tr("Loading connections…")}</div>
        {:else if store.loadError}
          <div class="empty-state error">
            <p>{tr("Could not read the configuration:")}</p>
            <small>{store.loadError}</small>
          </div>
        {:else if tree.roots.length === 0 && tree.ungrouped.length === 0}
          <div class="empty-state">
            {#if store.searchQuery || filtersActive}
              {tr("No matching connections.")}
            {:else}
              {tr("No saved connections found.")}
            {/if}
          </div>
        {:else}
          {#each tree.roots as node (node.group.id)}
            <TreeNode
              {node}
              depth={0}
              {activeIds}
              {sharedIds}
              {searchActive}
              {filtersActive}
            />
          {/each}

          {#each rowBlocks(tree.ungrouped, store.connections.length) as rows, i (i)}
            <RowBlock count={rows.length} total={store.connections.length}>
              {#each rows as conn (conn.id)}
                <button
                  data-conn={conn.id}
                  class={[
                    "ungrouped-row",
                    store.selectedConnectionSet.has(conn.id) && "selected",
                    store.draggingConnectionId === conn.id && "dragging",
                    dragOverUngroupedId === conn.id && "drop-before",
                  ]}
                  style="padding-left: {tree.roots.length > 0 ? 28 : 12}px"
                  draggable={store.splitMode === "none"}
                  onpointerdown={(e) => store.startConnectionPointerDrag(conn, e)}
                  ondragstart={(e) => {
                    store.draggingConnectionId = conn.id;
                    e.dataTransfer?.setData("text/plain", conn.id);
                  }}
                  ondragend={() => {
                    store.draggingConnectionId = null;
                    dragOverRoot = false;
                    dragOverUngroupedId = null;
                  }}
                  ondragover={(e) => {
                    if (!store.draggingConnectionId || store.draggingConnectionId === conn.id) return;
                    e.preventDefault();
                    e.stopPropagation();
                    dragOverUngroupedId = conn.id;
                  }}
                  ondragleave={() => {
                    if (dragOverUngroupedId === conn.id) dragOverUngroupedId = null;
                  }}
                  ondrop={(e) => {
                    e.preventDefault();
                    e.stopPropagation();
                    dragOverUngroupedId = null;
                    dragOverRoot = false;
                    const draggedId = store.draggingConnectionId || e.dataTransfer?.getData("text/plain");
                    store.draggingConnectionId = null;
                    if (!draggedId || draggedId === conn.id) return;
                    void store.dropConnections(draggedId, null, conn.id);
                  }}
                  onclick={(e) => store.selectConnection(conn.id, e)}
                  ondblclick={() => void store.openConnection(conn)}
                  oncontextmenu={(e) => {
                    e.preventDefault();
                    e.stopPropagation();
                    store.openConnectionMenu(conn, e.clientX, e.clientY);
                  }}
                  title={`${conn.name} (${addressOf(conn)}) — ${tr("Double-click to connect · Right-click for options · Drag to move")}`}
                >
                  <span class="row-icon">
                    <ConnectionIcon {conn} />
                  </span>
                  <span class="label">{conn.name}</span>
                  {#if store.environmentOf(conn.id)}
                    <EnvironmentBadge environment={store.environmentOf(conn.id)!} />
                  {/if}
                  {#if conn.is_pinned}
                    <span class="fav-star" title={tr("Favorite")}>★</span>
                  {/if}
                  {#if activeIds.has(conn.id)}
                    <span class="live-dot" title={tr("Connected")}></span>
                  {:else if store.onlineCheckMap[conn.id] === "online"}
                    <span class="online-ring-dot" title={tr("Reachable (not connected)")}></span>
                  {:else if store.onlineCheckMap[conn.id] === "offline"}
                    <span class="offline-dot" title={tr("Offline")}></span>
                  {:else if store.onlineCheckMap[conn.id] === "checking"}
                    <span class="checking-dot" title={tr("Checking…")}></span>
                  {/if}
                </button>
              {/each}
            </RowBlock>
          {/each}
        {/if}
      </div>

      <footer class="sidebar-footer" title={store.configDir}>
        <span>{trn(store.connections.length, "{n} host", "{n} hosts")} · {trn(store.groups.length, "{n} group", "{n} groups")}</span>
        <div class="footer-btns">
          <button
            class="footer-btn"
            title={store.withShortcut(tr("New Connection"), "win.new-connection")}
            aria-label={tr("New Connection")}
            onclick={() => store.openNewConnectionModal()}
          >
            <svg viewBox="0 0 16 16" width="12" height="12" fill="none" stroke="currentColor" stroke-width="1.7">
              <path d="M8 3.2v9.6M3.2 8h9.6" stroke-linecap="round" />
            </svg>
          </button>
          <button
            class="footer-btn"
            title={tr("New Group")}
            aria-label={tr("New Group")}
            onclick={() => store.openGroupModal()}
          >
            <svg viewBox="0 0 16 16" width="12" height="12" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linejoin="round">
              <path d="M2 4.5A1.2 1.2 0 0 1 3.2 3.3h3l1.3 1.3h5.3A1.2 1.2 0 0 1 14 5.8v5.9a1.2 1.2 0 0 1-1.2 1.2H3.2A1.2 1.2 0 0 1 2 11.7V4.5Z" />
            </svg>
          </button>
          <button
            class="footer-btn"
            title={tr("Reload the configuration")}
            aria-label={tr("Reload the configuration")}
            onclick={() => void store.loadInventory()}
          >
            <svg viewBox="0 0 16 16" width="12" height="12" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round">
              <path d="M13 8a5 5 0 1 1-1.3-3.4M13 3v2.5h-2.5" />
            </svg>
          </button>
        </div>
      </footer>
    {/if}

    <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
    <div
      class={["resize-handle", resizing && "active"]}
      role="separator"
      aria-orientation="vertical"
      onmousedown={startResize}
    ></div>
  </aside>
{/if}

<style>
  .sidebar {
    position: relative;
    background: var(--bg-sidebar);
    border-right: 1px solid var(--border-subtle);
    display: flex;
    flex-direction: column;
    flex-shrink: 0;
    min-height: 0;
  }

  /* A change in the search or in the list repaints only this column, and not the window, which
     matters on a slow display. Not for the panels with menus placed by the window. The filter
     menu stays over the terminals through the z-index. */
  .sidebar.apart {
    contain: size layout;
    z-index: 60;
  }

  .search-row {
    display: flex;
    align-items: center;
    gap: 5px;
    padding: 10px 10px 8px;
  }

  .search-box {
    flex: 1;
    height: 30px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    border-radius: 6px;
    display: flex;
    align-items: center;
    padding: 0 8px;
    gap: 6px;
    min-width: 0;
    transition: border-color 0.12s ease;
  }

  .search-box:focus-within {
    border-color: var(--border-strong);
  }

  .search-icon {
    color: var(--text-muted);
    flex-shrink: 0;
  }

  .search-box input {
    background: transparent;
    border: none;
    outline: none;
    width: 100%;
    font-size: 12.5px;
    color: var(--text-primary);
  }

  .search-box input::placeholder {
    color: var(--text-muted);
  }

  .clear-btn {
    color: var(--text-muted);
    font-size: 15px;
    line-height: 1;
    padding: 0 2px;
  }

  .clear-btn:hover {
    color: var(--text-primary);
  }

  .tool-btn {
    width: 30px;
    height: 30px;
    border-radius: 6px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: var(--text-secondary);
    flex-shrink: 0;
    transition: background-color 0.12s ease, color 0.12s ease, border-color 0.12s ease;
  }

  .tool-btn:hover {
    background: var(--bg-elevated);
    color: var(--text-primary);
  }

  .tool-btn.active {
    border-color: var(--accent-blue);
    color: var(--text-primary);
  }

  .filter-anchor {
    position: relative;
    flex-shrink: 0;
  }

  .filter-popover {
    position: absolute;
    top: calc(100% + 6px);
    right: 0;
    width: 196px;
    border-radius: 9px;
    background: var(--bg-sidebar);
    border: 1px solid var(--border-strong);
    box-shadow:
      0 14px 36px rgba(0, 0, 0, 0.58),
      0 2px 6px rgba(0, 0, 0, 0.35);
    padding: 6px;
    z-index: 60;
  }

  .fp-tags {
    max-height: 230px;
    overflow-y: auto;
  }

  .fp-section {
    display: flex;
    flex-direction: column;
    gap: 1px;
  }

  .fp-head {
    padding: 5px 7px 4px;
    font-size: 9.5px;
    font-weight: 600;
    letter-spacing: 0.06em;
    color: var(--text-muted);
    text-transform: uppercase;
  }

  .fp-item {
    width: 100%;
    height: 27px;
    padding: 0 7px;
    border-radius: 6px;
    display: flex;
    align-items: center;
    gap: 8px;
    color: var(--text-secondary);
    font-size: 12px;
    text-align: left;
    transition: background-color 0.1s ease, color 0.1s ease;
  }

  .fp-item:hover {
    background: var(--bg-hover);
    color: var(--text-primary);
  }

  .fp-item.checked {
    background: var(--bg-elevated);
    color: var(--text-primary);
  }

  .fp-check {
    width: 13px;
    height: 13px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: var(--accent-blue);
    flex-shrink: 0;
  }

  .fp-box {
    width: 13px;
    height: 13px;
    border-radius: 3px;
    border: 1px solid var(--border-strong);
    background: transparent;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: #ffffff;
    flex-shrink: 0;
  }

  .fp-box.on {
    background: var(--accent-blue);
    border-color: var(--accent-blue);
  }

  .fp-tag-label {
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .fp-divider {
    height: 1px;
    background: var(--border-subtle);
    margin: 5px 4px;
  }

  .fp-footer {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 6px 7px 3px;
    margin-top: 4px;
    border-top: 1px solid var(--border-subtle);
    font-size: 11.5px;
  }

  .fp-clear {
    color: var(--text-primary);
    font-weight: 500;
  }

  .fp-clear:hover {
    color: var(--accent-blue-hover);
  }

  .fp-reset {
    color: var(--text-muted);
  }

  .fp-reset:hover {
    color: var(--text-primary);
  }

  .tree-scroll {
    flex: 1;
    overflow-y: auto;
    padding: 2px 6px 10px;
    contain: content;
  }

  .tree-scroll.drag-root {
    background: rgba(47, 109, 246, 0.05);
  }

  .ungrouped-row {
    width: 100%;
    height: 29px;
    padding: 0 10px 0 12px;
    border-radius: 6px;
    display: flex;
    align-items: center;
    gap: 7px;
    color: var(--text-secondary);
    text-align: left;
  }

  .ungrouped-row.dragging {
    opacity: 0.45;
  }

  .ungrouped-row.drop-before {
    box-shadow: inset 0 2px 0 var(--accent-blue);
  }

  .ungrouped-row:hover {
    background: var(--bg-hover);
    color: var(--text-primary);
  }

  .ungrouped-row:focus-visible {
    outline: 2px solid var(--accent-blue);
    outline-offset: -2px;
  }

  .ungrouped-row.selected {
    background: var(--bg-active-row);
    color: var(--text-primary);
  }

  .ungrouped-row .row-icon {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: var(--text-secondary);
    flex-shrink: 0;
  }

  .ungrouped-row .label {
    font-size: 12.8px;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .live-dot {
    width: 6.5px;
    height: 6.5px;
    border-radius: 50%;
    background: var(--status-green);
    flex-shrink: 0;
  }

  .online-ring-dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    border: 1.5px solid var(--status-green);
    background: transparent;
    flex-shrink: 0;
    opacity: 0.9;
  }

  .empty-state {
    padding: 20px 12px;
    color: var(--text-muted);
    font-size: 12px;
    text-align: center;
  }

  .empty-state.error {
    color: var(--status-red);
  }

  .sidebar-footer {
    height: 30px;
    padding: 0 8px 0 10px;
    border-top: 1px solid var(--border-subtle);
    display: flex;
    align-items: center;
    justify-content: space-between;
    font-size: 11px;
    color: var(--text-muted);
    flex-shrink: 0;
  }

  .footer-btns {
    display: flex;
    align-items: center;
    gap: 2px;
  }

  .footer-btn {
    width: 22px;
    height: 22px;
    border-radius: 4px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: var(--text-muted);
  }

  .footer-btn:hover {
    background: var(--bg-elevated);
    color: var(--text-primary);
  }

  .resize-handle {
    position: absolute;
    top: 0;
    right: -3px;
    width: 6px;
    height: 100%;
    cursor: col-resize;
    z-index: 10;
  }

  .resize-handle:hover,
  .resize-handle.active {
    background: rgba(47, 109, 246, 0.35);
  }

  .fav-star {
    font-size: 10.5px;
    color: var(--status-amber);
    flex-shrink: 0;
    line-height: 1;
  }

  .offline-dot {
    width: 6.5px;
    height: 6.5px;
    border-radius: 50%;
    background: var(--status-red);
    flex-shrink: 0;
  }

  .checking-dot {
    width: 6.5px;
    height: 6.5px;
    border-radius: 50%;
    background: var(--status-amber);
    flex-shrink: 0;
  }
</style>
