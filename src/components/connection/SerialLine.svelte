<script lang="ts">
  import { tr } from "../../lib/i18n.svelte";
  import type { ConnectionDetailDto } from "../../lib/types";

  let { draft = $bindable() }: { draft: ConnectionDetailDto } = $props();

  const SPEEDS = [9600, 19200, 38400, 57600, 115200, 230400, 460800, 921600];
</script>

<div class="cm-card">
  <div class="cm-card-title">{tr("Serial Line")}</div>

  <div class="cm-row">
    <div class="cm-meta">
      <strong>{tr("Speed")}</strong>
      <span>{tr("Bits per second, as set on the device")}</span>
    </div>
    <select class="cm-select" aria-label={tr("Speed")} bind:value={draft.serial_line.baud_rate}>
      {#each SPEEDS as speed (speed)}
        <option value={`b${speed}`}>{speed}</option>
      {/each}
    </select>
  </div>
  <div class="cm-row">
    <div class="cm-meta"><strong>{tr("Data Bits")}</strong></div>
    <select class="cm-select" aria-label={tr("Data Bits")} bind:value={draft.serial_line.data_bits}>
      <option value="eight">8</option>
      <option value="seven">7</option>
      <option value="six">6</option>
      <option value="five">5</option>
    </select>
  </div>
  <div class="cm-row">
    <div class="cm-meta"><strong>{tr("Parity")}</strong></div>
    <select class="cm-select" aria-label={tr("Parity")} bind:value={draft.serial_line.parity}>
      <option value="none">{tr("None")}</option>
      <option value="odd">{tr("Odd")}</option>
      <option value="even">{tr("Even")}</option>
    </select>
  </div>
  <div class="cm-row">
    <div class="cm-meta"><strong>{tr("Stop Bits")}</strong></div>
    <select class="cm-select" aria-label={tr("Stop Bits")} bind:value={draft.serial_line.stop_bits}>
      <option value="one">1</option>
      <option value="two">2</option>
    </select>
  </div>
  <div class="cm-row">
    <div class="cm-meta"><strong>{tr("Flow Control")}</strong></div>
    <select class="cm-select" aria-label={tr("Flow Control")} bind:value={draft.serial_line.flow_control}>
      <option value="none">{tr("None")}</option>
      <option value="hardware">{tr("Hardware (RTS/CTS)")}</option>
      <option value="software">{tr("Software (XON/XOFF)")}</option>
    </select>
  </div>
</div>
