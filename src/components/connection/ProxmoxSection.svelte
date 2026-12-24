<script lang="ts">
  import { tr } from "../../lib/i18n.svelte";
  import { store } from "../../lib/stores.svelte";
  import type { FolderDto } from "../../lib/types";
  import NumberStepper from "../settings/NumberStepper.svelte";
  import ToggleSwitch from "../settings/ToggleSwitch.svelte";
  import SshLoginRows from "./SshLoginRows.svelte";

  interface Props {
    part: "server" | "options";
    folder: FolderDto;
    password: string;
    /** Whether a password is saved already. */
    keepsPassword: boolean;
  }

  let {
    part,
    folder = $bindable(),
    password = $bindable(),
    keepsPassword,
  }: Props = $props();

  const jumpHosts = $derived(store.connections.filter((c) => c.protocol === "ssh" && !c.is_dynamic));
</script>

{#if part === "server"}
  <div class="cm-card">
    <div class="cm-card-title">{tr("Proxmox VE Server")}</div>
    <p class="cm-card-sub">
      {tr("Nook logs in over SSH to list the VMs and containers. Any node of a cluster will do.")}
    </p>
    <SshLoginRows bind:login={folder} bind:password {keepsPassword} hostPlaceholder={tr("pve.lan or IP")} />
  </div>
{:else}
  <div class="cm-card">
    <div class="cm-card-title">{tr("VMs and Containers")}</div>
    <div class="cm-row">
      <div class="cm-meta">
        <strong>{tr("Jump Through the Proxmox Host")}</strong>
        <span>{tr("Open SSH to a VM through the host when it can reach it")}</span>
      </div>
      <ToggleSwitch bind:checked={folder.ssh_through_host} ariaLabel={tr("Jump Through the Proxmox Host")} />
    </div>
    <div class="cm-row">
      <div class="cm-meta">
        <strong>{tr("Serial Console Fallback")}</strong>
        <span>{tr("Open the serial console of a VM that SSH cannot reach")}</span>
      </div>
      <ToggleSwitch bind:checked={folder.serial_fallback} ariaLabel={tr("Serial Console Fallback")} />
    </div>
  </div>
  <div class="cm-card">
    <div class="cm-card-title">{tr("Connection")}</div>
    <div class="cm-row">
      <div class="cm-meta">
        <strong>{tr("Jump Host")}</strong>
        <span>{tr("Reach the Proxmox host through this SSH connection, which must not ask for a password")}</span>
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
{/if}
