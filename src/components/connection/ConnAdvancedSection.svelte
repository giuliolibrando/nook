<script lang="ts">
  import type { ConnectionDetailDto } from "../../lib/types";
  import ToggleSwitch from "../settings/ToggleSwitch.svelte";

  interface Props {
    draft: ConnectionDetailDto;
  }

  let { draft = $bindable() }: Props = $props();

  let openAcc = $state<"theme" | "highlight" | null>(null);

  let newHlName = $state("");
  let newHlPattern = $state("");
  let newHlColor = $state("#f87171");

  function addHighlight(): void {
    if (!newHlName.trim() || !newHlPattern.trim()) return;
    draft = {
      ...draft,
      highlight_rules: [
        ...draft.highlight_rules,
        {
          id: crypto.randomUUID ? crypto.randomUUID() : String(Date.now()),
          name: newHlName.trim(),
          pattern: newHlPattern.trim(),
          foreground_color: newHlColor,
          background_color: null,
          enabled: true,
        },
      ],
    };
    newHlName = "";
    newHlPattern = "";
  }
</script>

<div class="cm-sec-head">
  <h4>Advanced Options</h4>
  <p>Theme overrides, monitoring, recording, and connection behavior</p>
</div>

<div class="cm-card">
  <div class="cm-card-title">Appearance &amp; Monitoring</div>

  <button
    type="button"
    class="acc-row"
    onclick={() => (openAcc = openAcc === "theme" ? null : "theme")}
  >
    <div class="cm-meta">
      <strong>Terminal Theme</strong>
      <span>Override terminal colors for this connection</span>
    </div>
    <span class="acc-chev">{openAcc === "theme" ? "⌃" : "⌄"}</span>
  </button>

  {#if openAcc === "theme"}
    <div class="acc-body grid-3">
      <label class="mini-fld">
        <span>Background</span>
        <input
          type="text"
          class="cm-input full"
          placeholder="#111113"
          value={draft.theme_bg ?? ""}
          oninput={(e) => (draft.theme_bg = e.currentTarget.value)}
        />
      </label>
      <label class="mini-fld">
        <span>Foreground</span>
        <input
          type="text"
          class="cm-input full"
          placeholder="#e4e4e7"
          value={draft.theme_fg ?? ""}
          oninput={(e) => (draft.theme_fg = e.currentTarget.value)}
        />
      </label>
      <label class="mini-fld">
        <span>Cursor</span>
        <input
          type="text"
          class="cm-input full"
          placeholder="#ff5200"
          value={draft.theme_cursor ?? ""}
          oninput={(e) => (draft.theme_cursor = e.currentTarget.value)}
        />
      </label>
    </div>
  {/if}

  <div class="cm-row">
    <div class="cm-meta">
      <strong>Enable Monitoring</strong>
      <span>Collect CPU, RAM, disk and network metrics via SSH</span>
    </div>
    <select class="cm-select" bind:value={draft.monitoring_override}>
      <option value="inherit">Use global settings…</option>
      <option value="enabled">Always enable</option>
      <option value="disabled">Always disable</option>
    </select>
  </div>
</div>

<div class="cm-card">
  <div class="cm-card-title">Connection Behavior</div>

  <div class="cm-row">
    <div class="cm-meta">
      <strong>Skip port check before connecting</strong>
      <span>Bypass TCP probe of the host. Useful for low-bandwidth links or hosts only reachable via a gateway.</span>
    </div>
    <ToggleSwitch bind:checked={draft.skip_port_check} ariaLabel="Skip port check before connecting" />
  </div>

  <button
    type="button"
    class="acc-row"
    onclick={() => (openAcc = openAcc === "highlight" ? null : "highlight")}
  >
    <div class="cm-meta">
      <strong>Highlight Rules</strong>
      <span>Regex-based text highlighting for this connection ({draft.highlight_rules.length})</span>
    </div>
    <span class="acc-chev">{openAcc === "highlight" ? "⌃" : "⌄"}</span>
  </button>
  {#if openAcc === "highlight"}
    <div class="acc-body stack">
      {#each draft.highlight_rules as r (r.id)}
        <div class="flex-row">
          <span class="mono">{r.name}: {r.pattern}</span>
          <button
            type="button"
            class="cm-icon-x"
            onclick={() =>
              (draft = {
                ...draft,
                highlight_rules: draft.highlight_rules.filter((x) => x.id !== r.id),
              })}
          >
            ×
          </button>
        </div>
      {/each}
      <div class="hl-add">
        <input type="text" class="cm-input flex-1" placeholder="Name" bind:value={newHlName} />
        <input type="text" class="cm-input flex-1" placeholder="Regex pattern" bind:value={newHlPattern} />
        <input type="color" class="color-sq" bind:value={newHlColor} />
        <button type="button" class="cm-btn-blue" onclick={addHighlight}>Add</button>
      </div>
    </div>
  {/if}
</div>

<style>
  .acc-row {
    width: 100%;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 14px;
    padding: 12px 16px;
    border-top: 1px solid rgba(255, 255, 255, 0.055);
    text-align: left;
  }

  .acc-row:hover {
    background: var(--bg-hover);
  }

  .acc-chev {
    color: var(--text-muted);
    font-size: 14px;
  }

  .acc-body {
    padding: 10px 16px 13px;
    border-top: 1px solid var(--border-subtle);
    background: var(--bg-app);
  }

  .grid-3 {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: 10px;
  }

  .mini-fld {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .mini-fld span {
    font-size: 11px;
    color: var(--text-muted);
  }

  .full {
    width: 100% !important;
  }

  .flex-1 {
    flex: 1;
    width: auto !important;
  }

  .flex-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
  }

  .stack {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .mono {
    font-family: var(--font-mono);
    font-size: 12px;
    color: var(--text-primary);
  }

  .hl-add {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .color-sq {
    width: 28px;
    height: 28px;
    padding: 2px;
    border-radius: 6px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-strong);
    cursor: pointer;
  }
</style>
