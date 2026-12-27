<script lang="ts">
  import { tr } from "../lib/i18n.svelte";
  import { store } from "../lib/stores.svelte";
  import type { GroupDto } from "../lib/types";

  const menu = $derived(store.groupContextMenu);
  const group = $derived<GroupDto | null>(menu?.group ?? null);
  const isExpanded = $derived(group ? Boolean(store.expandedGroups[group.id]) : false);

  const position = $derived.by(() => {
    if (!menu) return { left: 0, top: 0 };
    const vw = typeof window !== "undefined" ? window.innerWidth : 1280;
    const vh = typeof window !== "undefined" ? window.innerHeight : 800;
    const menuW = 216;
    const menuH = 300;
    return {
      left: Math.min(Math.max(8, menu.x), Math.max(8, vw - menuW - 8)),
      top: Math.min(Math.max(8, menu.y), Math.max(8, vh - menuH - 8)),
    };
  });

  const connections = $derived(
    // Not the devices that are known to be off.
    group ? store.connectionsOfGroup(group.id).filter((c) => store.deviceOnline(c) !== false) : [],
  );

  function close(): void {
    store.groupContextMenu = null;
  }

  function handleKeydown(e: KeyboardEvent): void {
    if (e.key === "Escape" && menu) {
      e.preventDefault();
      close();
    }
  }
</script>

<svelte:window onkeydown={handleKeydown} />

{#if menu && group}
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div
    class="gctx-menu"
    style="left: {position.left}px; top: {position.top}px"
    onclick={(e) => e.stopPropagation()}
    oncontextmenu={(e) => e.preventDefault()}
  >
    {#if connections.length > 0}
      <button
        type="button"
        class="gctx-item"
        onclick={() => {
          const targets = connections;
          close();
          void store.openConnections(targets);
        }}
      >
        <svg class="ico" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35">
          <path d="M4.5 3.3 12.2 8l-7.7 4.7V3.3Z" stroke-linecap="round" stroke-linejoin="round" />
        </svg>
        <span>{tr("Connect to All ({n})", { n: connections.length })}</span>
      </button>
      <div class="gctx-sep"></div>
    {/if}

    <button
      type="button"
      class="gctx-item"
      onclick={() => {
        const gid = group.id;
        close();
        store.openNewConnectionModal(gid);
      }}
    >
      <svg class="ico" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.5">
        <path d="M8 3.2v9.6M3.2 8h9.6" stroke-linecap="round" />
      </svg>
      <span>{tr("New Connection…")}</span>
    </button>

    <button
      type="button"
      class="gctx-item"
      onclick={() => {
        const gid = group.id;
        close();
        store.openGroupModal(gid);
      }}
    >
      <svg class="ico" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35" stroke-linejoin="round">
        <path d="M2 4.3A1.2 1.2 0 0 1 3.2 3.1h3l1.3 1.3h5.3A1.2 1.2 0 0 1 14 5.6v6a1.2 1.2 0 0 1-1.2 1.2H3.2A1.2 1.2 0 0 1 2 11.6V4.3Z" />
      </svg>
      <span>{tr("New Sub-Group…")}</span>
    </button>

    {#if group.is_dynamic}
      <button
        type="button"
        class="gctx-item"
        onclick={() => {
          const gid = group.id;
          close();
          void store.refreshDynamicFolderById(gid);
        }}
      >
        <svg class="ico" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round">
          <path d="M13 8a5 5 0 1 1-1.35-3.42" />
          <path d="M13 2.8v2.6h-2.6" />
        </svg>
        <span>{group.cluster ? tr("Refresh Cluster") : group.is_proxmox ? tr("Refresh Proxmox VE") : group.is_docker ? tr("Refresh Docker") : group.mesh ? tr("Refresh Private Network") : tr("Refresh Dynamic Script")}</span>
      </button>
    {/if}

    <div class="gctx-sep"></div>

    <button
      type="button"
      class="gctx-item"
      onclick={() => {
        const target = group;
        close();
        store.openEditGroupModal(target);
      }}
    >
      <svg class="ico" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35" stroke-linejoin="round">
        <path d="m11 2.6 2.4 2.4-7.5 7.5-3.1.7.7-3.1L11 2.6Z" />
      </svg>
      <span>
        {group.cluster
          ? tr("Edit Cluster…")
          : group.is_proxmox
            ? tr("Edit Proxmox VE…")
            : group.is_docker
            ? tr("Edit Docker…")
            : group.mesh
            ? tr("Edit Private Network…")
            : group.is_dynamic
              ? tr("Edit Dynamic Script…")
              : tr("Edit Group…")}
      </span>
    </button>

    <button
      type="button"
      class="gctx-item"
      onclick={() => {
        const gid = group.id;
        close();
        store.toggleGroup(gid);
      }}
    >
      <svg class="ico" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round">
        {#if isExpanded}
          <path d="m4.5 9.5 3.5-3.5 3.5 3.5" />
        {:else}
          <path d="m4.5 6.5 3.5 3.5 3.5-3.5" />
        {/if}
      </svg>
      <span>{isExpanded ? tr("Collapse Group") : tr("Expand Group")}</span>
    </button>

    {#if !group.cluster}
      <button
        type="button"
        class="gctx-item"
        onclick={() => {
          const groupId = group.id;
          close();
          store.exportTarget = { groupId };
        }}
      >
        <svg class="ico" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35">
          <path d="M8 10V2.8M5.2 5.4 8 2.6l2.8 2.8M3 9.8v2.4a1.2 1.2 0 0 0 1.2 1.2h7.6a1.2 1.2 0 0 0 1.2-1.2V9.8" stroke-linecap="round" stroke-linejoin="round" />
        </svg>
        <span>{tr("Export…")}</span>
      </button>
    {/if}

    <div class="gctx-sep"></div>

    <button
      type="button"
      class="gctx-item danger"
      onclick={() => {
        const target = group;
        close();
        void store.deleteGroupById(target);
      }}
    >
      <svg class="ico" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35" stroke-linecap="round" stroke-linejoin="round">
        <path d="M3 4.5h10M6.2 4.5V3.1h3.6v1.4M4.8 4.5l.6 8.3h5.2l.6-8.3" />
      </svg>
      <span>{group.cluster ? tr("Delete Cluster") : tr("Delete Group")}</span>
    </button>
  </div>
{/if}

<style>
  .gctx-menu {
    position: fixed;
    z-index: 145;
    width: 214px;
    padding: 5px;
    border-radius: 10px;
    background: var(--bg-sidebar);
    border: 1px solid var(--border-strong);
    box-shadow:
      0 18px 46px rgba(0, 0, 0, 0.65),
      0 2px 8px rgba(0, 0, 0, 0.35);
    display: flex;
    flex-direction: column;
    gap: 1px;
  }

  .gctx-item {
    width: 100%;
    height: 30px;
    padding: 0 9px;
    border-radius: 6px;
    display: flex;
    align-items: center;
    gap: 9px;
    color: var(--text-primary);
    font-size: 12.5px;
    text-align: left;
    transition: background-color 0.1s ease;
  }

  .gctx-item:hover {
    background: var(--bg-hover);
  }

  .gctx-item.danger {
    color: var(--status-red);
  }

  .gctx-item.danger:hover {
    background: rgba(241, 92, 92, 0.14);
  }

  .ico {
    width: 14px;
    height: 14px;
    color: var(--text-secondary);
    flex-shrink: 0;
  }

  .gctx-item.danger .ico {
    color: var(--status-red);
  }

  .gctx-sep {
    height: 1px;
    background: var(--border-subtle);
    margin: 4px 6px;
  }
</style>
