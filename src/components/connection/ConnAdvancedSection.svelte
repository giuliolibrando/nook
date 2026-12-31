<script module lang="ts">
  /** A highlight rule that has been typed but not added yet. */
  export interface PendingRule {
    name: string;
    pattern: string;
    color: string;
  }

  export const EMPTY_RULE: PendingRule = { name: "", pattern: "", color: "#f87171" };

  export function withRule(draft: ConnectionDetailDto, rule: PendingRule): ConnectionDetailDto {
    return {
      ...draft,
      highlight_rules: [
        ...draft.highlight_rules,
        {
          id: crypto.randomUUID ? crypto.randomUUID() : String(Date.now()),
          name: rule.name.trim(),
          pattern: rule.pattern.trim(),
          foreground_color: rule.color,
          background_color: null,
          enabled: true,
        },
      ],
    };
  }
</script>

<script lang="ts">
  import { tr } from "../../lib/i18n.svelte";
  import type { ConnectionDetailDto } from "../../lib/types";
  import NumberStepper from "../settings/NumberStepper.svelte";
  import ToggleSwitch from "../settings/ToggleSwitch.svelte";

  interface Props {
    draft: ConnectionDetailDto;
    pending?: PendingRule;
  }

  let ownPending = $state({ ...EMPTY_RULE });
  let { draft = $bindable(), pending = $bindable(ownPending) }: Props = $props();

  let openAcc = $state<"theme" | "highlight" | null>(null);

  function addHighlight(): void {
    if (!pending.name.trim() || !pending.pattern.trim()) return;
    draft = withRule(draft, pending);
    pending.name = "";
    pending.pattern = "";
  }
</script>

<div class="cm-sec-head">
  <h4>{tr("Advanced Options")}</h4>
  <p>{tr("Theme overrides, monitoring, recording, and connection behavior")}</p>
</div>

<div class="cm-card">
  <div class="cm-card-title">{tr("Appearance & Monitoring")}</div>

  <button
    type="button"
    class="acc-row"
    onclick={() => (openAcc = openAcc === "theme" ? null : "theme")}
  >
    <div class="cm-meta">
      <strong>{tr("Terminal Theme")}</strong>
      <span>{tr("Override terminal colors for this connection")}</span>
    </div>
    <span class="acc-chev">{openAcc === "theme" ? "⌃" : "⌄"}</span>
  </button>

  {#if openAcc === "theme"}
    <div class="acc-body grid-3">
      <label class="mini-fld">
        <span>{tr("Background")}</span>
        <input
          type="text"
          class="cm-input full"
          placeholder="#111113"
          value={draft.theme_bg ?? ""}
          oninput={(e) => (draft.theme_bg = e.currentTarget.value)}
        />
      </label>
      <label class="mini-fld">
        <span>{tr("Foreground")}</span>
        <input
          type="text"
          class="cm-input full"
          placeholder="#e4e4e7"
          value={draft.theme_fg ?? ""}
          oninput={(e) => (draft.theme_fg = e.currentTarget.value)}
        />
      </label>
      <label class="mini-fld">
        <span>{tr("Cursor")}</span>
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
      <strong>{tr("Enable Monitoring")}</strong>
      <span>{tr("Collect CPU, RAM, disk and network metrics via SSH")}</span>
    </div>
    <select aria-label={tr("Enable Monitoring")} class="cm-select" bind:value={draft.monitoring_override}>
      <option value="inherit">{tr("Use global settings…")}</option>
      <option value="enabled">{tr("Always enable")}</option>
      <option value="disabled">{tr("Always disable")}</option>
    </select>
  </div>
</div>

<div class="cm-card">
  <div class="cm-card-title">{tr("Connection Behavior")}</div>

  <div class="cm-row">
    <div class="cm-meta">
      <strong>{tr("Skip port check before connecting")}</strong>
      <span>{tr("Bypass TCP probe of the host. Useful for low-bandwidth links or hosts only reachable via a gateway.")}</span>
    </div>
    <ToggleSwitch bind:checked={draft.skip_port_check} ariaLabel={tr("Skip port check before connecting")} />
  </div>

  <div class="cm-row">
    <div class="cm-meta">
      <strong>{tr("Wake-on-LAN")}</strong>
      <span>{tr("MAC address of the computer, to turn it on with Wake Up in the menu of the connection")}</span>
    </div>
    <input
      type="text"
      class="cm-input"
      placeholder="AA:BB:CC:DD:EE:FF"
      aria-label={tr("MAC address")}
      value={draft.wol_mac_address ?? ""}
      oninput={(e) => (draft.wol_mac_address = e.currentTarget.value.trim() || null)}
    />
  </div>
  {#if draft.wol_mac_address}
    <div class="cm-row">
      <div class="cm-meta">
        <strong>{tr("Broadcast Address")}</strong>
        <span>{tr("Where the wake-up packet goes. Change it for a computer in another network.")}</span>
      </div>
      <input
        type="text"
        class="cm-input"
        placeholder="255.255.255.255"
        aria-label={tr("Broadcast Address")}
        bind:value={draft.wol_broadcast_address}
      />
    </div>
    <div class="cm-row">
      <div class="cm-meta"><strong>{tr("Wake-up Port")}</strong></div>
      <NumberStepper bind:value={draft.wol_port} min={1} max={65535} ariaLabel={tr("Wake-up Port")} />
    </div>
  {/if}

  <button
    type="button"
    class="acc-row"
    onclick={() => (openAcc = openAcc === "highlight" ? null : "highlight")}
  >
    <div class="cm-meta">
      <strong>{tr("Highlight Rules")}</strong>
      <span>{tr("Regex-based text highlighting for this connection ({count})", { count: draft.highlight_rules.length })}</span>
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
      <!-- svelte-ignore a11y_no_static_element_interactions -->
      <div
        class="hl-add"
        onkeydown={(e) => {
          if (e.key !== "Enter" || !(e.target instanceof HTMLInputElement)) return;
          e.preventDefault();
          addHighlight();
        }}
      >
        <input type="text" class="cm-input flex-1" placeholder={tr("Name")} bind:value={pending.name} />
        <input type="text" class="cm-input flex-1" placeholder={tr("Regex pattern")} bind:value={pending.pattern} />
        <input type="color" class="color-sq" title={tr("Text color")} bind:value={pending.color} />
        <button type="button" class="cm-btn-blue" onclick={addHighlight}>{tr("Add")}</button>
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
    border-top: 1px solid color-mix(in srgb, var(--text-primary) 5.5%, transparent);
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
