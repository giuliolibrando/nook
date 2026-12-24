<script lang="ts">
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
    <div class="cm-card-title">Proxmox VE Server</div>
    <p class="cm-card-sub">
      Nook logs in over SSH to list the VMs and containers. Any node of a cluster will do.
    </p>
    <SshLoginRows bind:login={folder} bind:password {keepsPassword} hostPlaceholder="pve.lan or IP" />
  </div>
{:else}
  <div class="cm-card">
    <div class="cm-card-title">VMs and Containers</div>
    <div class="cm-row">
      <div class="cm-meta">
        <strong>Jump Through the Proxmox Host</strong>
        <span>Open SSH to a VM through the host when it can reach it</span>
      </div>
      <ToggleSwitch bind:checked={folder.ssh_through_host} ariaLabel="Jump Through the Proxmox Host" />
    </div>
    <div class="cm-row">
      <div class="cm-meta">
        <strong>Serial Console Fallback</strong>
        <span>Open the serial console of a VM that SSH cannot reach</span>
      </div>
      <ToggleSwitch bind:checked={folder.serial_fallback} ariaLabel="Serial Console Fallback" />
    </div>
  </div>
  <div class="cm-card">
    <div class="cm-card-title">Connection</div>
    <div class="cm-row">
      <div class="cm-meta">
        <strong>Jump Host</strong>
        <span>Reach the Proxmox host through this SSH connection, which must not ask for a password</span>
      </div>
      <select
        class="cm-select lg"
        aria-label="Jump Host"
        value={folder.jump_host_id ?? ""}
        onchange={(e) => (folder.jump_host_id = e.currentTarget.value || null)}
      >
        <option value="">None</option>
        {#each jumpHosts as host (host.id)}
          <option value={host.id}>{host.name}</option>
        {/each}
      </select>
    </div>
    <div class="cm-row">
      <div class="cm-meta"><strong>Timeout (seconds)</strong></div>
      <NumberStepper bind:value={folder.timeout_secs} min={1} max={600} ariaLabel="Timeout" />
    </div>
  </div>
{/if}
