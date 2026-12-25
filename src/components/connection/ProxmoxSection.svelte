<script lang="ts">
  import { tr } from "../../lib/i18n.svelte";
  import type { FolderDto } from "../../lib/types";
  import ToggleSwitch from "../settings/ToggleSwitch.svelte";
  import FolderRoute from "./FolderRoute.svelte";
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
  <FolderRoute
    bind:folder
    jumpHint={tr("Reach the Proxmox host through this SSH connection, which must not ask for a password")}
  />
{/if}
