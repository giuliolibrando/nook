<script lang="ts">
  import { tr } from "../../lib/i18n.svelte";
  import { getSshAgentInfo } from "../../lib/api";
  import type { ClusterDto } from "../../lib/types";
  import NumberStepper from "../settings/NumberStepper.svelte";

  type Login = Pick<ClusterDto, "host" | "port" | "username" | "auth" | "key_path">;

  interface Props {
    login: Login;
    password: string;
    /** Whether there is a saved password that an empty field leaves as it is. */
    keepsPassword: boolean;
    hostPlaceholder?: string;
    /** Without it the login is for many hosts. */
    withHost?: boolean;
  }

  let {
    login = $bindable(),
    password = $bindable(),
    keepsPassword,
    hostPlaceholder = tr("hostname or IP"),
    withHost = true,
  }: Props = $props();

  let keyFiles = $state<string[]>([]);

  $effect(() => {
    void getSshAgentInfo()
      .then((info) => (keyFiles = info.available_keys.map((k) => k.path)))
      .catch(() => {});
  });
</script>

{#if withHost}
  <div class="cm-row line">
    <strong>{tr("Host")}</strong>
    <input
      type="text"
      class="cm-input grow"
      aria-label={tr("Host")}
      placeholder={hostPlaceholder}
      bind:value={login.host}
    />
    <strong class="inner">{tr("Port")}</strong>
    <NumberStepper bind:value={login.port} min={1} max={65535} ariaLabel={tr("SSH Port")} />
    <span class="hint">{tr("SSH Port")}</span>
  </div>
{/if}
<div class={["cm-row", "line", !withHost && "wide-label"]}>
  <strong>{withHost ? tr("Username") : tr("Username for SSH")}</strong>
  <input
    type="text"
    class="cm-input grow"
    aria-label={withHost ? tr("Username") : tr("Username for SSH")}
    placeholder="username"
    value={login.username ?? ""}
    oninput={(e) => (login.username = e.currentTarget.value)}
  />
  <select class="cm-select auth" aria-label={tr("SSH login with")} bind:value={login.auth}>
    <option value="key">{tr("SSH Key")}</option>
    <option value="password">{tr("Password")}</option>
    <option value="agent">{tr("SSH Agent")}</option>
  </select>
  {#if login.auth === "key"}
    <input
      type="text"
      class="cm-input cred"
      aria-label={tr("SSH key file")}
      placeholder={tr("default keys")}
      list="ssh-key-files"
      value={login.key_path ?? ""}
      oninput={(e) => (login.key_path = e.currentTarget.value)}
    />
    <datalist id="ssh-key-files">
      {#each keyFiles as path (path)}
        <option value={path}></option>
      {/each}
    </datalist>
  {:else if login.auth === "password"}
    <input
      type="password"
      class="cm-input cred"
      aria-label={tr("SSH password")}
      autocomplete="off"
      placeholder={keepsPassword ? tr("unchanged") : tr("Password")}
      bind:value={password}
    />
  {/if}
</div>

<style>
  .line {
    flex-wrap: wrap;
    justify-content: flex-start;
    gap: 10px;
  }

  .line strong {
    width: 96px;
    flex-shrink: 0;
    font-size: 12.8px;
    font-weight: 500;
    color: var(--text-primary);
  }

  .line.wide-label strong {
    width: auto;
    min-width: 96px;
  }

  .line strong.inner {
    width: auto;
    margin-left: 6px;
  }

  .line .cm-input.grow {
    flex: 1 1 0;
    min-width: 140px;
  }

  .line .cm-select.auth {
    min-width: 0;
    width: 112px;
  }

  .line .cm-input.cred {
    width: 176px;
    min-width: 0;
  }

  .hint {
    font-size: 11.5px;
    color: var(--text-muted);
    white-space: nowrap;
  }
</style>
