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
    <div class="cm-card-title">{tr("Docker Host")}</div>
    <p class="cm-card-sub">
      {tr("Nook logs in over SSH to list the containers, and opens a shell in the one you choose. A user who may not use Docker needs sudo.")}
    </p>
    <SshLoginRows bind:login={folder} bind:password {keepsPassword} />
  </div>
{:else}
  <div class="cm-card">
    <div class="cm-card-title">{tr("Containers")}</div>
    <div class="cm-row">
      <div class="cm-meta">
        <strong>{tr("Show Stopped Containers")}</strong>
        <span>{tr("Opening one asks whether to start it")}</span>
      </div>
      <ToggleSwitch bind:checked={folder.include_stopped} ariaLabel={tr("Show Stopped Containers")} />
    </div>
  </div>
  <FolderRoute
    bind:folder
    jumpHint={tr("Reach the Docker host through this SSH connection, which must not ask for a password")}
  />
{/if}
