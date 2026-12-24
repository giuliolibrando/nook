<script lang="ts">
  import { tr } from "../lib/i18n.svelte";
  import { protocolLabel } from "../lib/protocol";
  import Self from "./WorkspaceCustomTree.svelte";
  import TerminalSession from "./TerminalSession.svelte";
  import RemoteDesktopView from "./RemoteDesktopView.svelte";
  import SftpBrowserView from "./SftpBrowserView.svelte";
  import { store } from "../lib/stores.svelte";
  import type { AppTab, CustomLayoutNode, WorkspacePaneItem } from "../lib/types";

  interface Props {
    node: CustomLayoutNode;
    paneIdToIndex: Map<string, number>;
    panes: WorkspacePaneItem[];
    workspaceTab: AppTab;
    visible: boolean;
    focusedPaneId: string | null;
    dragFromPaneId: string | null;
    dragOverPaneId: string | null;
    onfocus: (paneId: string) => void;
    onstartDrag: (paneId: string, title: string, e: PointerEvent) => void;
  }

  let {
    node,
    paneIdToIndex,
    panes,
    workspaceTab,
    visible,
    focusedPaneId,
    dragFromPaneId,
    dragOverPaneId,
    onfocus,
    onstartDrag,
  }: Props = $props();

  function dotClass(status: AppTab["status"]): string {
    if (status === "connected") return "green";
    if (status === "connecting") return "amber";
    return "red";
  }

  const leafPane = $derived.by(() => {
    if (node.type !== "pane") return null;
    const idx = paneIdToIndex.get(node.id);
    return idx !== undefined ? (panes[idx] ?? null) : null;
  });
</script>

{#if node.type === "pane"}
  {#if leafPane}
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div
      class={[
        "ws-pane",
        focusedPaneId === leafPane.paneId && "focused",
        leafPane.tab.broadcast && "broadcast-on",
        dragFromPaneId === leafPane.paneId && "dragging-source",
        dragOverPaneId === leafPane.paneId && "drop-target",
      ]}
      data-ws-pane-id={leafPane.paneId}
      onmousedown={() => onfocus(leafPane.paneId)}
    >
      <div
        class="ws-pane-bar"
        title={tr("Drag header to swap pane position")}
        onpointerdown={(e) => onstartDrag(leafPane.paneId, leafPane.tab.title, e)}
      >
        <span class="ws-pane-title">
          <span class={["ws-pane-dot", dotClass(leafPane.tab.status)]}></span>
          <span>
            {(leafPane.tab.shareMode ?? "none") === "none" ? leafPane.tab.title : store.sharedName(leafPane.tab)}{leafPane.tab.protocol ? ` (${protocolLabel(leafPane.tab.protocol)})` : ""}
          </span>
        </span>
        <span class="ws-pane-right">
          {#if leafPane.tab.shareMode && leafPane.tab.shareMode !== "none"}
            <span
              class="ws-share-tag"
              title={leafPane.tab.shareMode === "read_write"
                ? tr("Shared with the AI assistant (Read-Write)")
                : tr("Shared with the AI assistant (Read-Only)")}
            >
              AI {leafPane.tab.shareMode === "read_write" ? "RW" : "RO"}
            </span>
          {/if}
          {#if leafPane.tab.kind === "terminal" && (workspaceTab.broadcast || leafPane.tab.broadcast)}
            <button
              type="button"
              class={["ws-bc-pill", leafPane.tab.broadcast && "on"]}
              title={leafPane.tab.broadcast
                ? tr("Included in Broadcast Command (click to exclude this terminal)")
                : tr("Excluded from Broadcast Command (click to include)")}
              onclick={(e) => {
                e.stopPropagation();
                store.toggleWorkspacePaneBroadcast(workspaceTab.id, leafPane.paneId);
              }}
            >
              <svg viewBox="0 0 16 16" width="11" height="11" fill="none" stroke="currentColor" stroke-width="1.5" aria-hidden="true">
                <circle cx="8" cy="8" r="1.4" fill="currentColor" stroke="none" />
                <path d="M5.4 5.4a3.7 3.7 0 0 0 0 5.2M10.6 5.4a3.7 3.7 0 0 1 0 5.2" stroke-linecap="round" />
              </svg>
              <span>{leafPane.tab.broadcast ? "BROADCAST" : "MUTED"}</span>
            </button>
          {/if}
          <span class="ws-drag-grip" aria-hidden="true">⋮⋮</span>
        </span>
      </div>

      <div class="ws-pane-body">
        {#if leafPane.tab.kind === "desktop"}
          <RemoteDesktopView
            tab={leafPane.tab}
            {visible}
            focused={visible && focusedPaneId === leafPane.paneId}
          />
        {:else if leafPane.tab.kind === "sftp"}
          <SftpBrowserView tab={leafPane.tab} {visible} />
        {:else}
          <TerminalSession
            tab={leafPane.tab}
            {visible}
            focused={visible && focusedPaneId === leafPane.paneId}
            hideMonitoringBar={!store.settings.ui_workspace_show_monitoring_bar}
          />
        {/if}
      </div>
    </div>
  {:else}
    <div class="ws-pane empty-leaf">
      <div class="ws-pane-placeholder">{tr("Empty pane")}</div>
    </div>
  {/if}
{:else}
  <div class={["wct-split", node.direction === "vertical" ? "dir-vertical" : "dir-horizontal"]}>
    <div class="wct-branch" style={`flex: ${node.ratio} 1 0%;`}>
      <Self
        node={node.first}
        {paneIdToIndex}
        {panes}
        {workspaceTab}
        {visible}
        {focusedPaneId}
        {dragFromPaneId}
        {dragOverPaneId}
        {onfocus}
        {onstartDrag}
      />
    </div>
    <div class="wct-branch" style={`flex: ${100 - node.ratio} 1 0%;`}>
      <Self
        node={node.second}
        {paneIdToIndex}
        {panes}
        {workspaceTab}
        {visible}
        {focusedPaneId}
        {dragFromPaneId}
        {dragOverPaneId}
        {onfocus}
        {onstartDrag}
      />
    </div>
  </div>
{/if}

<style>
  .wct-split {
    flex: 1;
    display: flex;
    gap: 5px;
    min-width: 0;
    min-height: 0;
  }

  .wct-split.dir-vertical {
    flex-direction: row;
  }

  .wct-split.dir-horizontal {
    flex-direction: column;
  }

  .wct-branch {
    display: flex;
    min-width: 0;
    min-height: 0;
  }

  .ws-pane {
    flex: 1;
    display: flex;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
    border-radius: 8px;
    border: 1px solid var(--border-subtle);
    overflow: hidden;
    background: var(--bg-app);
  }

  .ws-pane.focused {
    border-color: var(--border-strong);
  }

  .ws-pane.broadcast-on {
    border-color: color-mix(in srgb, var(--accent-blue) 62%, var(--border-subtle));
  }

  .ws-pane.dragging-source {
    opacity: 0.45;
  }

  .ws-pane.drop-target {
    border-color: var(--accent-blue);
    box-shadow: inset 0 0 0 1px color-mix(in srgb, var(--accent-blue) 50%, transparent);
  }

  .ws-pane-bar {
    height: 26px;
    padding: 0 10px;
    display: flex;
    align-items: center;
    justify-content: space-between;
    background: var(--bg-chrome);
    border-bottom: 1px solid var(--border-subtle);
    font-size: 11.5px;
    font-weight: 500;
    color: var(--text-secondary);
    flex-shrink: 0;
    cursor: grab;
  }

  .ws-pane-bar:active {
    cursor: grabbing;
  }

  .ws-pane.focused .ws-pane-bar {
    color: var(--text-primary);
  }

  .ws-pane-title {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    min-width: 0;
  }

  .ws-pane-right {
    display: inline-flex;
    align-items: center;
    gap: 8px;
  }

  .ws-share-tag {
    padding: 1px 6px;
    border-radius: 5px;
    background: color-mix(in srgb, var(--accent-blue) 20%, transparent);
    color: var(--accent-blue);
    font-size: 9.5px;
    font-weight: 700;
    letter-spacing: 0.03em;
  }

  .ws-bc-pill {
    height: 18px;
    padding: 0 7px;
    border-radius: 999px;
    border: 1px solid color-mix(in srgb, var(--text-primary) 14%, transparent);
    background: color-mix(in srgb, var(--text-primary) 6%, transparent);
    color: var(--text-muted);
    font-size: 9.5px;
    font-weight: 700;
    letter-spacing: 0.05em;
    display: inline-flex;
    align-items: center;
    gap: 4px;
    cursor: pointer;
  }

  .ws-bc-pill.on {
    background: color-mix(in srgb, var(--accent-blue) 22%, transparent);
    border-color: color-mix(in srgb, var(--accent-blue) 65%, transparent);
    color: var(--text-primary);
  }

  .ws-drag-grip {
    font-size: 12px;
    letter-spacing: -1px;
    color: var(--text-muted);
    opacity: 0.45;
  }

  .ws-pane-bar:hover .ws-drag-grip {
    opacity: 0.9;
  }

  .ws-pane-dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    flex-shrink: 0;
  }

  .ws-pane-dot.green {
    background: var(--status-green);
  }

  .ws-pane-dot.amber {
    background: var(--status-amber);
  }

  .ws-pane-dot.red {
    background: var(--status-red);
  }

  .ws-pane-body {
    flex: 1;
    display: flex;
    min-width: 0;
    min-height: 0;
  }

  .ws-pane-placeholder {
    flex: 1;
    display: flex;
    align-items: center;
    justify-content: center;
    font-size: 12.5px;
    color: var(--text-muted);
  }
</style>
