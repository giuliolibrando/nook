<script lang="ts">
  import { getSshAgentInfo } from "../../lib/api";
  import { store } from "../../lib/stores.svelte";
  import type { ClusterDto, ClusterProbeDto, ConnectionDetailDto } from "../../lib/types";
  import NumberStepper from "../settings/NumberStepper.svelte";
  import ToggleSwitch from "../settings/ToggleSwitch.svelte";

  interface Props {
    part: "server" | "options" | "protocol";
    cluster: ClusterDto;
    draft: ConnectionDetailDto;
    password: string;
    probe: ClusterProbeDto | null;
    probing: boolean;
    /** Lists the contexts, or the namespaces as well. */
    onprobe: (contextsOnly: boolean) => void;
  }

  let {
    part,
    cluster = $bindable(),
    draft = $bindable(),
    password = $bindable(),
    probe,
    probing,
    onprobe,
  }: Props = $props();

  const INTERVALS = [
    [10, "10 seconds"],
    [30, "30 seconds"],
    [60, "1 minute"],
    [300, "5 minutes"],
    [900, "15 minutes"],
  ] as const;

  let keyFiles = $state<string[]>([]);
  let namespacesOpen = $state(false);
  let typedNamespace = $state("");
  let actsAsOther = $state(false);

  const isAsOther = $derived(actsAsOther || Boolean(cluster.run_as));
  const contexts = $derived.by(() => {
    const found = probe?.contexts ?? [];
    return cluster.context && !found.includes(cluster.context)
      ? [cluster.context, ...found]
      : found;
  });
  const namespaces = $derived(
    [...new Set([...(probe?.namespaces ?? []), ...cluster.namespaces])].sort(),
  );
  const jumpHosts = $derived(store.connections.filter((c) => c.protocol === "ssh"));

  $effect(() => {
    if (part !== "server" || !cluster.remote || keyFiles.length > 0) return;
    void getSshAgentInfo()
      .then((info) => (keyFiles = info.available_keys.map((k) => k.path)))
      .catch(() => {});
  });

  function setRemote(remote: boolean): void {
    cluster.remote = remote;
    if (!remote && !probe && !probing) onprobe(true);
  }

  function toggleNamespaces(): void {
    namespacesOpen = !namespacesOpen;
    if (namespacesOpen && !probing && !probe?.namespaces.length) onprobe(false);
  }

  function toggleNamespace(name: string): void {
    cluster.namespaces = cluster.namespaces.includes(name)
      ? cluster.namespaces.filter((n) => n !== name)
      : [...cluster.namespaces, name].sort();
  }

  function addTypedNamespaces(): void {
    const names = typedNamespace.split(/[\s,]+/).filter(Boolean);
    cluster.namespaces = [...new Set([...cluster.namespaces, ...names])].sort();
    typedNamespace = "";
  }

  function closeOutside(e: MouseEvent): void {
    if (!namespacesOpen || !(e.target instanceof Element)) return;
    if (!e.target.closest(".ns-anchor")) namespacesOpen = false;
  }

  function handleKeydown(e: KeyboardEvent): void {
    if (e.key !== "Escape" || !namespacesOpen) return;
    // Only the list closes, not the whole form.
    e.preventDefault();
    namespacesOpen = false;
  }
</script>

<svelte:window onclickcapture={closeOutside} onkeydowncapture={handleKeydown} />

{#snippet interval(label: string, hint: string, value: number | null, set: (v: number | null) => void)}
  <div class="cm-row">
    <div class="cm-meta">
      <strong>{label}</strong>
      <span>{hint}</span>
    </div>
    <select
      class="cm-select lg"
      aria-label={label}
      value={value ?? ""}
      onchange={(e) => set(Number(e.currentTarget.value) || null)}
    >
      <option value="">Never</option>
      {#each INTERVALS as [secs, text] (secs)}
        <option value={secs}>{text}</option>
      {/each}
      {#if value && !INTERVALS.some(([secs]) => secs === value)}
        <option {value}>{value} seconds</option>
      {/if}
    </select>
  </div>
{/snippet}

{#snippet contextRow()}
  <div class="cm-row">
    <div class="cm-meta">
      <strong>Context</strong>
      {#if part === "server" && probe?.error && contexts.length === 0}
        <span class="problem">{probe.error}</span>
      {/if}
    </div>
    <select
      class="cm-select lg"
      aria-label="Context"
      value={cluster.context ?? ""}
      onchange={(e) => (cluster.context = e.currentTarget.value || null)}
    >
      <option value="">
        Default ({probe?.current_context || "current context"})
      </option>
      {#each contexts as name (name)}
        <option value={name}>{name}</option>
      {/each}
    </select>
  </div>
{/snippet}

{#if part === "server"}
  <div class="cm-card">
    <div class="server-head">
      <div class="cm-card-title">Kubernetes Server (kubectl)</div>
      <div class="segmented" role="group" aria-label="Where kubectl runs">
        <button
          type="button"
          class={[cluster.remote && "on"]}
          aria-pressed={cluster.remote}
          onclick={() => setRemote(true)}
        >
          Remote Server (SSH)
        </button>
        <button
          type="button"
          class={[!cluster.remote && "on"]}
          aria-pressed={!cluster.remote}
          onclick={() => setRemote(false)}
        >
          Localhost (Local kubectl)
        </button>
      </div>
    </div>

    {#if cluster.remote}
      <div class="cm-row line">
        <strong>Host</strong>
        <input
          type="text"
          class="cm-input grow"
          aria-label="Host"
          placeholder="hostname or IP"
          bind:value={cluster.host}
        />
        <strong class="inner">Port</strong>
        <NumberStepper bind:value={cluster.port} min={1} max={65535} ariaLabel="SSH Port" />
        <span class="hint">SSH Port</span>
      </div>
      <div class="cm-row line">
        <strong>Username</strong>
        <input
          type="text"
          class="cm-input grow"
          aria-label="Username"
          placeholder="username"
          value={cluster.username ?? ""}
          oninput={(e) => (cluster.username = e.currentTarget.value)}
        />
        <select class="cm-select auth" aria-label="SSH login with" bind:value={cluster.auth}>
          <option value="key">SSH Key</option>
          <option value="password">Password</option>
          <option value="agent">SSH Agent</option>
        </select>
        {#if cluster.auth === "key"}
          <input
            type="text"
            class="cm-input cred"
            aria-label="SSH key file"
            placeholder="default keys"
            list="cluster-key-files"
            value={cluster.key_path ?? ""}
            oninput={(e) => (cluster.key_path = e.currentTarget.value)}
          />
          <datalist id="cluster-key-files">
            {#each keyFiles as path (path)}
              <option value={path}></option>
            {/each}
          </datalist>
        {:else if cluster.auth === "password"}
          <input
            type="password"
            class="cm-input cred"
            aria-label="SSH password"
            autocomplete="off"
            placeholder={cluster.id ? "unchanged" : "password"}
            bind:value={password}
          />
        {/if}
      </div>
    {:else}
      <div class="cm-row">
        <div class="cm-meta"><strong>Kubeconfig Path</strong></div>
        <input
          type="text"
          class="cm-input lg"
          aria-label="Kubeconfig Path"
          placeholder="~/.kube/config (default path)"
          value={cluster.kubeconfig ?? ""}
          oninput={(e) => (cluster.kubeconfig = e.currentTarget.value)}
          onchange={() => onprobe(true)}
        />
      </div>
      {@render contextRow()}
    {/if}
  </div>

  {#if cluster.remote}
    <div class="cm-card">
      <div class="cm-row">
        <div class="cm-meta"><strong>Kubeconfig Path</strong></div>
        <input
          type="text"
          class="cm-input lg"
          aria-label="Kubeconfig Path"
          placeholder="~/.kube/config (default path)"
          value={cluster.kubeconfig ?? ""}
          oninput={(e) => (cluster.kubeconfig = e.currentTarget.value)}
        />
      </div>
    </div>
  {/if}
{:else if part === "options"}
  <div class="cm-card identity-card">
    <div class="cm-card-title">Authentication &amp; Credentials</div>
    <div class="cm-row">
      <div class="cm-meta"><strong>Auth Type</strong></div>
      <select
        class="cm-select lg"
        aria-label="Auth Type"
        value={isAsOther ? "as" : "kubeconfig"}
        onchange={(e) => {
          actsAsOther = e.currentTarget.value === "as";
          if (!actsAsOther) cluster.run_as = null;
        }}
      >
        <option value="kubeconfig">Kubeconfig / IAM</option>
        <option value="as">Kubeconfig, acting as another user</option>
      </select>
    </div>
    {#if isAsOther}
      <div class="cm-row">
        <div class="cm-meta">
          <strong>Act As</strong>
          <span>The user or service account for kubectl --as</span>
        </div>
        <input
          type="text"
          class="cm-input lg"
          aria-label="Act As"
          placeholder="system:serviceaccount:default:viewer"
          value={cluster.run_as ?? ""}
          oninput={(e) => (cluster.run_as = e.currentTarget.value)}
        />
      </div>
    {/if}
    <div class="cm-row">
      <div class="cm-meta"><strong>Namespaces</strong></div>
      <div class="ns-anchor">
        <button
          type="button"
          class="cm-select lg ns-button"
          aria-label="Namespaces"
          aria-expanded={namespacesOpen}
          onclick={toggleNamespaces}
        >
          <span>{cluster.namespaces.join(", ") || "ALL"}</span>
          <svg viewBox="0 0 12 12" width="11" height="11" fill="none" stroke="currentColor" stroke-width="1.5" aria-hidden="true">
            <path d="m2.8 4.4 3.2 3.2 3.2-3.2" stroke-linecap="round" stroke-linejoin="round" />
          </svg>
        </button>
        {#if namespacesOpen}
          <div class="ns-panel">
            <div class="ns-list" role="listbox" aria-label="Namespaces" aria-multiselectable="true">
              <button
                type="button"
                role="option"
                aria-selected={cluster.namespaces.length === 0}
                class={["ns-item", cluster.namespaces.length === 0 && "on"]}
                onclick={() => (cluster.namespaces = [])}
              >
                ALL
              </button>
              {#each namespaces as name (name)}
                <button
                  type="button"
                  role="option"
                  aria-selected={cluster.namespaces.includes(name)}
                  class={["ns-item", cluster.namespaces.includes(name) && "on"]}
                  onclick={() => toggleNamespace(name)}
                >
                  {name}
                </button>
              {/each}
            </div>
            {#if probing}
              <p class="ns-note">Reading namespaces…</p>
            {:else if probe?.error}
              <p class="ns-note problem">{probe.error}</p>
            {/if}
            <input
              type="text"
              class="cm-input ns-add"
              aria-label="Add a namespace"
              placeholder="Type a namespace and press Enter"
              bind:value={typedNamespace}
              onblur={addTypedNamespaces}
              onkeydown={(e) => {
                if (e.key !== "Enter") return;
                e.preventDefault();
                addTypedNamespaces();
              }}
            />
          </div>
        {/if}
      </div>
    </div>
  </div>

  <div class="cm-card">
    <div class="cm-card-title">Environment &amp; Variables</div>
    <div class="cm-row">
      <div class="cm-meta">
        <strong>Environment</strong>
        <span>Shown before entering a pod</span>
      </div>
      <input
        type="text"
        class="cm-input lg"
        aria-label="Environment"
        placeholder="none"
        list="cluster-environments"
        value={cluster.environment ?? ""}
        oninput={(e) => (cluster.environment = e.currentTarget.value)}
      />
      <datalist id="cluster-environments">
        {#each ["Production", "Staging", "Testing", "Development"] as name (name)}
          <option value={name}></option>
        {/each}
      </datalist>
    </div>
    <div class="cm-row top">
      <div class="cm-meta">
        <strong>Variables</strong>
        <span>Set for kubectl, such as AWS_PROFILE</span>
        {#if cluster.remote && draft.local_variables.some((v) => v.is_secret)}
          <span class="problem">Secret variables are not sent to a remote server</span>
        {/if}
      </div>
      <div class="vars">
        {#each draft.local_variables as variable, index (index)}
          <div class="var">
            <input type="text" class="cm-input" aria-label="Variable name" placeholder="NAME" bind:value={variable.name} />
            <input
              type={variable.is_secret ? "password" : "text"}
              class="cm-input"
              aria-label="Variable value"
              placeholder="value"
              bind:value={variable.value}
            />
            <button
              type="button"
              class="cm-icon-x"
              aria-label="Remove variable"
              onclick={() =>
                (draft.local_variables = draft.local_variables.filter((_, i) => i !== index))}
            >
              ×
            </button>
          </div>
        {/each}
        <button
          type="button"
          class="cm-btn-sec"
          onclick={() =>
            (draft.local_variables = [
              ...draft.local_variables,
              { name: "", value: "", is_secret: false, description: null },
            ])}
        >
          + Add Variable
        </button>
      </div>
    </div>
  </div>

  <div class="cm-card">
    <div class="cm-card-title">Options &amp; Automation</div>
    <div class="cm-row">
      <div class="cm-meta"><strong>Timeout (seconds)</strong></div>
      <NumberStepper bind:value={cluster.timeout_secs} min={1} max={600} ariaLabel="Timeout" />
    </div>
    {@render interval(
      "Retry Interval",
      "After a failure, three times at most",
      cluster.retry_interval_secs,
      (v) => (cluster.retry_interval_secs = v),
    )}
  </div>
{:else}
  <div class="cm-card">
    <div class="cm-card-title">Kubectl</div>
    <div class="cm-row">
      <div class="cm-meta">
        <strong>Command</strong>
        <span>For example k3s kubectl, microk8s kubectl or a full path</span>
      </div>
      <input
        type="text"
        class="cm-input lg"
        aria-label="Kubectl command"
        placeholder="kubectl"
        value={cluster.kubectl ?? ""}
        oninput={(e) => (cluster.kubectl = e.currentTarget.value)}
      />
    </div>
    {#if cluster.remote}
      {@render contextRow()}
    {/if}
    <div class="cm-row">
      <div class="cm-meta">
        <strong>Shell</strong>
        <span>What to start in a container</span>
      </div>
      <input
        type="text"
        class="cm-input lg"
        aria-label="Shell"
        placeholder="bash if there is one, or else sh"
        value={cluster.shell ?? ""}
        oninput={(e) => (cluster.shell = e.currentTarget.value)}
      />
    </div>
    {#if cluster.remote}
      <div class="cm-row">
        <div class="cm-meta">
          <strong>Jump Host</strong>
          <span>Reach the server through this SSH connection</span>
        </div>
        <select
          class="cm-select lg"
          aria-label="Jump Host"
          value={cluster.jump_host_id ?? ""}
          onchange={(e) => (cluster.jump_host_id = e.currentTarget.value || null)}
        >
          <option value="">None</option>
          {#each jumpHosts as host (host.id)}
            <option value={host.id}>{host.name}</option>
          {/each}
        </select>
      </div>
    {/if}
  </div>
  <div class="cm-card">
    <div class="cm-card-title">Pod List</div>
    <div class="cm-row">
      <div class="cm-meta">
        <strong>Show Finished Pods</strong>
        <span>Also list pods that have completed or failed</span>
      </div>
      <ToggleSwitch bind:checked={cluster.show_finished} ariaLabel="Show Finished Pods" />
    </div>
    {@render interval(
      "Refresh Automatically",
      "While the cluster is expanded in the sidebar",
      cluster.refresh_interval_secs,
      (v) => (cluster.refresh_interval_secs = v),
    )}
  </div>
{/if}

<style>
  .server-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 6px 16px 6px 0;
    border-bottom: 1px solid color-mix(in srgb, var(--text-primary) 5%, transparent);
  }

  .server-head .cm-card-title {
    padding-bottom: 12px;
  }

  .segmented {
    display: flex;
    padding: 2px;
    border-radius: 7px;
    background: var(--bg-app);
    border: 1px solid var(--border-subtle);
  }

  .segmented button {
    height: 24px;
    padding: 0 11px;
    border-radius: 5px;
    font-size: 12px;
    font-weight: 500;
    color: var(--text-secondary);
  }

  .segmented button.on {
    background: var(--bg-active-row);
    color: var(--text-primary);
  }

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

  .top {
    align-items: flex-start;
  }

  .cm-card .cm-row .cm-meta span.problem,
  .ns-note.problem {
    color: var(--status-red);
    overflow-wrap: anywhere;
  }

  .ns-anchor {
    position: relative;
  }

  .ns-button {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    text-align: left;
  }

  .ns-button span {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .ns-panel {
    position: absolute;
    top: calc(100% + 4px);
    right: 0;
    z-index: 5;
    width: 320px;
    padding: 4px;
    border-radius: 9px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-strong);
    box-shadow: 0 14px 34px rgba(0, 0, 0, 0.45);
  }

  .ns-list {
    max-height: 216px;
    overflow-y: auto;
  }

  .ns-item {
    display: flex;
    align-items: center;
    justify-content: space-between;
    width: 100%;
    height: 27px;
    padding: 0 9px;
    border-radius: 5px;
    font-size: 12.5px;
    color: var(--text-primary);
    text-align: left;
  }

  .ns-item:hover,
  .ns-item.on {
    background: var(--bg-active-row);
  }

  .ns-item.on::after {
    content: "✓";
  }

  .ns-note {
    margin: 0;
    padding: 6px 9px;
    font-size: 11.5px;
    color: var(--text-muted);
  }

  .ns-panel .cm-input.ns-add {
    width: 100%;
    margin-top: 4px;
  }

  .vars {
    display: flex;
    flex-direction: column;
    align-items: flex-end;
    gap: 6px;
    width: 320px;
  }

  .var {
    display: flex;
    align-items: center;
    gap: 6px;
    width: 100%;
  }

  .var .cm-input {
    flex: 1 1 0;
    width: 0;
  }
</style>
