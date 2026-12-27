<script lang="ts">
  import { tr } from "../../lib/i18n.svelte";
  import type { FolderDto } from "../../lib/types";
  import NumberStepper from "../settings/NumberStepper.svelte";
  import ToggleSwitch from "../settings/ToggleSwitch.svelte";
  import SshLoginRows from "./SshLoginRows.svelte";

  interface Props {
    part: "network" | "options";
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

{#if part === "network"}
  <div class="cm-card">
    <div class="cm-card-title">{tr("Private Network")}</div>
    <p class="cm-card-sub">
      {tr("Nook asks the program of the network on this computer, which must be connected, for the devices you can reach. It needs no token.")}
    </p>
    <div class="cm-row">
      <div class="cm-meta"><strong>{tr("Network")}</strong></div>
      <select class="cm-select lg" aria-label={tr("Network")} bind:value={folder.network}>
        <option value="tailscale">Tailscale</option>
        <option value="netbird">NetBird</option>
      </select>
    </div>
  </div>
  <div class="cm-card">
    <div class="cm-card-title">{tr("Login")}</div>
    <p class="cm-card-sub">
      {tr("A Windows computer opens with RDP, any other with SSH. You can choose another protocol, such as VNC, in the menu of a device.")}
      {folder.network === "netbird"
        ? tr("NetBird does not say whose a device is: each one opened with SSH gets this login.")
        : tr("A device of somebody else gets this login only if you choose so in its menu.")}
    </p>
    <SshLoginRows bind:login={folder} bind:password {keepsPassword} withHost={false} />
    <div class="cm-row">
      <div class="cm-meta">
        <strong>{tr("Username for RDP")}</strong>
        <span>{tr("The password is asked for when you connect")}</span>
      </div>
      <input
        type="text"
        class="cm-input lg"
        aria-label={tr("Username for RDP")}
        placeholder="Administrator"
        value={folder.rdp_username ?? ""}
        oninput={(e) => (folder.rdp_username = e.currentTarget.value)}
      />
    </div>
  </div>
{:else}
  <div class="cm-card">
    <div class="cm-card-title">{tr("Devices")}</div>
    <div class="cm-row">
      <div class="cm-meta">
        <strong>{tr("Show Offline Devices")}</strong>
        <span>{tr("Phones and tablets are never listed")}</span>
      </div>
      <ToggleSwitch bind:checked={folder.show_offline} ariaLabel={tr("Show Offline Devices")} />
    </div>
    <div class="cm-row">
      <div class="cm-meta"><strong>{tr("Timeout (seconds)")}</strong></div>
      <NumberStepper bind:value={folder.timeout_secs} min={1} max={600} ariaLabel={tr("Timeout")} />
    </div>
  </div>
{/if}
