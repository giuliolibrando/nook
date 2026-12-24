<script lang="ts">
  import { tr } from "../lib/i18n.svelte";
  import CustomLayoutNodeEditor from "./CustomLayoutNodeEditor.svelte";
  import {
    collectPaneIds,
    createDefaultCustomLayout,
    deletePaneNode,
    resizeSplitNode,
    splitPaneNode,
  } from "../lib/customLayout";
  import type { CustomLayoutNode } from "../lib/types";

  interface Props {
    root: CustomLayoutNode;
  }

  let { root = $bindable() }: Props = $props();

  const paneIds = $derived(collectPaneIds(root));
  const paneCount = $derived(paneIds.length);
  const paneIndexMap = $derived(new Map(paneIds.map((id, i) => [id, i + 1])));

  let selectedPaneId = $state<string>("pane-root-1");

  $effect(() => {
    if (!paneIds.includes(selectedPaneId) && paneIds.length > 0) {
      selectedPaneId = paneIds[0];
    }
  });

  function handleSplit(paneId: string, dir: "horizontal" | "vertical"): void {
    if (paneCount >= 8) return;
    const { next, newPaneId } = splitPaneNode(root, paneId, dir);
    root = next;
    selectedPaneId = newPaneId;
  }

  function handleDelete(paneId: string): void {
    if (paneCount <= 1) return;
    const idx = paneIds.indexOf(paneId);
    root = deletePaneNode(root, paneId);
    const nextIds = collectPaneIds(root);
    selectedPaneId = nextIds[Math.max(0, Math.min(idx - 1, nextIds.length - 1))] ?? nextIds[0];
  }

  function handleClear(): void {
    root = createDefaultCustomLayout();
    selectedPaneId = collectPaneIds(root)[0];
  }

  function handleResize(splitId: string, rawPct: number): void {
    root = resizeSplitNode(root, splitId, rawPct);
  }
</script>

<div class="cle-wrap">
  <div class="cle-head-row">
    <div>
      <strong class="cle-title">{tr("Custom Layout")}</strong>
      <p class="cle-desc">{tr("Split, resize, and arrange panes to design your custom terminal layout.")}</p>
    </div>
  </div>

  <div class="cle-toolbar">
    <div class="cle-btn-group">
      <button
        type="button"
        class="cle-tool-btn"
        disabled={paneCount >= 8}
        onclick={() => handleSplit(selectedPaneId, "horizontal")}
      >
        <svg viewBox="0 0 16 16" width="13" height="13" fill="none" stroke="currentColor" stroke-width="1.35" aria-hidden="true">
          <rect x="2" y="2.5" width="12" height="11" rx="1.4" />
          <path d="M2 8h12" />
        </svg>
        <span>{tr("Split Horizontally")}</span>
      </button>

      <button
        type="button"
        class="cle-tool-btn"
        disabled={paneCount >= 8}
        onclick={() => handleSplit(selectedPaneId, "vertical")}
      >
        <svg viewBox="0 0 16 16" width="13" height="13" fill="none" stroke="currentColor" stroke-width="1.35" aria-hidden="true">
          <rect x="2" y="2.5" width="12" height="11" rx="1.4" />
          <path d="M8 2.5v11" />
        </svg>
        <span>{tr("Split Vertically")}</span>
      </button>

      <button
        type="button"
        class="cle-tool-btn"
        disabled={paneCount <= 1}
        onclick={handleClear}
      >
        <svg viewBox="0 0 16 16" width="13" height="13" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
          <path d="M13 8a5 5 0 1 1-1.4-3.5L13 6" />
          <path d="M13 2.8V6H9.8" />
        </svg>
        <span>{tr("Clear")}</span>
      </button>
    </div>

    <div class="cle-meta">
      <span>{tr("Panes: {paneCount}", { paneCount })}</span>
      <span class="cle-sep">|</span>
      <span>{tr("Grid: Custom")}</span>
    </div>
  </div>

  <div class="cle-canvas">
    <CustomLayoutNodeEditor
      node={root}
      {paneIndexMap}
      totalPanes={paneCount}
      {selectedPaneId}
      onselect={(id) => (selectedPaneId = id)}
      onsplit={handleSplit}
      ondelete={handleDelete}
      onresize={handleResize}
    />
  </div>

  <div class="cle-tip">
    <svg viewBox="0 0 16 16" width="13" height="13" fill="none" stroke="currentColor" stroke-width="1.35" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
      <path d="M6 12h4M6.5 14h3M5.4 9.6A4 4 0 1 1 10.6 9.6c-.6.6-1 1.3-1.1 2.4h-3c-.1-1.1-.5-1.8-1.1-2.4Z" />
    </svg>
    <span>{tr("Click any pane to select it, then split or delete. Drag dividers to resize (5% snap).")}</span>
  </div>
</div>

<style>
  .cle-wrap {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .cle-head-row {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 12px;
  }

  .cle-title {
    display: block;
    font-size: 13px;
    font-weight: 600;
    color: var(--text-primary);
  }

  .cle-desc {
    margin: 2px 0 0;
    font-size: 11.5px;
    color: var(--text-muted);
  }

  .cle-toolbar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    flex-wrap: wrap;
  }

  .cle-btn-group {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
  }

  .cle-tool-btn {
    height: 30px;
    padding: 0 10px;
    border-radius: 7px;
    border: 1px solid color-mix(in srgb, var(--text-primary) 12%, transparent);
    background: var(--bg-surface);
    color: var(--text-primary);
    font-size: 12px;
    font-weight: 500;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    cursor: pointer;
    transition: background-color 110ms ease, border-color 110ms ease;
  }

  .cle-tool-btn:hover:not(:disabled) {
    background: var(--bg-elevated);
    border-color: color-mix(in srgb, var(--text-primary) 22%, transparent);
  }

  .cle-tool-btn:disabled {
    opacity: 0.38;
    cursor: not-allowed;
  }

  .cle-meta {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    font-size: 11.5px;
    color: var(--text-muted);
    white-space: nowrap;
  }

  .cle-sep {
    opacity: 0.4;
  }

  .cle-canvas {
    height: 248px;
    padding: 12px;
    border-radius: 10px;
    border: 1px solid color-mix(in srgb, var(--text-primary) 10%, transparent);
    background: var(--bg-app);
    display: flex;
  }

  .cle-tip {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    font-size: 11.5px;
    color: var(--text-muted);
  }

  .cle-tip svg {
    color: var(--status-amber);
    flex-shrink: 0;
  }
</style>
