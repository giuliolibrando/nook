<script lang="ts">
  import { tr } from "../../lib/i18n.svelte";
  import type { ConnectionDetailDto } from "../../lib/types";

  let { draft = $bindable() }: { draft: ConnectionDetailDto } = $props();

  const TOOLS: Record<string, string> = {
    aws_ssm: "aws + session-manager-plugin",
    azure_bastion: "az",
    gcp_iap: "gcloud",
  };
  const asksUser = $derived(
    draft.protocol === "gcp_iap" || (draft.protocol === "azure_bastion" && draft.cloud.auth !== "aad"),
  );
</script>

{#snippet row(label: string, value: string, set: (v: string) => void, placeholder: string, required = false)}
  <div class="cm-row">
    <div class="cm-meta"><strong>{label}</strong></div>
    <input
      type="text"
      class="cm-input lg"
      aria-label={label}
      {placeholder}
      {required}
      {value}
      oninput={(e) => set(e.currentTarget.value)}
    />
  </div>
{/snippet}

<div class="cm-card">
  <div class="cm-card-title">{tr("Machine")}</div>
  <p class="cm-card-sub">
    {tr("Nook uses the command line tool of the cloud, with the account you are signed in to there. It has to be installed: {tool}", { tool: TOOLS[draft.protocol] ?? "" })}
  </p>
  {#if draft.protocol === "aws_ssm"}
    {@render row(tr("Instance"), draft.host, (v) => (draft.host = v), "i-0123456789abcdef0", true)}
    {@render row(tr("Region"), draft.cloud.region, (v) => (draft.cloud.region = v), tr("the one of the profile"))}
    {@render row(tr("Profile"), draft.cloud.profile, (v) => (draft.cloud.profile = v), "default")}
  {:else if draft.protocol === "azure_bastion"}
    {@render row(tr("Resource ID"), draft.host, (v) => (draft.host = v), "/subscriptions/…/virtualMachines/vm", true)}
    {@render row(tr("Bastion"), draft.cloud.bastion_name, (v) => (draft.cloud.bastion_name = v), tr("name of the bastion"), true)}
    {@render row(tr("Resource Group"), draft.cloud.resource_group, (v) => (draft.cloud.resource_group = v), tr("the one of the bastion"), true)}
    <div class="cm-row">
      <div class="cm-meta"><strong>{tr("Log In With")}</strong></div>
      <select class="cm-select lg" aria-label={tr("Log In With")} bind:value={draft.cloud.auth}>
        <option value="aad">{tr("Microsoft Entra ID account")}</option>
        <option value="password">{tr("Password")}</option>
        <option value="ssh_key">{tr("SSH Key")}</option>
      </select>
    </div>
  {:else}
    {@render row(tr("Instance"), draft.host, (v) => (draft.host = v), "my-vm", true)}
    {@render row(tr("Zone"), draft.cloud.zone, (v) => (draft.cloud.zone = v), "europe-west8-a", true)}
    {@render row(tr("Project"), draft.cloud.project, (v) => (draft.cloud.project = v), tr("the one set in gcloud"))}
  {/if}
  {#if asksUser}
    {@render row(tr("Username"), draft.username ?? "", (v) => (draft.username = v), draft.protocol === "azure_bastion" ? "username" : tr("(system default)"))}
  {/if}
  {#if draft.protocol === "azure_bastion" && draft.cloud.auth === "ssh_key"}
    {@render row(tr("SSH key file"), draft.cloud.ssh_key, (v) => (draft.cloud.ssh_key = v), "~/.ssh/id_rsa", true)}
  {/if}
</div>
