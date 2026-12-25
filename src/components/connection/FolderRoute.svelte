<script lang="ts">
  import { tr } from "../../lib/i18n.svelte";
  import { store } from "../../lib/stores.svelte";
  import type { FolderDto } from "../../lib/types";
  import NumberStepper from "../settings/NumberStepper.svelte";

  let { folder = $bindable(), jumpHint }: { folder: FolderDto; jumpHint: string } = $props();

  const jumpHosts = $derived(store.connections.filter((c) => c.protocol === "ssh" && !c.is_dynamic));
</script>

<div class="cm-card">
  <div class="cm-card-title">{tr("Connection")}</div>
  <div class="cm-row">
    <div class="cm-meta">
      <strong>{tr("Jump Host")}</strong>
      <span>{jumpHint}</span>
    </div>
    <select
      class="cm-select lg"
      aria-label={tr("Jump Host")}
      value={folder.jump_host_id ?? ""}
      onchange={(e) => (folder.jump_host_id = e.currentTarget.value || null)}
    >
      <option value="">{tr("None")}</option>
      {#each jumpHosts as host (host.id)}
        <option value={host.id}>{host.name}</option>
      {/each}
    </select>
  </div>
  <div class="cm-row">
    <div class="cm-meta"><strong>{tr("Timeout (seconds)")}</strong></div>
    <NumberStepper bind:value={folder.timeout_secs} min={1} max={600} ariaLabel={tr("Timeout")} />
  </div>
</div>
