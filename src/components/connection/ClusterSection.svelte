<script lang="ts">
  import { tr, trBackend, trn } from "../../lib/i18n.svelte";
  import { store } from "../../lib/stores.svelte";
  import type { ClusterDto, ClusterProbeDto, ConnectionDetailDto } from "../../lib/types";
  import NumberStepper from "../settings/NumberStepper.svelte";
  import SshLoginRows from "./SshLoginRows.svelte";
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

  const INTERVALS = [10, 30, 60, 300, 900];

  function intervalLabel(secs: number): string {
    return secs >= 60 && secs % 60 === 0
      ? trn(secs / 60, "{n} minute", "{n} minutes")
      : trn(secs, "{n} second", "{n} seconds");
  }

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
      <option value="">{tr("Never")}</option>
      {#each INTERVALS as secs (secs)}
        <option value={secs}>{intervalLabel(secs)}</option>
      {/each}
      {#if value && !INTERVALS.includes(value)}
        <option {value}>{intervalLabel(value)}</option>
      {/if}
    </select>
  </div>
{/snippet}

{#snippet contextRow()}
  <div class="cm-row">
    <div class="cm-meta">
      <strong>{tr("Context")}</strong>
      {#if part === "server" && probe?.error && contexts.length === 0}
        <span class="problem">{trBackend(probe.error)}</span>
      {/if}
    </div>
    <select
      class="cm-select lg"
      aria-label={tr("Context")}
      value={cluster.context ?? ""}
      onchange={(e) => (cluster.context = e.currentTarget.value || null)}
    >
      <option value="">
        {tr("Default ({name})", { name: probe?.current_context || tr("current context") })}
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
      <div class="cm-card-title">{tr("Kubernetes Server (kubectl)")}</div>
      <div class="segmented" role="group" aria-label={tr("Where kubectl runs")}>
        <button
          type="button"
          class={[cluster.remote && "on"]}
          aria-pressed={cluster.remote}
          onclick={() => setRemote(true)}
        >
          {tr("Remote Server (SSH)")}
        </button>
        <button
          type="button"
          class={[!cluster.remote && "on"]}
          aria-pressed={!cluster.remote}
          onclick={() => setRemote(false)}
        >
          {tr("Localhost (Local kubectl)")}
        </button>
      </div>
    </div>

    {#if cluster.remote}
      <SshLoginRows bind:login={cluster} bind:password keepsPassword={Boolean(cluster.id)} />
    {:else}
      <div class="cm-row">
        <div class="cm-meta"><strong>{tr("Kubeconfig Path")}</strong></div>
        <input
          type="text"
          class="cm-input lg"
          aria-label={tr("Kubeconfig Path")}
          placeholder={tr("~/.kube/config (default path)")}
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
        <div class="cm-meta"><strong>{tr("Kubeconfig Path")}</strong></div>
        <input
          type="text"
          class="cm-input lg"
          aria-label={tr("Kubeconfig Path")}
          placeholder={tr("~/.kube/config (default path)")}
          value={cluster.kubeconfig ?? ""}
          oninput={(e) => (cluster.kubeconfig = e.currentTarget.value)}
        />
      </div>
    </div>
  {/if}
{:else if part === "options"}
  <div class="cm-card identity-card">
    <div class="cm-card-title">{tr("Authentication & Credentials")}</div>
    <div class="cm-row">
      <div class="cm-meta"><strong>{tr("Auth Type")}</strong></div>
      <select
        class="cm-select lg"
        aria-label={tr("Auth Type")}
        value={isAsOther ? "as" : "kubeconfig"}
        onchange={(e) => {
          actsAsOther = e.currentTarget.value === "as";
          if (!actsAsOther) cluster.run_as = null;
        }}
      >
        <option value="kubeconfig">{tr("Kubeconfig / IAM")}</option>
        <option value="as">{tr("Kubeconfig, acting as another user")}</option>
      </select>
    </div>
    {#if isAsOther}
      <div class="cm-row">
        <div class="cm-meta">
          <strong>{tr("Act As")}</strong>
          <span>{tr("The user or service account for kubectl --as")}</span>
        </div>
        <input
          type="text"
          class="cm-input lg"
          aria-label={tr("Act As")}
          placeholder="system:serviceaccount:default:viewer"
          value={cluster.run_as ?? ""}
          oninput={(e) => (cluster.run_as = e.currentTarget.value)}
        />
      </div>
    {/if}
    <div class="cm-row">
      <div class="cm-meta"><strong>{tr("Namespaces")}</strong></div>
      <div class="ns-anchor">
        <button
          type="button"
          class="cm-select lg ns-button"
          aria-label={tr("Namespaces")}
          aria-expanded={namespacesOpen}
          onclick={toggleNamespaces}
        >
          <span>{cluster.namespaces.join(", ") || tr("ALL")}</span>
          <svg viewBox="0 0 12 12" width="11" height="11" fill="none" stroke="currentColor" stroke-width="1.5" aria-hidden="true">
            <path d="m2.8 4.4 3.2 3.2 3.2-3.2" stroke-linecap="round" stroke-linejoin="round" />
          </svg>
        </button>
        {#if namespacesOpen}
          <div class="ns-panel">
            <div class="ns-list" role="listbox" aria-label={tr("Namespaces")} aria-multiselectable="true">
              <button
                type="button"
                role="option"
                aria-selected={cluster.namespaces.length === 0}
                class={["ns-item", cluster.namespaces.length === 0 && "on"]}
                onclick={() => (cluster.namespaces = [])}
              >
                {tr("ALL")}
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
              <p class="ns-note">{tr("Reading namespaces…")}</p>
            {:else if probe?.error}
              <p class="ns-note problem">{trBackend(probe.error)}</p>
            {/if}
            <input
              type="text"
              class="cm-input ns-add"
              aria-label={tr("Add a namespace")}
              placeholder={tr("Type a namespace and press Enter")}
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
    <div class="cm-card-title">{tr("Environment & Variables")}</div>
    <div class="cm-row">
      <div class="cm-meta">
        <strong>{tr("Environment")}</strong>
        <span>{tr("Shown before entering a pod")}</span>
      </div>
      <input
        type="text"
        class="cm-input lg"
        aria-label={tr("Environment")}
        placeholder="none"
        list="cluster-environments"
        value={cluster.environment ?? ""}
        oninput={(e) => (cluster.environment = e.currentTarget.value)}
      />
      <datalist id="cluster-environments">
        {#each [tr("Production"), tr("Staging"), tr("Testing"), tr("Development")] as name (name)}
          <option value={name}></option>
        {/each}
      </datalist>
    </div>
    <div class="cm-row top">
      <div class="cm-meta">
        <strong>{tr("Variables")}</strong>
        <span>{tr("Set for kubectl, such as AWS_PROFILE")}</span>
        {#if cluster.remote && draft.local_variables.some((v) => v.is_secret)}
          <span class="problem">{tr("Secret variables are not sent to a remote server")}</span>
        {/if}
      </div>
      <div class="vars">
        {#each draft.local_variables as variable, index (index)}
          <div class="var">
            <input type="text" class="cm-input" aria-label={tr("Variable name")} placeholder="NAME" bind:value={variable.name} />
            <input
              type={variable.is_secret ? "password" : "text"}
              class="cm-input"
              aria-label={tr("Variable value")}
              placeholder="value"
              bind:value={variable.value}
            />
            <button
              type="button"
              class="cm-icon-x"
              aria-label={tr("Remove variable")}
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
          {tr("+ Add Variable")}
        </button>
      </div>
    </div>
  </div>

  <div class="cm-card">
    <div class="cm-card-title">{tr("Options & Automation")}</div>
    <div class="cm-row">
      <div class="cm-meta"><strong>{tr("Timeout (seconds)")}</strong></div>
      <NumberStepper bind:value={cluster.timeout_secs} min={1} max={600} ariaLabel={tr("Timeout")} />
    </div>
    {@render interval(
      tr("Retry Interval"),
      tr("After a failure, three times at most"),
      cluster.retry_interval_secs,
      (v) => (cluster.retry_interval_secs = v),
    )}
  </div>
{:else}
  <div class="cm-card">
    <div class="cm-card-title">{tr("Kubectl")}</div>
    <div class="cm-row">
      <div class="cm-meta">
        <strong>{tr("Command")}</strong>
        <span>{tr("For example k3s kubectl, microk8s kubectl or a full path")}</span>
      </div>
      <input
        type="text"
        class="cm-input lg"
        aria-label={tr("Kubectl command")}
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
        <strong>{tr("Shell")}</strong>
        <span>{tr("What to start in a container")}</span>
      </div>
      <input
        type="text"
        class="cm-input lg"
        aria-label={tr("Shell")}
        placeholder={tr("bash if there is one, or else sh")}
        value={cluster.shell ?? ""}
        oninput={(e) => (cluster.shell = e.currentTarget.value)}
      />
    </div>
    {#if cluster.remote}
      <div class="cm-row">
        <div class="cm-meta">
          <strong>{tr("Jump Host")}</strong>
          <span>{tr("Reach the server through this SSH connection")}</span>
        </div>
        <select
          class="cm-select lg"
          aria-label={tr("Jump Host")}
          value={cluster.jump_host_id ?? ""}
          onchange={(e) => (cluster.jump_host_id = e.currentTarget.value || null)}
        >
          <option value="">{tr("None")}</option>
          {#each jumpHosts as host (host.id)}
            <option value={host.id}>{host.name}</option>
          {/each}
        </select>
      </div>
    {/if}
  </div>
  <div class="cm-card">
    <div class="cm-card-title">{tr("Pod List")}</div>
    <div class="cm-row">
      <div class="cm-meta">
        <strong>{tr("Show Finished Pods")}</strong>
        <span>{tr("Also list pods that have completed or failed")}</span>
      </div>
      <ToggleSwitch bind:checked={cluster.show_finished} ariaLabel={tr("Show Finished Pods")} />
    </div>
    {@render interval(
      tr("Refresh Automatically"),
      tr("While the cluster is expanded in the sidebar"),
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
