<script lang="ts">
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
  }

  let {
    login = $bindable(),
    password = $bindable(),
    keepsPassword,
    hostPlaceholder = "hostname or IP",
  }: Props = $props();

  let keyFiles = $state<string[]>([]);

  $effect(() => {
    void getSshAgentInfo()
      .then((info) => (keyFiles = info.available_keys.map((k) => k.path)))
      .catch(() => {});
  });
</script>

<div class="cm-row line">
  <strong>Host</strong>
  <input
    type="text"
    class="cm-input grow"
    aria-label="Host"
    placeholder={hostPlaceholder}
    bind:value={login.host}
  />
  <strong class="inner">Port</strong>
  <NumberStepper bind:value={login.port} min={1} max={65535} ariaLabel="SSH Port" />
  <span class="hint">SSH Port</span>
</div>
<div class="cm-row line">
  <strong>Username</strong>
  <input
    type="text"
    class="cm-input grow"
    aria-label="Username"
    placeholder="username"
    value={login.username ?? ""}
    oninput={(e) => (login.username = e.currentTarget.value)}
  />
  <select class="cm-select auth" aria-label="SSH login with" bind:value={login.auth}>
    <option value="key">SSH Key</option>
    <option value="password">Password</option>
    <option value="agent">SSH Agent</option>
  </select>
  {#if login.auth === "key"}
    <input
      type="text"
      class="cm-input cred"
      aria-label="SSH key file"
      placeholder="default keys"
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
      aria-label="SSH password"
      autocomplete="off"
      placeholder={keepsPassword ? "unchanged" : "password"}
      bind:value={password}
    />
  {/if}
</div>

<style>
  .line {
    justify-content: flex-start;
    gap: 10px;
  }

  .line strong {
    width: 84px;
    flex-shrink: 0;
    font-size: 12.8px;
    font-weight: 500;
    color: var(--text-primary);
  }

  .line strong.inner {
    width: auto;
    margin-left: 6px;
  }

  .grow {
    flex: 1 1 0;
    min-width: 0;
  }

  .line .cm-select.auth {
    min-width: 0;
    width: 112px;
  }

  .cred {
    width: 176px;
  }

  .hint {
    font-size: 11.5px;
    color: var(--text-muted);
    white-space: nowrap;
  }
</style>
