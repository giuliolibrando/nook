<script lang="ts">
  import EnvironmentBadge from "./EnvironmentBadge.svelte";
  import { tr } from "../lib/i18n.svelte";
  import { protocolLabel } from "../lib/protocol";
  import TerminalSession from "./TerminalSession.svelte";
  import RemoteDesktopView from "./RemoteDesktopView.svelte";
  import SftpBrowserView from "./SftpBrowserView.svelte";
  import SpiceView from "./SpiceView.svelte";
  import { paneRects, type PaneRect } from "../lib/customLayout";
  import { store } from "../lib/stores.svelte";
  import type { AppTab } from "../lib/types";

  let {
    tab,
    visible,
  }: {
    tab: AppTab;
    visible: boolean;
  } = $props();

  let dragState = $state<{
    fromPaneId: string;
    title: string;
    x: number;
    y: number;
    overPaneId: string | null;
  } | null>(null);

  const panes = $derived(tab.workspacePanes ?? []);
  const focusedPaneId = $derived(store.activePane(tab)?.id ?? null);
  const layout = $derived(tab.workspaceLayout ?? "dual_horizontal");
  /** The places of the panes in a custom layout. */
  const rects = $derived(
    layout === "custom" && tab.workspaceCustomLayout ? paneRects(tab.workspaceCustomLayout) : [],
  );

  /** With 5px around every pane, as in the other layouts. */
  function placeStyle(rect: PaneRect | undefined): string | undefined {
    if (!rect) return undefined;
    const start = (pct: number) => `calc((100% - 5px) * ${pct / 100} + 5px)`;
    const size = (pct: number) => `calc((100% - 5px) * ${pct / 100} - 5px)`;
    return `position: absolute; left: ${start(rect.left)}; top: ${start(rect.top)}; width: ${size(rect.width)}; height: ${size(rect.height)};`;
  }

  function dotClass(status: AppTab["status"]): string {
    if (status === "connected") return "green";
    if (status === "connecting") return "amber";
    return "red";
  }

  function findPaneIdAtPoint(x: number, y: number): string | null {
    if (typeof document === "undefined" || !document.elementsFromPoint) return null;
    for (const el of document.elementsFromPoint(x, y)) {
      if (el instanceof HTMLElement && el.dataset.wsPaneId) {
        return el.dataset.wsPaneId;
      }
    }
    return null;
  }

  function startPaneDrag(paneId: string, title: string, e: PointerEvent): void {
    if (e.button !== 0 || typeof window === "undefined") return;
    if ((e.target as HTMLElement | null)?.closest("button")) return;
    e.preventDefault();
    const startX = e.clientX;
    const startY = e.clientY;
    let active = false;

    const onMove = (ev: PointerEvent) => {
      if (!active && Math.hypot(ev.clientX - startX, ev.clientY - startY) >= 6) {
        active = true;
      }
      if (active) {
        const hit = findPaneIdAtPoint(ev.clientX, ev.clientY);
        dragState = {
          fromPaneId: paneId,
          title,
          x: ev.clientX,
          y: ev.clientY,
          overPaneId: hit && hit !== paneId ? hit : null,
        };
      }
    };

    const onUp = (ev: PointerEvent) => {
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
      window.removeEventListener("pointercancel", onUp);
      if (active) {
        const targetPaneId = findPaneIdAtPoint(ev.clientX, ev.clientY);
        dragState = null;
        if (targetPaneId && targetPaneId !== paneId) {
          store.swapWorkspacePanes(tab.id, paneId, targetPaneId);
          store.setActivePane(tab.id, paneId);
        }
      }
    };

    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
    window.addEventListener("pointercancel", onUp);
  }
</script>

<!-- All layouts share the list, so that a pane that moves keeps its session and its view. -->
<div class={["ws-grid", `layout-${layout}`, !visible && "hidden", dragState && "is-dragging"]}>
  {#each panes as pane, idx (pane.paneId)}
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div
      class={[
        "ws-pane",
        layout === "split_stack" && idx === 0 && "span-full",
        focusedPaneId === pane.paneId && "focused",
        pane.tab.broadcast && "broadcast-on",
        dragState?.fromPaneId === pane.paneId && "dragging-source",
        dragState?.overPaneId === pane.paneId && "drop-target",
      ]}
      style={placeStyle(rects[idx])}
      data-ws-pane-id={pane.paneId}
      onmousedown={() => store.setActivePane(tab.id, pane.paneId)}
    >
      <div
        class="ws-pane-bar"
        title={tr("Drag header to swap pane position")}
        onpointerdown={(e) => startPaneDrag(pane.paneId, pane.tab.title, e)}
      >
        <span class="ws-pane-title">
          <span class={["ws-pane-dot", dotClass(pane.tab.status)]}></span>
          {#if store.environmentOf(pane.tab.connectionId)}
            <EnvironmentBadge environment={store.environmentOf(pane.tab.connectionId)!} />
          {/if}
          <span>
            {(pane.tab.shareMode ?? "none") === "none" ? pane.tab.title : store.sharedName(pane.tab)}{pane.tab.protocol ? ` (${protocolLabel(pane.tab.protocol)})` : ""}
          </span>
        </span>
        <span class="ws-pane-right">
          {#if pane.tab.shareMode && pane.tab.shareMode !== "none"}
            <span
              class="ws-share-tag"
              title={pane.tab.shareMode === "read_write"
                ? tr("Shared with the AI assistant (Read-Write)")
                : tr("Shared with the AI assistant (Read-Only)")}
            >
              AI{pane.tab.shareMode === "read_write" ? " ✎" : ""}
            </span>
          {/if}
          {#if pane.tab.kind === "terminal" && (tab.broadcast || pane.tab.broadcast)}
            <button
              type="button"
              class={["ws-bc-pill", pane.tab.broadcast && "on"]}
              title={pane.tab.broadcast
                ? tr("Included in Broadcast Command (click to exclude this terminal)")
                : tr("Excluded from Broadcast Command (click to include)")}
              onclick={(e) => {
                e.stopPropagation();
                store.toggleWorkspacePaneBroadcast(tab.id, pane.paneId);
              }}
            >
              <svg viewBox="0 0 16 16" width="11" height="11" fill="none" stroke="currentColor" stroke-width="1.5" aria-hidden="true">
                <circle cx="8" cy="8" r="1.4" fill="currentColor" stroke="none" />
                <path d="M5.4 5.4a3.7 3.7 0 0 0 0 5.2M10.6 5.4a3.7 3.7 0 0 1 0 5.2" stroke-linecap="round" />
              </svg>
              <span>{pane.tab.broadcast ? "BROADCAST" : "MUTED"}</span>
            </button>
          {/if}
          <span class="ws-drag-grip" aria-hidden="true">⋮⋮</span>
        </span>
      </div>

      <div class="ws-pane-body">
        {#if pane.tab.kind === "desktop" && pane.tab.desktopConfig?.protocol === "spice"}
          <SpiceView tab={pane.tab} {visible} />
        {:else if pane.tab.kind === "desktop"}
          <RemoteDesktopView
            tab={pane.tab}
            {visible}
            focused={visible && focusedPaneId === pane.paneId}
          />
        {:else if pane.tab.kind === "sftp"}
          <SftpBrowserView tab={pane.tab} {visible} />
        {:else}
          <TerminalSession
            tab={pane.tab}
            {visible}
            focused={visible && focusedPaneId === pane.paneId}
            hideMonitoringBar={!store.settings.ui_workspace_show_monitoring_bar}
          />
        {/if}
      </div>
    </div>
  {/each}
  {#each rects.slice(panes.length) as rect, idx (idx)}
    <div class="ws-pane" style={placeStyle(rect)}>
      <div class="ws-pane-placeholder">{tr("Empty pane")}</div>
    </div>
  {/each}
</div>

{#if dragState}
  <div
    class="ws-drag-ghost"
    style={`left: ${dragState.x + 12}px; top: ${dragState.y + 12}px;`}
    aria-hidden="true"
  >
    <span class="ws-pane-dot green"></span>
    <span>{dragState.title}</span>
  </div>
{/if}

<style>
  .ws-grid {
    position: relative;
    flex: 1;
    display: grid;
    gap: 5px;
    padding: 5px;
    min-width: 0;
    min-height: 0;
    background: var(--bg-app);
  }

  .ws-grid.hidden {
    display: none;
  }

  .ws-grid.layout-dual_horizontal {
    grid-template-columns: 1fr;
    grid-template-rows: repeat(2, minmax(0, 1fr));
  }

  .ws-grid.layout-triple_horizontal {
    grid-template-columns: 1fr;
    grid-template-rows: repeat(3, minmax(0, 1fr));
  }

  .ws-grid.layout-grid_2x2 {
    grid-template-columns: repeat(2, minmax(0, 1fr));
    grid-template-rows: repeat(2, minmax(0, 1fr));
  }

  .ws-grid.layout-split_stack {
    grid-template-columns: repeat(2, minmax(0, 1fr));
    grid-template-rows: repeat(2, minmax(0, 1fr));
  }

  .ws-pane {
    display: flex;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
    border-radius: 8px;
    border: 1px solid var(--border-subtle);
    overflow: hidden;
    background: var(--bg-app);
  }

  .ws-pane.span-full {
    grid-column: 1 / -1;
  }

  .ws-pane.focused {
    border-color: var(--border-strong);
  }

  .ws-pane.broadcast-on {
    border-color: color-mix(in srgb, var(--accent-blue) 62%, var(--border-subtle));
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
    color: color-mix(in srgb, var(--accent-blue) 45%, var(--text-primary));
    font-size: 10px;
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

  .ws-drag-grip {
    font-size: 12px;
    letter-spacing: -1px;
    color: var(--text-muted);
    opacity: 0.45;
    transition: opacity 120ms ease;
  }

  .ws-pane-bar:hover .ws-drag-grip {
    opacity: 0.9;
  }

  .ws-drag-ghost {
    position: fixed;
    z-index: 320;
    pointer-events: none;
    display: inline-flex;
    align-items: center;
    gap: 7px;
    padding: 6px 11px;
    border-radius: 7px;
    background: var(--bg-surface);
    border: 1px solid var(--accent-blue);
    box-shadow: 0 12px 28px rgba(0, 0, 0, 0.55);
    color: var(--text-primary);
    font-size: 12px;
    font-weight: 500;
    white-space: nowrap;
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

  .ws-grid.is-dragging .ws-pane-body {
    pointer-events: none;
    user-select: none;
    -webkit-user-select: none;
  }

</style>
