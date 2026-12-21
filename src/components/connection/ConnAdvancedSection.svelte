<script lang="ts">
  import type { ConnectionDetailDto } from "../../lib/types";
  import NumberStepper from "../settings/NumberStepper.svelte";
  import ToggleSwitch from "../settings/ToggleSwitch.svelte";

  interface Props {
    draft: ConnectionDetailDto;
  }

  let { draft = $bindable() }: Props = $props();

  let openAcc = $state<
    "theme" | "activity" | "reconnect" | "spa" | "highlight" | "wol" | null
  >(null);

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
  <div class="cm-card-title">Session Recording &amp; Recovery</div>

  <div class="cm-row">
    <div class="cm-meta">
      <strong>Record Session</strong>
      <span>Save terminal output to file</span>
    </div>
    <ToggleSwitch bind:checked={draft.session_recording_enabled} ariaLabel="Record Session" />
  </div>

  <button
    type="button"
    class="acc-row"
    onclick={() => (openAcc = openAcc === "activity" ? null : "activity")}
  >
    <div class="cm-meta">
      <strong>Activity Monitor</strong>
      <span>Detect terminal output activity or silence</span>
    </div>
    <span class="acc-chev">{openAcc === "activity" ? "⌃" : "⌄"}</span>
  </button>
  {#if openAcc === "activity"}
    <div class="acc-body flex-row">
      <span class="acc-lbl">Monitor mode</span>
      <select class="cm-select" bind:value={draft.activity_mode}>
        <option value="inherit">Use global default</option>
        <option value="off">Off</option>
        <option value="activity">Activity</option>
        <option value="silence">Silence</option>
        <option value="command">Command finished</option>
      </select>
    </div>
  {/if}

  <button
    type="button"
    class="acc-row"
    onclick={() => (openAcc = openAcc === "reconnect" ? null : "reconnect")}
  >
    <div class="cm-meta">
      <strong>Automatic Reconnection</strong>
      <span>Retry connection with exponential backoff on failure</span>
    </div>
    <span class="acc-chev">{openAcc === "reconnect" ? "⌃" : "⌄"}</span>
  </button>
  {#if openAcc === "reconnect"}
    <div class="acc-body stack">
      <div class="flex-row">
        <span class="acc-lbl">Enable auto-reconnect</span>
        <ToggleSwitch bind:checked={draft.retry_enabled} ariaLabel="Enable auto-reconnect" />
      </div>
      <div class="flex-row">
        <span class="acc-lbl">Maximum retry attempts</span>
        <NumberStepper bind:value={draft.retry_max_attempts} min={1} max={20} disabled={!draft.retry_enabled} />
      </div>
    </div>
  {/if}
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

  <div class="cm-row">
    <div class="cm-meta">
      <strong>Port Knock Sequence</strong>
      <span>Send TCP/UDP packets to open firewall before connecting</span>
    </div>
    <input
      type="text"
      class="cm-input knock-inp"
      placeholder="e.g., 7000, 8000"
      value={draft.port_knock_sequence ?? ""}
      oninput={(e) => (draft.port_knock_sequence = e.currentTarget.value)}
    />
  </div>

  <button
    type="button"
    class="acc-row"
    onclick={() => (openAcc = openAcc === "spa" ? null : "spa")}
  >
    <div class="cm-meta">
      <strong>Single Packet Authorization (fwknop)</strong>
      <span>Send encrypted UDP packet to open firewall before connecting</span>
    </div>
    <span class="acc-chev">{openAcc === "spa" ? "⌃" : "⌄"}</span>
  </button>
  {#if openAcc === "spa"}
    <div class="acc-body">
      <span class="acc-note">
        Existing fwknop SPA settings in <code>connections.toml</code> are preserved automatically.
      </span>
    </div>
  {/if}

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

  <button
    type="button"
    class="acc-row"
    onclick={() => (openAcc = openAcc === "wol" ? null : "wol")}
  >
    <div class="cm-meta">
      <strong>Wake-on-LAN</strong>
      <span>Send magic packet before connecting</span>
    </div>
    <span class="acc-chev">{openAcc === "wol" ? "⌃" : "⌄"}</span>
  </button>
  {#if openAcc === "wol"}
    <div class="acc-body grid-3">
      <label class="mini-fld">
        <span>MAC Address</span>
        <input
          type="text"
          class="cm-input full"
          placeholder="AA:BB:CC:DD:EE:FF"
          value={draft.wol_mac_address ?? ""}
          oninput={(e) => (draft.wol_mac_address = e.currentTarget.value)}
        />
      </label>
      <label class="mini-fld">
        <span>Broadcast</span>
        <input
          type="text"
          class="cm-input full"
          bind:value={draft.wol_broadcast_address}
        />
      </label>
      <label class="mini-fld">
        <span>UDP Port</span>
        <input type="number" class="cm-input full" min="1" max="65535" bind:value={draft.wol_port} />
      </label>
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

  .knock-inp {
    width: 165px !important;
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

  .acc-lbl {
    font-size: 12.5px;
    color: var(--text-secondary);
  }

  .acc-note {
    font-size: 12px;
    color: var(--text-muted);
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
