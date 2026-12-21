<script lang="ts">
  import { onMount } from "svelte";
  import {
    backupSettingsArchive,
    getCloudSyncStatus,
    pickImportFile,
    resetMonitoringOverrides,
    restoreSettingsArchive,
  } from "../../lib/api";
  import { store } from "../../lib/stores.svelte";
  import type { CloudSyncStatusDto, SettingsDto } from "../../lib/types";
  import NumberStepper from "./NumberStepper.svelte";
  import ToggleSwitch from "./ToggleSwitch.svelte";

  interface Props {
    section: "monitoring" | "sync" | "backup";
    draft: SettingsDto;
    oncommit: () => void;
  }

  let { section, draft = $bindable(), oncommit }: Props = $props();

  let syncStatus = $state<CloudSyncStatusDto | null>(null);
  let busy = $state(false);
  let showRestoreInput = $state(false);
  let restorePath = $state("");
  let confirmReset = $state(false);
  let lastBackupPath = $state<string | null>(null);

  onMount(() => {
    if (section === "sync") {
      void refreshSyncStatus();
    }
  });

  $effect(() => {
    if (section === "sync") {
      void refreshSyncStatus();
    }
  });

  async function refreshSyncStatus(): Promise<void> {
    try {
      syncStatus = await getCloudSyncStatus();
    } catch {
      // Best-effort sync inspection.
    }
  }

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
      const count = await restoreSettingsArchive(restorePath.trim());
      await store.bootstrap();
      showRestoreInput = false;
      restorePath = "";
      store.showToast(`Restored ${count} config files from archive`);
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

  <div class="s-card">
    <div class="s-card-title">Activity Monitor</div>
    <p class="s-card-desc">Default settings for terminal activity and silence detection</p>

    <div class="s-row">
      <div class="s-meta">
        <strong>Default Mode</strong>
        <span>Monitoring mode applied to new connections</span>
      </div>
      <select class="s-select" bind:value={draft.activity_default_mode} onchange={oncommit}>
        <option value="off">Off</option>
        <option value="activity">Activity</option>
        <option value="silence">Silence</option>
        <option value="command">Command finished</option>
      </select>
    </div>

    <div class="s-row">
      <div class="s-meta">
        <strong>Default Quiet Period</strong>
        <span>Seconds of silence before activity notification</span>
      </div>
      <NumberStepper
        bind:value={draft.activity_quiet_period_secs}
        min={1}
        max={300}
        onchange={oncommit}
      />
    </div>

    <div class="s-row">
      <div class="s-meta">
        <strong>Default Silence Timeout</strong>
        <span>Seconds of no output before silence notification</span>
      </div>
      <NumberStepper
        bind:value={draft.activity_silence_timeout_secs}
        min={1}
        max={600}
        onchange={oncommit}
      />
    </div>
  </div>
{:else if section === "sync"}
  <div class="sec-head">
    <div>
      <h3>Cloud Sync</h3>
      <p class="sec-sub">Synchronize connections and settings across devices</p>
    </div>
  </div>

  <div class="s-card">
    <div class="s-card-title">Setup</div>

    <div class="s-row">
      <div class="s-meta">
        <strong>Sync Directory</strong>
        <span>Shared cloud folder path (iCloud, Dropbox, Syncthing, Nextcloud…)</span>
      </div>
      <input
        type="text"
        class="s-input"
        placeholder="~/Sync/RustConn"
        value={draft.sync_dir ?? ""}
        oninput={(e) => (draft.sync_dir = e.currentTarget.value)}
        onblur={() => {
          oncommit();
          void refreshSyncStatus();
        }}
      />
    </div>

    <div class="s-row">
      <div class="s-meta">
        <strong>Device Name</strong>
        <span>Shown in sync metadata to identify this machine</span>
      </div>
      <input
        type="text"
        class="s-input"
        bind:value={draft.sync_device_name}
        onblur={oncommit}
      />
    </div>
  </div>

  <div class="s-card">
    <div class="s-card-title">Synced Groups</div>
    {#if !syncStatus || syncStatus.synced_groups.length === 0}
      <div class="empty-well">No groups currently synced</div>
    {:else}
      <div class="sync-list">
        {#each syncStatus.synced_groups as g (g.id)}
          <div class="sync-row">
            <strong>{g.name}</strong>
            <span class="status-pill ready">{g.mode}</span>
          </div>
        {/each}
      </div>
    {/if}
  </div>

  <div class="s-card">
    <div class="s-card-title">Available in Cloud</div>
    <p class="s-card-desc">Files in sync directory not yet imported</p>
    {#if !syncStatus || syncStatus.available_cloud_files.length === 0}
      <div class="empty-well">All cloud files up to date</div>
    {:else}
      <div class="sync-list">
        {#each syncStatus.available_cloud_files as file (file)}
          <div class="sync-row">
            <code>{file}</code>
          </div>
        {/each}
      </div>
    {/if}
  </div>

  <div class="s-card">
    <div class="s-card-title">Simple Sync</div>

    <div class="s-row">
      <div class="s-meta">
        <strong>Sync everything between your devices</strong>
        <span>Single-file bidirectional merge with tombstones</span>
      </div>
      <ToggleSwitch
        bind:checked={draft.sync_simple_enabled}
        ariaLabel="Enable Simple Sync"
        onchange={oncommit}
      />
    </div>

    <div class="s-row">
      <div class="s-meta">
        <strong>Auto-import on start</strong>
        <span>Apply incoming changes from synced groups when Nook launches</span>
      </div>
      <ToggleSwitch
        bind:checked={draft.sync_auto_import_on_start}
        ariaLabel="Auto-import on start"
        onchange={oncommit}
      />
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
        <strong>Export or import all settings as a ZIP archive</strong>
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
          This will restore all terminal, interface, and connection preferences to their original
          state. This action cannot be undone.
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
  .empty-well {
    margin: 6px 16px 14px;
    padding: 13px 14px;
    border-radius: 7px;
    background: var(--bg-app);
    border: 1px solid var(--border-subtle);
    color: var(--text-muted);
    font-size: 12.5px;
  }

  .sync-list {
    padding: 0 16px 12px;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .sync-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 8px 12px;
    border-radius: 7px;
    background: var(--bg-app);
    border: 1px solid var(--border-subtle);
  }

  .sync-row code {
    font-family: var(--font-mono);
    font-size: 12px;
    color: var(--text-secondary);
  }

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
