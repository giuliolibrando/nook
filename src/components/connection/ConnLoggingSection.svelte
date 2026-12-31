<script lang="ts">
  import { tr } from "../../lib/i18n.svelte";
  import { store } from "../../lib/stores.svelte";
  import type { ConnectionDetailDto } from "../../lib/types";
  import ManagedNote from "../ManagedNote.svelte";
  import NumberStepper from "../settings/NumberStepper.svelte";
  import ToggleSwitch from "../settings/ToggleSwitch.svelte";

  interface Props {
    draft: ConnectionDetailDto;
  }

  let { draft = $bindable() }: Props = $props();
</script>

<div class="cm-sec-head">
  <h4>{tr("Session Logging")}</h4>
  <p>{tr("Record terminal output and activity events to files")}</p>
</div>

<div class="cm-card">
  <div class="cm-card-title">{tr("General")}</div>
  <div class="cm-row">
    <div class="cm-meta">
      <strong>{tr("Enable Logging")}</strong>
      <span>{tr("Record session output to log files")}</span>
      <ManagedNote when={store.isManaged("logging_enabled")} />
    </div>
    <ToggleSwitch bind:checked={draft.log_enabled} disabled={store.isManaged("logging_enabled")} ariaLabel={tr("Enable Logging")} />
  </div>
  <div class="cm-row">
    <div class="cm-meta">
      <strong>{tr("Record Every Session")}</strong>
      <span>{tr("Keeps the whole session, to replay it or export its commands and their output. What you type without seeing it, such as passwords, is left out.")}</span>
      <ManagedNote when={!store.settings.policy.recording} />
    </div>
    <ToggleSwitch bind:checked={draft.session_recording_enabled} disabled={!store.settings.policy.recording} ariaLabel={tr("Record Every Session")} />
  </div>
</div>

<div class="cm-card">
  <div class="cm-card-title">{tr("Log Settings")}</div>

  <div class="cm-row">
    <div class="cm-meta">
      <strong>{tr("Log Path")}</strong>
      <span>{tr("A relative path is kept in the log directory from Settings")}</span>
    </div>
    <input aria-label={tr("Log Path")} type="text" class="cm-input lg" bind:value={draft.log_path_template} />
  </div>

  <div class="cm-row">
    <div class="cm-meta">
      <strong>{tr("Timestamp Format")}</strong>
      <span>{tr("Format for timestamps in log entries")}</span>
    </div>
    <select aria-label={tr("Timestamp Format")} class="cm-select" bind:value={draft.log_timestamp_format}>
      <option value="%Y-%m-%d %H:%M:%S">%Y-%m-%d %H:%M:%S</option>
      <option value="%Y-%m-%dT%H:%M:%SZ">{tr("ISO 8601 (%Y-%m-%dT%H:%M:%SZ)")}</option>
      <option value="%H:%M:%S">%H:%M:%S</option>
    </select>
  </div>

  <div class="cm-row">
    <div class="cm-meta">
      <strong>{tr("Max Size (MB)")}</strong>
      <span>{tr("A longer session continues in another file (0 = no limit)")}</span>
    </div>
    <NumberStepper bind:value={draft.log_max_size_mb} min={0} max={1000} />
  </div>

  <div class="cm-row">
    <div class="cm-meta">
      <strong>{tr("Retention (days)")}</strong>
      <span>{tr("Days to keep old log files (0 = keep forever)")}</span>
    </div>
    <NumberStepper bind:value={draft.log_retention_days} min={0} max={3650} />
  </div>

  <div class="cm-row">
    <div class="cm-meta">
      <strong>{tr("Max Files")}</strong>
      <span>{tr("Newest log files to keep per connection (0 = keep all)")}</span>
    </div>
    <NumberStepper bind:value={draft.log_max_files} min={0} max={500} />
  </div>
</div>

<div class="cm-card">
  <div class="cm-card-title">{tr("Content Options")}</div>
  <p class="cm-card-sub">{tr("What to include in log files")}</p>

  <div class="cm-row">
    <div class="cm-meta">
      <strong>{tr("Log Output")}</strong>
      <span>{tr("When off, this connection writes no log")}</span>
    </div>
    <ToggleSwitch bind:checked={draft.log_output} ariaLabel={tr("Log Output")} />
  </div>

  <div class="cm-row">
    <div class="cm-meta">
      <strong>{tr("Add Timestamps")}</strong>
      <span>{tr("Prepend timestamp to each log line")}</span>
    </div>
    <ToggleSwitch bind:checked={draft.log_timestamps} ariaLabel={tr("Add Timestamps")} />
  </div>
</div>
