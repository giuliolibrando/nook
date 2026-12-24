<script lang="ts">
  import { tr } from "../lib/i18n.svelte";
  import Self from "./CustomLayoutNodeEditor.svelte";
  import type { CustomLayoutNode } from "../lib/types";

  interface Props {
    node: CustomLayoutNode;
    paneIndexMap: Map<string, number>;
    totalPanes: number;
    selectedPaneId: string;
    widthPct?: number;
    heightPct?: number;
    onselect: (paneId: string) => void;
    onsplit: (paneId: string, dir: "horizontal" | "vertical") => void;
    ondelete: (paneId: string) => void;
    onresize: (splitId: string, rawPct: number) => void;
  }

  let {
    node,
    paneIndexMap,
    totalPanes,
    selectedPaneId,
    widthPct = 100,
    heightPct = 100,
    onselect,
    onsplit,
    ondelete,
    onresize,
  }: Props = $props();

  let splitEl = $state<HTMLDivElement | null>(null);
  let dragging = $state(false);

  function startResize(splitId: string, direction: "horizontal" | "vertical", e: PointerEvent): void {
    if (e.button !== 0 || !splitEl || typeof window === "undefined") return;
    e.preventDefault();
    e.stopPropagation();
    dragging = true;
    const container = splitEl;

    const update = (ev: PointerEvent) => {
      const rect = container.getBoundingClientRect();
      const pct =
        direction === "vertical"
          ? ((ev.clientX - rect.left) / Math.max(1, rect.width)) * 100
          : ((ev.clientY - rect.top) / Math.max(1, rect.height)) * 100;
      onresize(splitId, pct);
    };

    update(e);

    const onMove = (ev: PointerEvent) => update(ev);
    const onUp = () => {
      dragging = false;
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
      window.removeEventListener("pointercancel", onUp);
    };

    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
    window.addEventListener("pointercancel", onUp);
  }
</script>

{#if node.type === "pane"}
  <div
    class={["cl-pane", selectedPaneId === node.id && "selected"]}
    role="button"
    tabindex="0"
    onclick={() => onselect(node.id)}
    onkeydown={(e) => {
      if (e.key === "Enter" || e.key === " ") {
        e.preventDefault();
        onselect(node.id);
      }
    }}
  >
    {#if selectedPaneId === node.id}
      <div class="cl-pane-tools">
        <button
          type="button"
          class="cl-mini"
          title={tr("Split Horizontally")}
          aria-label={tr("Split pane horizontally")}
          onclick={(e) => {
            e.stopPropagation();
            onsplit(node.id, "horizontal");
          }}
        >
          <svg viewBox="0 0 16 16" width="12" height="12" fill="none" stroke="currentColor" stroke-width="1.4">
            <rect x="2" y="2.5" width="12" height="11" rx="1.4" />
            <path d="M2 8h12" />
          </svg>
        </button>
        <button
          type="button"
          class="cl-mini"
          title={tr("Split Vertically")}
          aria-label={tr("Split pane vertically")}
          onclick={(e) => {
            e.stopPropagation();
            onsplit(node.id, "vertical");
          }}
        >
          <svg viewBox="0 0 16 16" width="12" height="12" fill="none" stroke="currentColor" stroke-width="1.4">
            <rect x="2" y="2.5" width="12" height="11" rx="1.4" />
            <path d="M8 2.5v11" />
          </svg>
        </button>
        {#if totalPanes > 1}
          <button
            type="button"
            class="cl-mini danger"
            title={tr("Delete Pane")}
            aria-label={tr("Delete selected pane")}
            onclick={(e) => {
              e.stopPropagation();
              ondelete(node.id);
            }}
          >
            <svg viewBox="0 0 16 16" width="12" height="12" fill="none" stroke="currentColor" stroke-width="1.35" stroke-linecap="round" stroke-linejoin="round">
              <path d="M3 4.5h10M6 4.5V3.1a.8.8 0 0 1 .8-.8h2.4a.8.8 0 0 1 .8.8v1.4M4.3 4.5l.6 8.3a1.2 1.2 0 0 0 1.2 1.1h3.8a1.2 1.2 0 0 0 1.2-1.1l.6-8.3" />
            </svg>
          </button>
        {/if}
      </div>
    {/if}

    <strong class="cl-pane-title">{tr("Pane {number}", { number: paneIndexMap.get(node.id) ?? 1 })}</strong>
    <span class="cl-pane-sub">
      {#if heightPct >= 99.5}
        {tr("Terminal pane · {percent}% width", { percent: Math.round(widthPct) })}
      {:else}
        {Math.round(widthPct)}% × {Math.round(heightPct)}%
      {/if}
    </span>
  </div>
{:else}
  <div
    class={["cl-split", node.direction === "vertical" ? "dir-vertical" : "dir-horizontal"]}
    bind:this={splitEl}
  >
    <div class="cl-branch" style={`flex: ${node.ratio} 1 0%;`}>
      <Self
        node={node.first}
        {paneIndexMap}
        {totalPanes}
        {selectedPaneId}
        widthPct={node.direction === "vertical" ? (widthPct * node.ratio) / 100 : widthPct}
        heightPct={node.direction === "horizontal" ? (heightPct * node.ratio) / 100 : heightPct}
        {onselect}
        {onsplit}
        {ondelete}
        {onresize}
      />
    </div>

    <div
      class={[
        "cl-divider",
        node.direction === "vertical" ? "div-vertical" : "div-horizontal",
        dragging && "dragging",
      ]}
      role="separator"
      aria-orientation={node.direction === "vertical" ? "vertical" : "horizontal"}
      aria-valuenow={node.ratio}
      tabindex="-1"
      title={tr("Drag to resize (5% snap)")}
      onpointerdown={(e) => startResize(node.id, node.direction, e)}
    >
      <span class="cl-ratio-pill">{node.ratio}%</span>
    </div>

    <div class="cl-branch" style={`flex: ${100 - node.ratio} 1 0%;`}>
      <Self
        node={node.second}
        {paneIndexMap}
        {totalPanes}
        {selectedPaneId}
        widthPct={node.direction === "vertical" ? (widthPct * (100 - node.ratio)) / 100 : widthPct}
        heightPct={node.direction === "horizontal"
          ? (heightPct * (100 - node.ratio)) / 100
          : heightPct}
        {onselect}
        {onsplit}
        {ondelete}
        {onresize}
      />
    </div>
  </div>
{/if}

<style>
  .cl-split {
    width: 100%;
    height: 100%;
    display: flex;
    min-width: 0;
    min-height: 0;
  }

  .cl-split.dir-vertical {
    flex-direction: row;
  }

  .cl-split.dir-horizontal {
    flex-direction: column;
  }

  .cl-branch {
    display: flex;
    min-width: 0;
    min-height: 0;
  }

  .cl-pane {
    position: relative;
    flex: 1;
    min-width: 0;
    min-height: 0;
    border-radius: 8px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-surface);
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 3px;
    padding: 8px;
    cursor: pointer;
    overflow: hidden;
    transition: border-color 120ms ease, background-color 120ms ease;
  }

  .cl-pane:hover {
    border-color: var(--border-strong);
    background: var(--bg-hover);
  }

  .cl-pane.selected {
    border-color: var(--accent-blue);
    background: color-mix(in srgb, var(--accent-blue) 12%, var(--bg-surface));
    box-shadow: inset 0 0 0 1px color-mix(in srgb, var(--accent-blue) 45%, transparent);
  }

  .cl-pane-tools {
    position: absolute;
    top: 7px;
    right: 7px;
    display: flex;
    align-items: center;
    gap: 4px;
  }

  .cl-mini {
    width: 22px;
    height: 22px;
    border-radius: 5px;
    border: 1px solid var(--border-strong);
    background: var(--bg-elevated);
    color: var(--text-secondary);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
  }

  .cl-mini:hover {
    color: var(--text-primary);
    border-color: var(--accent-blue);
  }

  .cl-mini.danger {
    color: var(--status-red);
    border-color: color-mix(in srgb, var(--status-red) 40%, transparent);
    background: color-mix(in srgb, var(--status-red) 14%, transparent);
  }

  .cl-mini.danger:hover {
    background: color-mix(in srgb, var(--status-red) 24%, transparent);
    color: var(--status-red);
  }

  .cl-pane-title {
    font-size: 12.5px;
    font-weight: 600;
    color: var(--text-primary);
    white-space: nowrap;
  }

  .cl-pane-sub {
    font-size: 11px;
    color: var(--text-muted);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    max-width: 100%;
  }

  .cl-divider {
    position: relative;
    display: flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
    z-index: 5;
  }

  .cl-divider.div-vertical {
    width: 14px;
    cursor: col-resize;
  }

  .cl-divider.div-vertical::before {
    content: "";
    position: absolute;
    top: 4px;
    bottom: 4px;
    left: 50%;
    border-left: 1px dashed var(--border-strong);
  }

  .cl-divider.div-horizontal {
    height: 14px;
    cursor: row-resize;
  }

  .cl-divider.div-horizontal::before {
    content: "";
    position: absolute;
    left: 4px;
    right: 4px;
    top: 50%;
    border-top: 1px dashed var(--border-strong);
  }

  .cl-divider:hover::before,
  .cl-divider.dragging::before {
    border-color: var(--accent-blue);
  }

  .cl-ratio-pill {
    position: relative;
    z-index: 2;
    padding: 1px 5px;
    border-radius: 4px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-strong);
    color: var(--text-secondary);
    font-size: 9.5px;
    font-family: var(--font-mono);
    line-height: 1.3;
    pointer-events: none;
  }

  .cl-divider:hover .cl-ratio-pill,
  .cl-divider.dragging .cl-ratio-pill {
    border-color: var(--accent-blue);
    color: #ffffff;
    background: var(--accent-blue);
  }
</style>
