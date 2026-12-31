<script lang="ts">
  import { tr, trn } from "../lib/i18n.svelte";
  import { untrack } from "svelte";
  import { protocolLabel } from "../lib/protocol";
  import CustomLayoutEditor from "./CustomLayoutEditor.svelte";
  import { countCustomPanes, createDefaultCustomLayout } from "../lib/customLayout";
  import { groupPaths } from "../lib/groupPaths";
  import { store } from "../lib/stores.svelte";
  import type { ConnectionDto, CustomLayoutNode, WorkspaceLayout } from "../lib/types";
  import { focusFirstField, modalFocus } from "../lib/modalFocus";
  import { FormGuard } from "../lib/unsaved";

  interface LayoutDef {
    id: WorkspaceLayout;
    title: string;
    desc: string;
    maxHosts: number;
  }

  const LAYOUTS: LayoutDef[] = [
    {
      id: "dual_horizontal",
      get title() { return tr("Dual Horizontal Split"); },
      get desc() { return tr("Two stacked horizontal terminal panes split evenly"); },
      maxHosts: 2,
    },
    {
      id: "triple_horizontal",
      get title() { return tr("Triple Horizontal Split"); },
      get desc() { return tr("Horizontal multi-pane layout with three stacked panes"); },
      maxHosts: 3,
    },
    {
      id: "grid_2x2",
      get title() { return tr("2x2 Grid Layout"); },
      get desc() { return tr("Four terminal panes arranged in a 2x2 grid"); },
      maxHosts: 4,
    },
    {
      id: "split_stack",
      get title() { return tr("Split Stack Layout"); },
      get desc() { return tr("Stacked terminal layout with primary and secondary views"); },
      maxHosts: 3,
    },
  ];

  /** Connections that have nothing to show in a pane. */
  const NOT_IN_A_PANE = ["web", "spice"];

  let step = $state<1 | 2>(1);
  let name = $state("");
  let layout = $state<WorkspaceLayout>("triple_horizontal");
  let customLayout = $state<CustomLayoutNode>(createDefaultCustomLayout());
  /** The hosts by pane; an empty entry is the pane of a connection that has been deleted. */
  let selectedIds = $state<string[]>([]);
  let hostQuery = $state("");
  let groupFilter = $state<string>("all");
  let tagFilter = $state<string>("all");

  const open = $derived(store.workspaceModalOpen);
  const editing = $derived(store.editingWorkspace);

  const guard = new FormGuard(() => [name, layout, customLayout, selectedIds]);

  $effect(() => {
    guard.stop();
    if (open) {
      step = 1;
      hostQuery = "";
      groupFilter = "all";
      tagFilter = "all";
      if (editing) {
        name = editing.name;
        layout = editing.layout;
        customLayout = editing.customLayout
          ? $state.snapshot(editing.customLayout)
          : createDefaultCustomLayout();
        const known = new Set(untrack(() => store.connections.map((c) => c.id)));
        selectedIds = editing.connectionIds.map((id) => (known.has(id) ? id : ""));
      } else {
        name = "";
        layout = "triple_horizontal";
        customLayout = createDefaultCustomLayout();
        selectedIds = [];
      }
      guard.start();
    }
  });

  const selectedCount = $derived(selectedIds.filter(Boolean).length);
  const missingCount = $derived(selectedIds.length - selectedCount);

  const activeLayout = $derived(
    layout === "custom"
      ? {
          id: "custom" as const,
          title: tr("Custom Layout"),
          desc: tr("Custom split layout"),
          maxHosts: countCustomPanes(customLayout),
        }
      : (LAYOUTS.find((l) => l.id === layout) ?? LAYOUTS[0]),
  );

  const groupPathMap = $derived(groupPaths(store.groups));

  const availableGroups = $derived.by(() => {
    const paths = new Set<string>();
    for (const c of store.connections) {
      if (c.group_id) {
        const p = groupPathMap.get(c.group_id);
        if (p) paths.add(p);
      }
    }
    return Array.from(paths).sort((a, b) => a.localeCompare(b));
  });

  const availableTags = $derived.by(() => {
    const tags = new Set<string>();
    for (const c of store.connections) {
      for (const t of c.tags) {
        if (t.trim()) tags.add(t.trim());
      }
    }
    return Array.from(tags).sort((a, b) => a.localeCompare(b));
  });

  const filteredConnections = $derived.by(() => {
    const q = hostQuery.trim().toLowerCase();
    return store.connections.filter((c) => {
      // One that is already in the workspace stays in the list, to be taken out.
      if (NOT_IN_A_PANE.includes(c.protocol) && !selectedIds.includes(c.id)) return false;
      const gPath = c.group_id ? (groupPathMap.get(c.group_id) ?? "") : "";
      if (groupFilter !== "all" && gPath !== groupFilter) return false;
      if (tagFilter !== "all" && !c.tags.includes(tagFilter)) return false;
      if (q) {
        const hay = `${c.name} ${c.host} ${gPath} ${c.tags.join(" ")}`.toLowerCase();
        if (!hay.includes(q)) return false;
      }
      return true;
    });
  });

  function groupLabel(conn: ConnectionDto): string {
    return conn.group_id ? (groupPathMap.get(conn.group_id) ?? tr("Ungrouped")) : tr("Ungrouped");
  }

  function toggleHost(id: string): void {
    if (selectedIds.includes(id)) {
      selectedIds = selectedIds.filter((x) => x !== id);
      return;
    }
    if (selectedCount >= activeLayout.maxHosts) {
      store.showToast(
        tr("{title} supports up to {maxHosts} hosts", { title: activeLayout.title, maxHosts: activeLayout.maxHosts }),
        "error",
      );
      return;
    }
    const gap = selectedIds.indexOf("");
    selectedIds =
      gap === -1 ? [...selectedIds, id] : selectedIds.map((x, i) => (i === gap ? id : x));
  }

  function goToStep2(): void {
    if (!name.trim()) return;
    if (selectedIds.length > activeLayout.maxHosts) {
      selectedIds = selectedIds.slice(0, activeLayout.maxHosts);
    }
    step = 2;
  }

  function finish(): void {
    if (missingCount > 0 || selectedCount !== activeLayout.maxHosts) return;
    const saved = store.saveWorkspace({
      id: editing?.id ?? null,
      name: name.trim() || activeLayout.title,
      layout,
      customLayout: layout === "custom" ? customLayout : undefined,
      connectionIds: selectedIds,
    });
    if (saved) store.closeWorkspaceModal();
  }

  function handleKeydown(e: KeyboardEvent): void {
    if (!open || !store.escapesForm(e)) return;
    e.preventDefault();
    void guard.leave(name.trim() || (editing ? tr("Edit Workspace") : tr("New Workspace")), () =>
      store.closeWorkspaceModal(),
    );
  }
</script>

<svelte:window onkeydown={handleKeydown} />

{#if open}
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <div class="wm-backdrop" {@attach modalFocus}>
    <div
      class="wm-modal"
      role="dialog"
      aria-modal="true"
      aria-labelledby="wm-title"
      tabindex="-1"
      onclick={(e) => e.stopPropagation()}
    >
      <div class="wm-header">
        <h3 id="wm-title">{editing ? tr("Edit Workspace") : tr("New Workspace")}</h3>
        <button
          type="button"
          class="wm-close"
          aria-label={tr("Close")}
          onclick={() => store.closeWorkspaceModal()}
        >
          ×
        </button>
      </div>

      {#if step === 1}
        <div class="wm-body">
          <label class="wm-name-field">
            <span>{tr("Workspace Name")}</span>
            <input
              type="text"
              placeholder={tr("e.g., Development Cluster")}
              bind:value={name}
              required
              {@attach (el) => focusFirstField(() => el)}
              onkeydown={(e) => {
                if (e.key === "Enter" && name.trim()) {
                  e.preventDefault();
                  goToStep2();
                }
              }}
            />
          </label>

          {#if layout === "custom"}
            <CustomLayoutEditor bind:root={customLayout} />
          {:else}
            <div class="wm-grid" role="radiogroup" aria-label={tr("Workspace layout")}>
              {#each LAYOUTS as item (item.id)}
                <button
                  type="button"
                  role="radio"
                  aria-checked={layout === item.id}
                  class={["wm-card", layout === item.id && "selected"]}
                  onclick={() => (layout = item.id)}
                >
                  <div class="wm-wireframe" aria-hidden="true">
                    {#if item.id === "dual_horizontal"}
                      <svg viewBox="0 0 112 72" width="112" height="72" fill="none">
                        <rect x="4" y="4" width="104" height="64" rx="7" stroke="currentColor" stroke-opacity="0.35" stroke-width="1.3" />
                        <rect x="9" y="9" width="94" height="25" rx="3.5" fill="currentColor" fill-opacity="0.08" stroke="currentColor" stroke-opacity="0.28" stroke-width="1" />
                        <rect x="9" y="38" width="94" height="25" rx="3.5" fill="currentColor" fill-opacity="0.08" stroke="currentColor" stroke-opacity="0.28" stroke-width="1" />
                      </svg>
                    {:else if item.id === "triple_horizontal"}
                      <svg viewBox="0 0 112 72" width="112" height="72" fill="none">
                        <rect x="4" y="4" width="104" height="64" rx="7" stroke="currentColor" stroke-opacity="0.35" stroke-width="1.3" />
                        <rect x="9" y="9" width="94" height="15.5" rx="3" fill="currentColor" fill-opacity="0.08" stroke="currentColor" stroke-opacity="0.28" stroke-width="1" />
                        <rect x="9" y="28.2" width="94" height="15.5" rx="3" fill="currentColor" fill-opacity="0.08" stroke="currentColor" stroke-opacity="0.28" stroke-width="1" />
                        <rect x="9" y="47.5" width="94" height="15.5" rx="3" fill="currentColor" fill-opacity="0.08" stroke="currentColor" stroke-opacity="0.28" stroke-width="1" />
                      </svg>
                    {:else if item.id === "grid_2x2"}
                      <svg viewBox="0 0 112 72" width="112" height="72" fill="none">
                        <rect x="4" y="4" width="104" height="64" rx="7" stroke="currentColor" stroke-opacity="0.35" stroke-width="1.3" />
                        <rect x="9" y="9" width="45" height="25" rx="3.5" fill="currentColor" fill-opacity="0.08" stroke="currentColor" stroke-opacity="0.28" stroke-width="1" />
                        <rect x="58" y="9" width="45" height="25" rx="3.5" fill="currentColor" fill-opacity="0.08" stroke="currentColor" stroke-opacity="0.28" stroke-width="1" />
                        <rect x="9" y="38" width="45" height="25" rx="3.5" fill="currentColor" fill-opacity="0.08" stroke="currentColor" stroke-opacity="0.28" stroke-width="1" />
                        <rect x="58" y="38" width="45" height="25" rx="3.5" fill="currentColor" fill-opacity="0.08" stroke="currentColor" stroke-opacity="0.28" stroke-width="1" />
                      </svg>
                    {:else}
                      <svg viewBox="0 0 112 72" width="112" height="72" fill="none">
                        <rect x="4" y="4" width="104" height="64" rx="7" stroke="currentColor" stroke-opacity="0.35" stroke-width="1.3" />
                        <rect x="9" y="9" width="94" height="25" rx="3.5" fill="currentColor" fill-opacity="0.08" stroke="currentColor" stroke-opacity="0.28" stroke-width="1" />
                        <rect x="9" y="38" width="45" height="25" rx="3.5" fill="currentColor" fill-opacity="0.08" stroke="currentColor" stroke-opacity="0.28" stroke-width="1" />
                        <rect x="58" y="38" width="45" height="25" rx="3.5" fill="currentColor" fill-opacity="0.08" stroke="currentColor" stroke-opacity="0.28" stroke-width="1" />
                      </svg>
                    {/if}
                  </div>
                  <strong class="wm-card-title">{item.title}</strong>
                  <span class="wm-card-desc">{item.desc}</span>
                </button>
              {/each}

              <button
                type="button"
                class="wm-card custom-btn"
                onclick={() => {
                  layout = "custom";
                }}
              >
                <span class="custom-plus" aria-hidden="true">+</span>
                <strong class="wm-card-title">{tr("Create Custom Workspace")}</strong>
                <span class="wm-card-desc">
                  {tr("Build a multi-window layout with split panes and server groups from scratch")}
                </span>
              </button>
            </div>
          {/if}
        </div>

        <div class="wm-footer">
          <span class="wm-step">{tr("Step 1 of 2")}</span>
          <div class="wm-actions">
            <button type="button" class="wm-btn" onclick={() => store.closeWorkspaceModal()}>
              {tr("Cancel")}
            </button>
            <button
              type="button"
              class="wm-btn primary"
              disabled={!name.trim()}
              onclick={goToStep2}
            >
              {tr("Next: Configure Hosts")}
            </button>
          </div>
        </div>
      {:else}
        <div class="wm-body">
          <div class="wm-hosts-head">{tr("Configure Hosts")}</div>

          {#if missingCount > 0}
            <p class="wm-missing" role="alert">
              {missingCount === 1
                ? tr("A connection of this workspace no longer exists. Select another host for its pane.")
                : tr("{missingCount} connections of this workspace no longer exist. Select other hosts for their panes.", { missingCount })}
            </p>
          {/if}

          <div class="wm-filter-bar">
            <div class="wm-search">
              <svg viewBox="0 0 16 16" width="13" height="13" fill="none" stroke="currentColor" stroke-width="1.5" aria-hidden="true">
                <circle cx="7.2" cy="7.2" r="4.6" />
                <path d="M10.8 10.8 14 14" stroke-linecap="round" />
              </svg>
              <input type="text" placeholder={tr("Search hosts...")} bind:value={hostQuery} />
            </div>

            <select class="wm-select" aria-label={tr("Filter by group")} bind:value={groupFilter}>
              <option value="all">{tr("Filters: All Groups")}</option>
              {#each availableGroups as g (g)}
                <option value={g}>{g}</option>
              {/each}
            </select>

            <select class="wm-select" aria-label={tr("Filter by tag")} bind:value={tagFilter}>
              <option value="all">{tr("Tags: All")}</option>
              {#each availableTags as t (t)}
                <option value={t}>{t}</option>
              {/each}
            </select>
          </div>

          <div class="wm-table-wrap">
            <div class="wm-table-head">
              <span>{tr("Select")}</span>
              <span>{tr("Host Name / Alias")}</span>
              <span>{tr("Group")}</span>
              <span>{tr("IP Address / Domain")}</span>
              <span>{tr("Tags")}</span>
            </div>
            <div class="wm-table-body">
              {#if filteredConnections.length === 0}
                <div class="wm-table-empty">
                  {store.connections.length === 0
                    ? tr("No connections configured yet. Add hosts in Connections first.")
                    : tr("No matching hosts found.")}
                </div>
              {:else}
                {#each filteredConnections as conn (conn.id)}
                  <button
                    type="button"
                    class={["wm-table-row", selectedIds.includes(conn.id) && "checked"]}
                    onclick={() => toggleHost(conn.id)}
                  >
                    <span class="wm-check-cell">
                      <span class={["wm-checkbox", selectedIds.includes(conn.id) && "on"]}>
                        {#if selectedIds.includes(conn.id)}
                          <svg viewBox="0 0 12 12" width="10" height="10" fill="none" stroke="#ffffff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                            <path d="M2.2 6.3 4.8 8.7 9.8 3.4" />
                          </svg>
                        {/if}
                      </span>
                    </span>
                    <span class="wm-cell-name">{conn.name}</span>
                    <span class="wm-cell-group">
                      <svg viewBox="0 0 16 16" width="12" height="12" fill="none" stroke="currentColor" stroke-width="1.35" stroke-linejoin="round" aria-hidden="true">
                        <path d="M2 4.2A1.2 1.2 0 0 1 3.2 3h3.2l1.4 1.5h5A1.2 1.2 0 0 1 14 5.7v6.1a1.2 1.2 0 0 1-1.2 1.2H3.2A1.2 1.2 0 0 1 2 11.8V4.2Z" />
                      </svg>
                      <span>{groupLabel(conn)}</span>
                    </span>
                    <span class="wm-cell-host">{conn.host}</span>
                    <span class="wm-cell-tags">
                      {#if conn.tags.length > 0}
                        <span class="wm-tag-pill">{conn.tags[0]}</span>
                      {:else}
                        <span class="wm-tag-pill proto">{protocolLabel(conn.protocol)}</span>
                      {/if}
                    </span>
                  </button>
                {/each}
              {/if}
            </div>
          </div>

          <div class="wm-summary">
            {trn(selectedCount, "{n} of {maxHosts} host selected for {title} workspace", "{n} of {maxHosts} hosts selected for {title} workspace", { maxHosts: activeLayout.maxHosts, title: activeLayout.title })}
          </div>
        </div>

        <div class="wm-footer">
          <span class="wm-step">{tr("Step 2 of 2")}</span>
          <div class="wm-actions">
            <button type="button" class="wm-btn" onclick={() => store.closeWorkspaceModal()}>
              {tr("Cancel")}
            </button>
            <button type="button" class="wm-btn" onclick={() => (step = 1)}>
              {tr("Back")}
            </button>
            <button
              type="button"
              class="wm-btn primary"
              disabled={missingCount > 0 || selectedCount !== activeLayout.maxHosts}
              onclick={finish}
            >
              {editing ? tr("Save Workspace") : tr("Create Workspace")}
            </button>
          </div>
        </div>
      {/if}
    </div>
  </div>
{/if}

<style>
  .wm-backdrop {
    position: fixed;
    inset: 0;
    z-index: 210;
    background: rgba(0, 0, 0, 0.65);
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 20px;
  }

  .wm-modal {
    width: 100%;
    max-width: 680px;
    border-radius: 14px;
    background: var(--bg-surface);
    border: 1px solid var(--border-strong);
    box-shadow: 0 28px 68px rgba(0, 0, 0, 0.45);
    display: flex;
    flex-direction: column;
    overflow: hidden;
  }

  .wm-header {
    padding: 16px 20px;
    border-bottom: 1px solid var(--border-subtle);
    display: flex;
    align-items: center;
    justify-content: space-between;
  }

  .wm-header h3 {
    margin: 0;
    font-size: 16px;
    font-weight: 600;
    color: var(--text-primary);
  }

  .wm-close {
    width: 26px;
    height: 26px;
    border-radius: 6px;
    color: var(--text-muted);
    font-size: 18px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
  }

  .wm-close:hover {
    background: var(--bg-hover);
    color: var(--text-primary);
  }

  .wm-body {
    padding: 18px 20px;
    display: flex;
    flex-direction: column;
    gap: 14px;
  }

  .wm-name-field {
    display: flex;
    flex-direction: column;
    gap: 6px;
    max-width: 310px;
  }

  .wm-name-field span {
    font-size: 12.5px;
    font-weight: 500;
    color: var(--text-primary);
  }

  .wm-name-field input {
    height: 34px;
    padding: 0 11px;
    border-radius: 7px;
    background: var(--bg-app);
    border: 1px solid var(--border-subtle);
    color: var(--text-primary);
    font-size: 13px;
    outline: none;
    user-select: text;
    -webkit-user-select: text;
  }

  .wm-name-field input:focus {
    border-color: var(--accent-blue);
  }

  .wm-grid {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: 12px;
  }

  .wm-card {
    position: relative;
    padding: 14px 13px 13px;
    border-radius: 10px;
    background: var(--bg-card);
    border: 1px solid var(--border-subtle);
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 6px;
    text-align: left;
    cursor: pointer;
    overflow: hidden;
    transition: border-color 120ms ease, background-color 120ms ease;
  }

  .wm-card:hover {
    border-color: var(--border-strong);
    background: var(--bg-hover);
  }

  .wm-card.selected {
    border-color: var(--accent-blue);
    background: color-mix(in srgb, var(--accent-blue) 12%, var(--bg-card));
    box-shadow: 0 0 0 1px color-mix(in srgb, var(--accent-blue) 40%, transparent);
  }

  .wm-wireframe {
    width: 100%;
    display: flex;
    align-items: center;
    justify-content: center;
    color: var(--text-secondary);
    margin-bottom: 4px;
  }

  .wm-card.selected .wm-wireframe {
    color: var(--accent-blue);
  }

  .wm-card-title {
    font-size: 12.5px;
    font-weight: 600;
    color: var(--text-primary);
  }

  .wm-card-desc {
    font-size: 11px;
    line-height: 1.4;
    color: var(--text-muted);
  }

  .wm-card.custom-btn {
    border-style: dashed;
    border-color: var(--border-strong);
    background: var(--bg-app);
    align-items: center;
    justify-content: center;
    text-align: center;
  }

  .wm-card.custom-btn:hover {
    border-color: var(--accent-blue);
    background: color-mix(in srgb, var(--accent-blue) 10%, var(--bg-card));
  }

  .custom-plus {
    font-size: 20px;
    color: var(--text-muted);
    line-height: 1;
    margin-bottom: 2px;
  }

  .wm-hosts-head {
    font-size: 14px;
    font-weight: 600;
    color: var(--text-primary);
  }

  .wm-missing {
    margin: 0;
    font-size: 12.5px;
    color: var(--text-primary);
    padding: 8px 12px;
    border-radius: 7px;
    border: 1px solid rgba(241, 92, 92, 0.45);
    background: rgba(241, 92, 92, 0.1);
  }

  .wm-filter-bar {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .wm-search {
    flex: 1;
    position: relative;
    display: flex;
    align-items: center;
  }

  .wm-search svg {
    position: absolute;
    left: 10px;
    color: var(--text-muted);
    pointer-events: none;
  }

  .wm-search input {
    width: 100%;
    height: 32px;
    padding: 0 10px 0 30px;
    border-radius: 7px;
    background: var(--bg-app);
    border: 1px solid var(--border-subtle);
    color: var(--text-primary);
    font-size: 12.5px;
    outline: none;
    user-select: text;
    -webkit-user-select: text;
  }

  .wm-search input:focus {
    border-color: var(--accent-blue);
  }

  .wm-select {
    max-width: 200px;
    height: 32px;
    padding: 0 10px;
    border-radius: 7px;
    background: var(--bg-app);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
    font-size: 12px;
    outline: none;
  }

  .wm-table-wrap {
    border-radius: 9px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-app);
    overflow: hidden;
  }

  .wm-table-head,
  .wm-table-row {
    display: grid;
    grid-template-columns: 52px minmax(130px, 1.3fr) minmax(120px, 1.1fr) minmax(110px, 1fr) 92px;
    align-items: center;
    gap: 10px;
    padding: 9px 12px;
  }

  .wm-table-head {
    font-size: 11px;
    font-weight: 600;
    color: var(--text-muted);
    border-bottom: 1px solid var(--border-subtle);
    background: var(--bg-chrome);
  }

  .wm-table-body {
    max-height: 245px;
    overflow-y: auto;
  }

  .wm-table-row {
    width: 100%;
    border: none;
    border-top: 1px solid var(--border-subtle);
    background: transparent;
    color: var(--text-primary);
    font-size: 12.5px;
    text-align: left;
    cursor: pointer;
    transition: background-color 90ms ease;
  }

  .wm-table-row:first-child {
    border-top: none;
  }

  .wm-table-row:hover {
    background: var(--bg-hover);
  }

  .wm-table-row.checked {
    background: color-mix(in srgb, var(--accent-blue) 14%, transparent);
  }

  .wm-check-cell {
    display: inline-flex;
    align-items: center;
    justify-content: center;
  }

  .wm-checkbox {
    width: 16px;
    height: 16px;
    border-radius: 4px;
    border: 1.5px solid var(--border-strong);
    background: var(--bg-surface);
    display: inline-flex;
    align-items: center;
    justify-content: center;
  }

  .wm-checkbox.on {
    background: var(--accent-blue);
    border-color: var(--accent-blue);
  }

  .wm-cell-name,
  .wm-cell-host {
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .wm-cell-host {
    font-family: var(--font-mono);
    font-size: 11.5px;
    color: var(--text-secondary);
  }

  .wm-cell-group {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    color: var(--text-secondary);
    min-width: 0;
  }

  .wm-cell-group span {
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .wm-cell-tags {
    display: inline-flex;
    justify-content: flex-start;
  }

  .wm-tag-pill {
    padding: 2px 8px;
    border-radius: 999px;
    background: var(--bg-elevated);
    color: var(--text-secondary);
    font-size: 10.5px;
    white-space: nowrap;
    max-width: 84px;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .wm-table-empty {
    padding: 28px 14px;
    text-align: center;
    color: var(--text-muted);
    font-size: 12.5px;
  }

  .wm-summary {
    font-size: 11.5px;
    color: var(--text-muted);
  }

  .wm-footer {
    padding: 13px 20px;
    border-top: 1px solid var(--border-subtle);
    display: flex;
    align-items: center;
    justify-content: space-between;
  }

  .wm-step {
    font-size: 12px;
    color: var(--text-muted);
  }

  .wm-actions {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .wm-btn {
    height: 32px;
    padding: 0 14px;
    border-radius: 7px;
    border: 1px solid var(--border-strong);
    background: var(--bg-elevated);
    color: var(--text-primary);
    font-size: 12.5px;
    font-weight: 500;
    cursor: pointer;
  }

  .wm-btn:hover:not(:disabled) {
    background: color-mix(in srgb, var(--text-primary) 11%, transparent);
  }

  .wm-btn.primary {
    background: var(--accent-blue);
    border-color: var(--accent-blue);
    color: #ffffff;
  }

  .wm-btn.primary:hover:not(:disabled) {
    background: var(--accent-blue-hover);
  }

  .wm-btn:disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }
</style>
