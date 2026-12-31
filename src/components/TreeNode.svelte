<script lang="ts">
  import EnvironmentBadge from "./EnvironmentBadge.svelte";
  import { environmentFrom } from "../lib/environment";
  import { tr, trBackend } from "../lib/i18n.svelte";
  import { addressOf, protocolLabel } from "../lib/protocol";
  import RowBlock from "./RowBlock.svelte";
  import TreeNode from "./TreeNode.svelte";
  import ConnectionIcon from "./ConnectionIcon.svelte";
  import { resolveFaClass } from "../lib/iconCatalog";
  import { rowBlocks } from "../lib/rowBlocks";
  import { store } from "../lib/stores.svelte";
  import type { ConnectionDto, GroupTreeNode } from "../lib/types";

  const TREE_BASE_PAD = 8;
  const TREE_INDENT_STEP = 16;
  // Group rows have a 1px transparent border + 12px chevron + 7px gap = 20px before the icon.
  // Connections inside a group (effective depth = depth + 1) align their icon with sibling sub-group icons.
  const TREE_ICON_OFFSET = 20;

  let {
    node,
    depth = 0,
    activeIds,
    sharedIds,
    searchActive,
    filtersActive,
  }: {
    node: GroupTreeNode;
    depth?: number;
    activeIds: Set<string>;
    sharedIds?: Set<string>;
    searchActive?: boolean;
    filtersActive?: boolean;
  } = $props();

  let dragOverGroup = $state(false);
  let dragOverConnId = $state<string | null>(null);

  const isExpanded = $derived(
    (searchActive ?? store.searchQuery.trim().length > 0) ||
      (filtersActive ?? store.hasActiveFilters()) ||
      Boolean(store.expandedGroups[node.group.id]),
  );

  const isRefreshing = $derived(Boolean(store.refreshingGroups[node.group.id]));
  const effectiveSharedIds = $derived(sharedIds ?? store.sharedConnectionIds());

  const customGroupIcon = $derived.by(() => {
    const raw = node.group.icon?.trim() ?? "";
    if (!raw) return null;
    if (/[^\x20-\x7E]/.test(raw)) return { kind: "emoji" as const, value: raw };
    const faClass = resolveFaClass(raw);
    if (faClass) return { kind: "fa" as const, value: faClass };
    return null;
  });

  const isNamespace = $derived(!node.group.cluster && store.clusterOf(node.group) !== null);

  /** Why the devices of the private network could not be read. */
  const networkError = $derived(node.group.mesh ? node.group.dynamic_last_error : null);

  /** The class and the meaning of the dot after the name. */
  function dotOf(conn: ConnectionDto): [string, string] | null {
    const checked = store.onlineCheckMap[conn.id];
    if (checked === "checking") return ["checking-dot", tr("Checking…")];
    if (checked === "online") return ["online-ring-dot", tr("Reachable (not connected)")];
    if (checked === "offline") return ["offline-dot", tr("Offline")];
    const online = store.deviceOnline(conn);
    if (online === undefined) return null;
    if (online === null) return ["idle-dot", tr("The network connects to it when it is used")];
    return online
      ? ["online-ring-dot", tr("Online in the network")]
      : ["idle-dot off", tr("Offline in the network")];
  }

  function isPod(conn: ConnectionDto): boolean {
    return conn.is_dynamic && conn.protocol === "kubernetes";
  }

  function isProxmoxGroup(name: string, icon: string | null): boolean {
    if (node.group.is_proxmox) return true;
    const low = name.toLowerCase();
    return low.includes("proxmox") || (icon?.toLowerCase().includes("proxmox") ?? false);
  }

  function isNodeGroup(name: string, icon: string | null): boolean {
    const low = name.toLowerCase();
    const lowIcon = icon?.toLowerCase() ?? "";
    return (
      lowIcon === "server" ||
      lowIcon === "network-server-symbolic" ||
      /^pve\d/i.test(low) ||
      /^proxmox\d/i.test(low) ||
      low.includes("node")
    );
  }

  function handleConnDragStart(e: DragEvent, conn: ConnectionDto): void {
    store.draggingConnectionId = conn.id;
    e.dataTransfer?.setData("text/plain", conn.id);
    if (e.dataTransfer) {
      e.dataTransfer.effectAllowed = "move";
    }
  }

  function handleConnDragEnd(): void {
    store.draggingConnectionId = null;
    dragOverGroup = false;
    dragOverConnId = null;
  }

  function handleGroupDragOver(e: DragEvent): void {
    if (!store.draggingConnectionId) return;
    e.preventDefault();
    if (e.dataTransfer) e.dataTransfer.dropEffect = "move";
    dragOverGroup = true;
  }

  function handleGroupDrop(e: DragEvent): void {
    e.preventDefault();
    e.stopPropagation();
    dragOverGroup = false;
    const draggedId = store.draggingConnectionId || e.dataTransfer?.getData("text/plain");
    store.draggingConnectionId = null;
    if (!draggedId) return;
    void store.dropConnections(draggedId, node.group.id, null);
  }

  function handleConnDragOver(e: DragEvent, targetConn: ConnectionDto): void {
    if (!store.draggingConnectionId || store.draggingConnectionId === targetConn.id) return;
    e.preventDefault();
    e.stopPropagation();
    if (e.dataTransfer) e.dataTransfer.dropEffect = "move";
    dragOverConnId = targetConn.id;
  }

  function handleConnDrop(e: DragEvent, targetConn: ConnectionDto): void {
    e.preventDefault();
    e.stopPropagation();
    dragOverConnId = null;
    const draggedId = store.draggingConnectionId || e.dataTransfer?.getData("text/plain");
    store.draggingConnectionId = null;
    if (!draggedId || draggedId === targetConn.id) return;
    void store.dropConnections(draggedId, targetConn.group_id, targetConn.id);
  }
</script>

<div class="tree-group">
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div
    class={["group-header-row", dragOverGroup && "drag-target"]}
    style="padding-left: {TREE_BASE_PAD + depth * TREE_INDENT_STEP}px"
    ondragover={handleGroupDragOver}
    ondragleave={() => (dragOverGroup = false)}
    ondrop={handleGroupDrop}
    oncontextmenu={(e) => {
      e.preventDefault();
      e.stopPropagation();
      store.contextMenu = null;
      store.tabContextMenu = null;
      store.groupContextMenu = { x: e.clientX, y: e.clientY, group: node.group };
    }}
  >
    <button
      class="tree-row group-row"
      data-group={node.group.id}
      aria-expanded={isExpanded}
      onclick={() => store.toggleGroup(node.group.id)}
      title={node.group.dynamic_last_error
        ? tr("{name} — Last refresh error: {dynamic_last_error}", { name: node.group.name, dynamic_last_error: trBackend(node.group.dynamic_last_error) })
        : (node.group.description ?? node.group.name)}
    >
      <span class={["chevron", isExpanded && "open"]}>
        <svg viewBox="0 0 12 12" width="10" height="10" fill="none" stroke="currentColor" stroke-width="1.6">
          <path d="M4.2 2.8 7.8 6l-3.6 3.2" stroke-linecap="round" stroke-linejoin="round" />
        </svg>
      </span>

      <span class="row-icon">
        {#if customGroupIcon?.kind === "emoji"}
          <span class="group-emoji" aria-hidden="true">{customGroupIcon.value}</span>
        {:else if customGroupIcon?.kind === "fa"}
          <i class={[customGroupIcon.value, "fa-group-icon"]} aria-hidden="true"></i>
        {:else if node.group.cluster}
          <svg viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.15" stroke-linecap="round" stroke-linejoin="round" data-icon-kind="cluster">
            <path d="m8 1.3 5.2 2.5 1.3 5.6-3.6 4.6H5.1L1.5 9.4l1.3-5.6L8 1.3Z" />
            <circle cx="8" cy="8" r="2.6" />
            <path d="M8 3.6v2.8M8 9.6v2.8M3.8 6.6l2.7.9M9.5 8.5l2.7.9M3.8 9.4l2.7-.9M9.5 7.5l2.7-.9" />
          </svg>
        {:else if isNamespace}
          <svg viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.35" stroke-linecap="round" stroke-linejoin="round" data-icon-kind="namespace">
            <path d="M5.2 2.4H3.8a1.4 1.4 0 0 0-1.4 1.4v1.4M10.8 2.4h1.4a1.4 1.4 0 0 1 1.4 1.4v1.4M2.4 10.8v1.4a1.4 1.4 0 0 0 1.4 1.4h1.4M13.6 10.8v1.4a1.4 1.4 0 0 1-1.4 1.4h-1.4M2.4 7.3v1.4M13.6 7.3v1.4M7.3 2.4h1.4M7.3 13.6h1.4" />
          </svg>
        {:else if isNodeGroup(node.group.name, node.group.icon)}
          <svg viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.35">
            <rect x="2.2" y="2.8" width="11.6" height="4.4" rx="1" />
            <rect x="2.2" y="8.8" width="11.6" height="4.4" rx="1" />
            <circle cx="4.5" cy="5" r="0.6" fill="currentColor" stroke="none" />
            <circle cx="4.5" cy="11" r="0.6" fill="currentColor" stroke="none" />
          </svg>
        {:else if isProxmoxGroup(node.group.name, node.group.icon)}
          <svg viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round">
            <path d="M2.8 4.2 6.6 8l-3.8 3.8M5 4.2 8.2 7.4M5 11.8 8.2 8.6" />
            <path d="M13.2 4.2 9.4 8l3.8 3.8M11 4.2 7.8 7.4M11 11.8 7.8 8.6" />
          </svg>
        {:else}
          <svg viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.35" stroke-linejoin="round">
            <path d="M2 4.2A1.2 1.2 0 0 1 3.2 3h3.2l1.4 1.5h5A1.2 1.2 0 0 1 14 5.7v6.1a1.2 1.2 0 0 1-1.2 1.2H3.2A1.2 1.2 0 0 1 2 11.8V4.2Z" />
          </svg>
        {/if}
      </span>

      <span class="row-label">{node.group.name}</span>
      {#if environmentFrom(node.group.environment)}
        <EnvironmentBadge environment={environmentFrom(node.group.environment)!} />
      {/if}

      {#if node.group.is_dynamic}
        <span class={["dyn-tag", node.group.dynamic_last_error && "err"]}>
          {node.group.cluster ? "k8s" : node.group.is_proxmox ? "pve" : node.group.is_docker ? "docker" : node.group.mesh ? node.group.mesh : "dyn"}
        </span>
      {/if}
    </button>

    {#if node.group.is_dynamic}
      <button
        class={["refresh-btn", isRefreshing && "spinning"]}
        title={isRefreshing ? tr("Refreshing…") : node.group.cluster ? tr("Refresh cluster") : tr("Refresh dynamic folder")}
        aria-label={tr("Refresh {name}", { name: node.group.name })}
        disabled={isRefreshing}
        onclick={(e) => {
          e.stopPropagation();
          void store.refreshDynamicFolderById(node.group.id);
        }}
      >
        <svg viewBox="0 0 16 16" width="13" height="13" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round">
          <path d="M13 8a5 5 0 1 1-1.35-3.42" />
          <path d="M13 2.8v2.6h-2.6" />
        </svg>
      </button>
    {/if}
  </div>

  {#if isExpanded}
    {#if networkError}
      <div class="network-error" style="padding-left: {TREE_BASE_PAD + (depth + 1) * TREE_INDENT_STEP + TREE_ICON_OFFSET}px">
        <span>{trBackend(networkError)}</span>
        <button type="button" onclick={() => void store.refreshDynamicFolderById(node.group.id)}>{tr("Retry")}</button>
      </div>
    {/if}
    {#each node.children as child (child.group.id)}
      <TreeNode
        node={child}
        depth={depth + 1}
        {activeIds}
        sharedIds={effectiveSharedIds}
        {searchActive}
        {filtersActive}
      />
    {/each}

    {#each rowBlocks(node.connections, store.connections.length) as rows, i (i)}
      <RowBlock count={rows.length} total={store.connections.length}>
        {#each rows as conn (conn.id)}
          <button
            data-conn={conn.id}
            class={[
              "tree-row",
              "conn-row",
              store.selectedConnectionIds.includes(conn.id) && "selected",
              (networkError || store.deviceOnline(conn) === false) && "is-offline",
              store.draggingConnectionId === conn.id && "dragging",
              dragOverConnId === conn.id && "drop-before",
            ]}
            style="padding-left: {TREE_BASE_PAD + (depth + 1) * TREE_INDENT_STEP + TREE_ICON_OFFSET}px"
            draggable={store.splitMode === "none"}
            onpointerdown={(e) => store.startConnectionPointerDrag(conn, e)}
            ondragstart={(e) => handleConnDragStart(e, conn)}
            ondragend={handleConnDragEnd}
            ondragover={(e) => handleConnDragOver(e, conn)}
            ondragleave={() => {
              if (dragOverConnId === conn.id) dragOverConnId = null;
            }}
            ondrop={(e) => handleConnDrop(e, conn)}
            onclick={(e) => store.selectConnection(conn.id, e)}
            ondblclick={() => void store.openConnection(conn)}
            oncontextmenu={(e) => {
              e.preventDefault();
              e.stopPropagation();
              store.openConnectionMenu(conn, e.clientX, e.clientY);
            }}
            title={isPod(conn)
              ? tr("{name} ({description})\nDouble-click to choose a container and connect", { name: conn.name, description: conn.description ?? tr("Unknown") })
              : `${conn.name} — ${protocolLabel(conn.protocol)} (${conn.username ? `${conn.username}@` : ""}${addressOf(conn)})\n${tr("Double-click to connect · Right-click for options · Drag to move")}`}
          >
            <span class="row-icon">
              <ConnectionIcon {conn} />
            </span>

            <span class="row-label">{conn.name}</span>
            {#if store.environmentOf(conn.id)}
              <EnvironmentBadge environment={store.environmentOf(conn.id)!} />
            {/if}
            {#if isPod(conn) && conn.description}
              <span class="pod-status">({conn.description})</span>
            {/if}

            {#if conn.is_pinned}
              <span class="fav-star" title={tr("Favorite")}>★</span>
            {/if}

            {#if activeIds.has(conn.id)}
              <span class="live-dot" title={tr("Connected")}></span>
            {:else}
              {@render statusDot(dotOf(conn))}
            {/if}

            <span class="row-trailing">
              {#if effectiveSharedIds.has(conn.id)}
                <span class="shared-indicator" data-shared-indicator="true" title={tr("Session shared")}>
                  <svg viewBox="0 0 16 16" width="13" height="13" fill="none" stroke="currentColor" stroke-width="1.3">
                    <rect x="2" y="4" width="12" height="8" rx="1.2" />
                    <path d="M4.5 7h1M7.5 7h1M10.5 7h1M5 9.5h6" stroke-linecap="round" />
                  </svg>
                </span>
              {:else if conn.protocol !== "ssh" && !isPod(conn)}
                <span class="proto-pill">{protocolLabel(conn.protocol).toLowerCase()}</span>
              {/if}
            </span>
          </button>
        {/each}
      </RowBlock>
    {/each}
  {/if}
</div>

{#snippet statusDot(dot: [string, string] | null)}
  {#if dot}
    <span class={dot[0]} role="img" aria-label={dot[1]} title={dot[1]}></span>
  {/if}
{/snippet}

<style>
  .tree-group {
    contain: layout style;
  }

  .tree-row {
    width: 100%;
    height: 29px;
    padding-right: 10px;
    border-radius: 6px;
    display: flex;
    align-items: center;
    gap: 7px;
    color: var(--text-secondary);
    text-align: left;
  }

  .tree-row:hover {
    background: var(--bg-hover);
    color: var(--text-primary);
  }

  .group-header-row {
    display: flex;
    align-items: center;
    padding-right: 4px;
    border-radius: 6px;
    border: 1px solid transparent;
  }

  .group-header-row:hover {
    background: var(--bg-hover);
  }

  .group-header-row.drag-target {
    background: rgba(47, 109, 246, 0.16);
    border-color: var(--accent-blue);
  }

  .group-header-row .group-row {
    flex: 1;
    min-width: 0;
    padding-right: 4px;
  }

  .group-header-row .group-row:hover {
    background: transparent;
  }

  .dyn-tag {
    font-size: 11px;
    font-weight: 400;
    color: var(--text-muted);
    flex-shrink: 0;
  }

  .dyn-tag.err {
    color: var(--status-red);
  }

  .refresh-btn {
    width: 22px;
    height: 22px;
    border-radius: 5px;
    color: var(--text-muted);
    font-size: 13px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }

  .refresh-btn:hover:not(:disabled) {
    background: color-mix(in srgb, var(--text-primary) 8%, transparent);
    color: var(--text-primary);
  }

  .refresh-btn.spinning {
    animation: spin-refresh 0.8s linear infinite;
    color: var(--accent-blue);
  }

  @keyframes spin-refresh {
    to {
      transform: rotate(360deg);
    }
  }

  .group-row {
    color: var(--text-primary);
    font-weight: 500;
  }

  .tree-row:focus-visible {
    outline: 2px solid var(--accent-blue);
    outline-offset: -2px;
  }

  .conn-row.selected {
    background: var(--bg-active-row);
    color: var(--text-primary);
  }

  .conn-row.dragging {
    opacity: 0.45;
  }

  .conn-row.drop-before {
    box-shadow: inset 0 2px 0 var(--accent-blue);
  }

  .chevron {
    width: 12px;
    height: 12px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: var(--text-muted);
    flex-shrink: 0;
  }

  .chevron.open {
    transform: rotate(90deg);
  }

  .row-icon {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: var(--text-secondary);
    flex-shrink: 0;
  }

  .group-emoji {
    font-size: 13px;
    line-height: 1;
  }

  .fa-group-icon {
    font-size: 12.5px;
    width: 14px;
    text-align: center;
    line-height: 1;
  }

  .row-label {
    font-size: 12.8px;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    min-width: 0;
  }

  .pod-status {
    color: var(--text-muted);
    font-size: 11.8px;
    white-space: nowrap;
    flex-shrink: 0;
  }

  .live-dot {
    width: 6.5px;
    height: 6.5px;
    border-radius: 50%;
    background: var(--status-green);
    flex-shrink: 0;
    margin-left: 2px;
  }

  .online-ring-dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    border: 1.5px solid var(--status-green);
    background: transparent;
    flex-shrink: 0;
    margin-left: 2px;
    opacity: 0.9;
  }

  .conn-row.is-offline .row-label {
    opacity: 0.75;
  }

  .network-error {
    padding: 3px 10px 6px 0;
    font-size: 11.5px;
    line-height: 1.4;
    color: var(--text-muted);
    overflow-wrap: anywhere;
  }

  .network-error button {
    margin-left: 4px;
    color: var(--accent-blue);
    text-decoration: underline;
  }

  .idle-dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    border: 1.5px dashed var(--text-muted);
    flex-shrink: 0;
    margin-left: 2px;
  }

  .idle-dot.off {
    border: 0;
    background: var(--text-muted);
  }

  .offline-dot {
    width: 6.5px;
    height: 6.5px;
    border-radius: 50%;
    background: var(--status-red);
    flex-shrink: 0;
    margin-left: 2px;
  }

  .checking-dot {
    width: 6.5px;
    height: 6.5px;
    border-radius: 50%;
    background: var(--status-amber);
    flex-shrink: 0;
    margin-left: 2px;
    animation: pulse-dot 0.9s ease-in-out infinite alternate;
  }

  .fav-star {
    font-size: 10.5px;
    color: var(--status-amber);
    flex-shrink: 0;
    line-height: 1;
  }

  @keyframes pulse-dot {
    from {
      opacity: 0.35;
    }
    to {
      opacity: 1;
    }
  }

  .row-trailing {
    margin-left: auto;
    display: inline-flex;
    align-items: center;
    color: var(--text-muted);
    flex-shrink: 0;
  }

  .shared-indicator {
    display: inline-flex;
    align-items: center;
    color: var(--accent-blue);
  }

  .proto-pill {
    font-size: 9.5px;
    text-transform: uppercase;
    letter-spacing: 0.03em;
    padding: 1px 5px;
    border-radius: 4px;
    background: color-mix(in srgb, var(--text-primary) 5%, transparent);
    color: var(--text-muted);
  }
</style>
