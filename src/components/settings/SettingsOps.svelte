<script lang="ts">
  import {
    backupSettingsArchive,
    pickImportFile,
    resetMonitoringOverrides,
    restoreSettingsArchive,
  } from "../../lib/api";
  import { dialogs } from "../../lib/dialogs.svelte";
  import { store } from "../../lib/stores.svelte";
  import type { SettingsDto } from "../../lib/types";
  import NumberStepper from "./NumberStepper.svelte";
  import ToggleSwitch from "./ToggleSwitch.svelte";

  interface Props {
    section: "monitoring" | "backup";
    draft: SettingsDto;
    oncommit: () => void;
  }

  let { section, draft = $bindable(), oncommit }: Props = $props();

  let busy = $state(false);
  let showRestoreInput = $state(false);
  let restorePath = $state("");
  let confirmReset = $state(false);
  let lastBackupPath = $state<string | null>(null);

  async function handleResetOverrides(): Promise<void> {
    busy = true;
    try {
      const updated = await resetMonitoringOverrides();
      await store.loadInventory();
      store.showToast(
        updated > 0
          ? `Reset monitoring override on ${updated} connection${updated === 1 ? "" : "s"}`
          : "All connections already follow the global monitoring switch",
      );
    } catch (err) {
      store.showToast(err instanceof Error ? err.message : String(err), "error");
    } finally {
      busy = false;
    }
  }

  async function handleBackup(): Promise<void> {
    busy = true;
    try {
      const res = await backupSettingsArchive(null);
      lastBackupPath = res.path;
      store.showToast(`Backed up ${res.files_count} files to ${res.path}`);
    } catch (err) {
      store.showToast(err instanceof Error ? err.message : String(err), "error");
    } finally {
      busy = false;
    }
  }

  async function handleRestorePick(): Promise<void> {
    busy = true;
    try {
      const picked = await pickImportFile("Restore Settings Archive", ["zip"]);
      if (!picked) {
        busy = false;
        return;
      }
      restorePath = picked;
      await handleRestore();
    } catch (err) {
      store.showToast(err instanceof Error ? err.message : String(err), "error");
      showRestoreInput = true;
      busy = false;
    }
  }

  async function handleRestore(): Promise<void> {
    if (!restorePath.trim()) return;
    busy = true;
    try {
      const ok = await dialogs.confirm({
        title: "Restore this backup?",
        message:
          "The connections, groups, settings and other files in the archive replace the current " +
          "ones. The current files are first saved to an archive in the configuration folder. " +
          "Nook must be restarted afterwards.",
        detail: restorePath.trim(),
        confirmLabel: "Restore",
        danger: true,
      });
      if (!ok) return;
      const res = await restoreSettingsArchive(restorePath.trim());
      store.restartNotice =
        "A backup was restored. Quit and reopen Nook to use it: until then, changes to settings " +
        "are not saved." +
        (res.previous_path ? ` The previous files are in ${res.previous_path}` : "");
      await store.bootstrap();
      showRestoreInput = false;
      restorePath = "";
      store.showToast(`Restored ${res.files_count} files. Quit and reopen Nook to use them`);
    } catch (err) {
      store.showToast(err instanceof Error ? err.message : String(err), "error");
    } finally {
      busy = false;
    }
  }

  async function handleFactoryReset(): Promise<void> {
    busy = true;
    try {
      const ok = await store.resetSettingsToDefaults();
      if (ok) {
        draft = { ...store.settings };
        confirmReset = false;
      }
    } finally {
      busy = false;
    }
  }
</script>

{#if section === "monitoring"}
  <div class="sec-head">
    <div>
      <h3>Monitoring</h3>
      <p class="sec-sub">Remote host metrics collection and activity alerts</p>
    </div>
  </div>

  <div class="s-card">
    <div class="s-card-title">General</div>

    <div class="s-row">
      <div class="s-meta">
        <strong>Enable monitoring</strong>
        <span>Global switch for all connections (per-connection: Advanced tab in connection settings)</span>
      </div>
      <ToggleSwitch
        bind:checked={draft.monitoring_enabled}
        ariaLabel="Enable monitoring"
        onchange={oncommit}
      />
    </div>

    <div class="s-row">
      <div class="s-meta">
        <strong>Polling interval</strong>
        <span>Seconds between metric updates</span>
      </div>
      <NumberStepper
        bind:value={draft.monitoring_interval_secs}
        min={1}
        max={60}
        onchange={oncommit}
      />
    </div>

    <div class="s-row">
      <div class="s-meta">
        <strong>Reset Per-Connection Overrides</strong>
        <span>Make every connection follow the global switch. Polling intervals set per connection are kept.</span>
      </div>
      <button
        type="button"
        class="s-btn-subtle"
        disabled={busy}
        onclick={() => void handleResetOverrides()}
      >
        Reset…
      </button>
    </div>
  </div>

  <div class="s-card">
    <div class="s-card-title">Visible Metrics</div>
    <p class="s-card-desc">Select which metrics to display</p>

    <div class="s-row">
      <div class="s-meta"><strong>CPU usage</strong></div>
      <ToggleSwitch bind:checked={draft.monitoring_show_cpu} ariaLabel="CPU usage" onchange={oncommit} />
    </div>
    <div class="s-row">
      <div class="s-meta"><strong>Memory usage</strong></div>
      <ToggleSwitch bind:checked={draft.monitoring_show_memory} ariaLabel="Memory usage" onchange={oncommit} />
    </div>
    <div class="s-row">
      <div class="s-meta"><strong>Disk usage</strong></div>
      <ToggleSwitch bind:checked={draft.monitoring_show_disk} ariaLabel="Disk usage" onchange={oncommit} />
    </div>
    <div class="s-row">
      <div class="s-meta"><strong>Network throughput</strong></div>
      <ToggleSwitch bind:checked={draft.monitoring_show_network} ariaLabel="Network throughput" onchange={oncommit} />
    </div>
    <div class="s-row">
      <div class="s-meta"><strong>Load average</strong></div>
      <ToggleSwitch bind:checked={draft.monitoring_show_load} ariaLabel="Load average" onchange={oncommit} />
    </div>
    <div class="s-row">
      <div class="s-meta">
        <strong>System information</strong>
        <span>Distribution, kernel version, uptime</span>
      </div>
      <ToggleSwitch bind:checked={draft.monitoring_show_system_info} ariaLabel="System information" onchange={oncommit} />
    </div>
  </div>
{:else}
  <div class="sec-head">
    <div>
      <h3>Backup &amp; Restore</h3>
      <p class="sec-sub">Export, import, or reset application settings</p>
    </div>
  </div>

  <div class="s-card">
    <div class="s-card-title">Archive</div>
    <div class="s-row">
      <div class="s-meta">
        <strong>Export or import connections, settings, scripts and history as a ZIP archive</strong>
        <span>
          The archive is not encrypted and can contain secrets, such as variables and automated
          responses: keep it in a safe place. A portable vault in the config directory is included
          and stays encrypted. Passwords in other vaults, and vault files stored elsewhere, are not
          included.
        </span>
        <span>Config directory: {draft.config_dir || "(default)"}</span>
      </div>
      <div class="archive-btns">
        <button
          type="button"
          class="s-btn-subtle"
          disabled={busy}
          onclick={() => void handleBackup()}
        >
          ↓ Backup Settings…
        </button>
        <button
          type="button"
          class="s-btn-subtle"
          disabled={busy}
          onclick={() => void handleRestorePick()}
        >
          ↑ Restore Settings…
        </button>
      </div>
    </div>

    {#if lastBackupPath}
      <div class="s-row">
        <div class="s-meta">
          <strong>Last backup created</strong>
          <span class="mono-path">{lastBackupPath}</span>
        </div>
      </div>
    {/if}

    {#if showRestoreInput}
      <div class="s-row">
        <input
          type="text"
          class="s-input restore-input"
          placeholder="/path/to/nook-settings-backup.zip"
          bind:value={restorePath}
        />
        <button
          type="button"
          class="s-btn-primary"
          disabled={busy || !restorePath.trim()}
          onclick={() => void handleRestore()}
        >
          Restore Archive
        </button>
      </div>
    {/if}
  </div>

  <div class="danger-card">
    <div class="danger-title">Danger Zone</div>
    <div class="danger-row">
      <div class="s-meta">
        <strong>Reset all preferences to factory defaults</strong>
        <span>
          Resets appearance, terminal, logging, highlight rules, connection and network defaults,
          monitoring, sync and keyboard shortcuts. Connections, groups, snippets, vaults with their
          profiles, and global variables are kept. This action cannot be undone.
        </span>
      </div>
      {#if confirmReset}
        <div class="archive-btns">
          <button
            type="button"
            class="s-btn-subtle"
            disabled={busy}
            onclick={() => (confirmReset = false)}
          >
            Cancel
          </button>
          <button
            type="button"
            class="danger-btn"
            disabled={busy}
            onclick={() => void handleFactoryReset()}
          >
            Confirm Reset
          </button>
        </div>
      {:else}
        <button
          type="button"
          class="danger-btn"
          disabled={busy}
          onclick={() => (confirmReset = true)}
        >
          ↻ Reset All to Defaults
        </button>
      {/if}
    </div>
  </div>
{/if}

<style>
  .archive-btns {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-shrink: 0;
  }

  .restore-input {
    flex: 1;
    width: auto;
  }

  .mono-path {
    font-family: var(--font-mono);
    font-size: 11px;
  }

  .danger-card {
    border-radius: 10px;
    background: var(--bg-card);
    border: 1px solid var(--border-subtle);
    padding: 14px 16px;
    margin-bottom: 18px;
  }

  .danger-title {
    font-size: 13px;
    font-weight: 600;
    color: var(--status-red);
    margin-bottom: 6px;
  }

  .danger-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 18px;
  }

  .danger-btn {
    height: 32px;
    padding: 0 14px;
    border-radius: 6px;
    background: #dc2626;
    color: #ffffff;
    font-size: 12.5px;
    font-weight: 500;
    white-space: nowrap;
    flex-shrink: 0;
  }

  .danger-btn:hover:not(:disabled) {
    background: #ef4444;
  }
</style>
