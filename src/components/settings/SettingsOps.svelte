<script lang="ts">
  import { tr, trn } from "../../lib/i18n.svelte";
  import {
    backupSettingsArchive,
    pickImportFile,
    resetMonitoringOverrides,
    restoreSettingsArchive,
  } from "../../lib/api";
  import { commandsText } from "../../lib/automaticCommands";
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
          ? trn(updated, "Reset monitoring override on {n} connection", "Reset monitoring override on {n} connections")
          : tr("All connections already follow the global monitoring switch"),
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
      store.showToast(tr("Backed up {files_count} files to {path}", { files_count: res.files_count, path: res.path }));
    } catch (err) {
      store.showToast(err instanceof Error ? err.message : String(err), "error");
    } finally {
      busy = false;
    }
  }

  async function handleRestorePick(): Promise<void> {
    busy = true;
    try {
      const picked = await pickImportFile(tr("Restore Settings Archive"), ["zip"]);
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
        title: tr("Restore this backup?"),
        message:
          tr("The connections, groups, settings and other files in the archive replace the current ones. The current files are first saved to an archive in the configuration folder. Nook must be restarted afterwards."),
        detail: restorePath.trim(),
        confirmLabel: tr("Restore"),
        danger: true,
      });
      if (!ok) return;
      let res = await restoreSettingsArchive(restorePath.trim());
      if (res.waiting.length > 0) {
        const allowed = await dialogs.confirm({
          title: tr("Allow These Commands?"),
          message: tr("Nothing has been restored yet. This backup has commands or scripts that are not here now, or sends saved passwords to other servers. Allow this only if the backup is yours."),
          detail: commandsText(res.waiting),
          confirmLabel: tr("Allow and Restore"),
          danger: true,
        });
        if (!allowed) return;
        res = await restoreSettingsArchive(restorePath.trim(), res.waiting);
      }
      store.restartNotice =
        tr("A backup was restored. Quit and reopen Nook to use it: until then, changes to settings are not saved.") +
        (res.previous_path ? tr(" The previous files are in {previous_path}", { previous_path: res.previous_path }) : "");
      await store.bootstrap();
      showRestoreInput = false;
      restorePath = "";
      store.showToast(tr("Restored {files_count} files. Quit and reopen Nook to use them", { files_count: res.files_count }));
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
      <h3>{tr("Monitoring")}</h3>
      <p class="sec-sub">{tr("Remote host metrics collection")}</p>
    </div>
  </div>

  <div class="s-card">
    <div class="s-card-title">{tr("General")}</div>

    <div class="s-row">
      <div class="s-meta">
        <strong>{tr("Enable monitoring")}</strong>
        <span>{tr("Global switch for all connections (per-connection: Advanced tab in connection settings)")}</span>
      </div>
      <ToggleSwitch
        bind:checked={draft.monitoring_enabled}
        ariaLabel={tr("Enable monitoring")}
        onchange={oncommit}
      />
    </div>

    <div class="s-row">
      <div class="s-meta">
        <strong>{tr("Polling interval")}</strong>
        <span>{tr("Seconds between metric updates")}</span>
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
        <strong>{tr("Reset Per-Connection Overrides")}</strong>
        <span>{tr("Make every connection follow the global switch. Polling intervals set per connection are kept.")}</span>
      </div>
      <button
        type="button"
        class="s-btn-subtle"
        disabled={busy}
        onclick={() => void handleResetOverrides()}
      >
        {tr("Reset…")}
      </button>
    </div>
  </div>

  <div class="s-card">
    <div class="s-card-title">{tr("Visible Metrics")}</div>
    <p class="s-card-desc">{tr("Select which metrics to display")}</p>

    <div class="s-row">
      <div class="s-meta"><strong>{tr("CPU usage")}</strong></div>
      <ToggleSwitch bind:checked={draft.monitoring_show_cpu} ariaLabel={tr("CPU usage")} onchange={oncommit} />
    </div>
    <div class="s-row">
      <div class="s-meta"><strong>{tr("Memory usage")}</strong></div>
      <ToggleSwitch bind:checked={draft.monitoring_show_memory} ariaLabel={tr("Memory usage")} onchange={oncommit} />
    </div>
    <div class="s-row">
      <div class="s-meta"><strong>{tr("Disk usage")}</strong></div>
      <ToggleSwitch bind:checked={draft.monitoring_show_disk} ariaLabel={tr("Disk usage")} onchange={oncommit} />
    </div>
    <div class="s-row">
      <div class="s-meta"><strong>{tr("Network throughput")}</strong></div>
      <ToggleSwitch bind:checked={draft.monitoring_show_network} ariaLabel={tr("Network throughput")} onchange={oncommit} />
    </div>
    <div class="s-row">
      <div class="s-meta"><strong>{tr("Load average")}</strong></div>
      <ToggleSwitch bind:checked={draft.monitoring_show_load} ariaLabel={tr("Load average")} onchange={oncommit} />
    </div>
    <div class="s-row">
      <div class="s-meta">
        <strong>{tr("System information")}</strong>
        <span>{tr("Distribution, kernel version, uptime")}</span>
      </div>
      <ToggleSwitch bind:checked={draft.monitoring_show_system_info} ariaLabel={tr("System information")} onchange={oncommit} />
    </div>
  </div>
{:else}
  <div class="sec-head">
    <div>
      <h3>{tr("Backup & Restore")}</h3>
      <p class="sec-sub">{tr("Export, import, or reset application settings")}</p>
    </div>
  </div>

  <div class="s-card">
    <div class="s-card-title">{tr("Archive")}</div>
    <div class="s-row">
      <div class="s-meta">
        <strong>{tr("Export or import connections, settings, scripts and history as a ZIP archive")}</strong>
        <span>
          {tr("The archive is not encrypted and can contain secrets, such as variables and automated responses: keep it in a safe place. A portable vault in the config directory is included and stays encrypted. Passwords in other vaults, and vault files stored elsewhere, are not included.")}
        </span>
        <span>{tr("Config directory: {config_dir}", { config_dir: draft.config_dir || "(default)" })}</span>
      </div>
      <div class="archive-btns">
        <button
          type="button"
          class="s-btn-subtle"
          disabled={busy}
          onclick={() => void handleBackup()}
        >
          {tr("↓ Backup Settings…")}
        </button>
        <button
          type="button"
          class="s-btn-subtle"
          disabled={busy}
          onclick={() => void handleRestorePick()}
        >
          {tr("↑ Restore Settings…")}
        </button>
      </div>
    </div>

    {#if lastBackupPath}
      <div class="s-row">
        <div class="s-meta">
          <strong>{tr("Last backup created")}</strong>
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
          {tr("Restore Archive")}
        </button>
      </div>
    {/if}
  </div>

  <div class="danger-card">
    <div class="danger-title">{tr("Danger Zone")}</div>
    <div class="danger-row">
      <div class="s-meta">
        <strong>{tr("Reset all preferences to factory defaults")}</strong>
        <span>
          {tr("Resets appearance, terminal, logging, highlight rules, connection and network defaults, monitoring and keyboard shortcuts. Connections, groups, snippets, vaults with their profiles, and global variables are kept. This action cannot be undone.")}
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
            {tr("Cancel")}
          </button>
          <button
            type="button"
            class="danger-btn"
            disabled={busy}
            onclick={() => void handleFactoryReset()}
          >
            {tr("Confirm Reset")}
          </button>
        </div>
      {:else}
        <button
          type="button"
          class="danger-btn"
          disabled={busy}
          onclick={() => (confirmReset = true)}
        >
          {tr("↻ Reset All to Defaults")}
        </button>
      {/if}
    </div>
  </div>
{/if}

<style>
  .archive-btns {
    display: flex;
    flex-wrap: wrap;
    justify-content: flex-end;
    align-items: center;
    gap: 8px;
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
