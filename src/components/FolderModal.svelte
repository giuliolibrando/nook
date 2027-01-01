<script lang="ts">
  import { focusFirstField } from "../lib/modalFocus";
  import EnvironmentField from "./EnvironmentField.svelte";
  import { groupChoices } from "../lib/groupPaths";
  import { tr, trBackend, trn } from "../lib/i18n.svelte";
  import { store } from "../lib/stores.svelte";
  import type { FolderDto } from "../lib/types";
  import { FormGuard } from "../lib/unsaved";
  import ConnAdvancedSection from "./connection/ConnAdvancedSection.svelte";
  import ConnAutomationSection from "./connection/ConnAutomationSection.svelte";
  import ConnLoggingSection from "./connection/ConnLoggingSection.svelte";
  import ConnVariablesSection from "./connection/ConnVariablesSection.svelte";
  import DockerSection from "./connection/DockerSection.svelte";
  import IconField from "./connection/IconField.svelte";
  import MeshSection from "./connection/MeshSection.svelte";
  import { emptyRows, withPendingRows } from "./connection/pendingRows";
  import ProxmoxSection from "./connection/ProxmoxSection.svelte";
  import ScriptSection from "./connection/ScriptSection.svelte";
  import WizardShell, { type TestResult } from "./connection/WizardShell.svelte";

  const TEXTS = {
    proxmox: {
      label: "Proxmox VE",
      get subtitle() { return tr("List the VMs and containers of a Proxmox VE host or cluster"); },
      icon: "fa-solid fa-server",
      get name() { return tr("Homelab"); },
      second: { id: "protocol", get label() { return tr("Options"); } },
    },
    docker: {
      label: "Docker",
      get subtitle() { return tr("List the containers of a Docker host"); },
      icon: "fa-brands fa-docker",
      get name() { return tr("Homelab"); },
      second: { id: "protocol", get label() { return tr("Options"); } },
    },
    mesh: {
      get label() { return tr("Private Network"); },
      get subtitle() { return tr("List the devices of your Tailscale or NetBird network"); },
      icon: "fa-solid fa-network-wired",
      get name() { return tr("My Devices"); },
      second: { id: "protocol", get label() { return tr("Options"); } },
    },
    script: {
      get label() { return tr("Dynamic Script"); },
      get subtitle() { return tr("Fill a folder with the hosts that a command of yours prints"); },
      icon: "fa-solid fa-folder",
      get name() { return tr("Inventory"); },
      second: { id: "variables", get label() { return tr("Script Output"); } },
    },
  } as const;

  let folder = $state<FolderDto | null>(null);
  let password = $state("");
  let hadPassword = $state(false);
  let section = $state("basic");
  let iconPickerOpen = $state(false);
  let pending = $state(emptyRows());
  let testing = $state(false);
  /** The last test, with the settings it was made with. */
  let outcome = $state<{ of: string; result: TestResult } | null>(null);
  /** What a test depends on: its result is no longer shown once any of it changes. */
  const tested = $derived(JSON.stringify([{ ...folder, name: "", icon: null, description: null }, password]));
  const testResult = $derived(outcome?.of === tested ? outcome.result : null);
  let busy = $state(false);
  let probeCount = 0;
  let nameInput = $state<HTMLInputElement | null>(null);

  const guard = new FormGuard(() => [folder, password, pending]);

  $effect(() => {
    const form = store.folderForm;
    folder = form && { ...form };
    password = "";
    hadPassword = Boolean(form?.id) && form?.auth === "password";
    section = "basic";
    iconPickerOpen = false;
    pending = emptyRows();
    testing = false;
    outcome = null;
    busy = false;
    probeCount += 1;
    guard.stop();
    if (!form) return;
    focusFirstField(() => nameInput);
    guard.start();
  });

  const texts = $derived(TEXTS[folder?.kind ?? "proxmox"]);
  const sections = $derived([
    { id: "basic", label: tr("Basic") },
    texts.second,
    // They are for the sessions in the VMs and containers. A script says them by itself.
    ...(folder?.session
      ? [
          { id: "variables", label: tr("Variables & Data") },
          { id: "logging", label: tr("Logging") },
          { id: "automation", label: tr("Automation") },
          { id: "advanced", label: tr("Advanced") },
        ]
      : []),
  ]);
  const sourceMissing = $derived(
    folder?.kind === "script"
      ? !folder.script.trim()
      : folder?.kind !== "mesh" && !folder?.host.trim(),
  );
  const missing = $derived.by((): string | null => {
    if (!folder?.name.trim()) return tr("Name");
    if (!sourceMissing) return null;
    return folder.kind === "script" ? tr("Command") : tr("Host");
  });
  const parents = $derived(groupChoices(store.groups, folder?.id));

  function typedPassword(form: FolderDto): string | null {
    return (form.kind !== "script" && form.auth === "password" && password) || null;
  }

  async function test(): Promise<void> {
    if (!folder || testing) return;
    const input = $state.snapshot(folder);
    probeCount += 1;
    const mine = probeCount;
    const of = tested;
    testing = true;
    outcome = null;
    let result: TestResult | null = null;
    try {
      const found = await store.probeFolder(input, typedPassword(input));
      if (found) {
        const count = trn(found.names.length, "{n} connection found", "{n} connections found");
        const devices = trn(found.names.length, "{n} device found", "{n} devices found");
        result = input.kind === "mesh" ? {
          ok: true,
          status: tr("The network answered"),
          detail: [devices, tr("the login was not tried")].join(" · "),
        } : {
          ok: true,
          status: input.kind === "script" ? tr("Script finished") : tr("Connection successful"),
          detail: [count, ...found.warnings.map(trBackend)].join(" · "),
        };
      }
    } catch (err) {
      const detail = err instanceof Error ? err.message : String(err);
      result = { ok: false, status: tr("Failed"), detail };
    }
    // Another test, or another folder, meanwhile.
    if (mine !== probeCount) return;
    outcome = result && { of, result };
    testing = false;
  }

  async function submit(e: Event): Promise<void> {
    e.preventDefault();
    if (!folder?.name.trim() || sourceMissing || busy) return;
    if (folder.session) {
      const added = withPendingRows(folder.session, pending);
      if (typeof added === "string") {
        store.showToast(tr("{missing}, or clear it, before saving", { missing: added }), "error");
        return;
      }
      [folder.session, pending] = added;
    }
    busy = true;
    const input = { ...$state.snapshot(folder), name: folder.name.trim() };
    const form = folder;
    const saved = await store.persistFolder(input, typedPassword(input));
    // Another form may be open by now, with what was typed in it.
    if (folder !== form) return;
    if (saved) close();
    // It was saved without its password: saving again must not make another one.
    else if (input.id) folder.id = input.id;
    busy = false;
  }

  function close(): void {
    store.folderForm = null;
  }

  function handleKeydown(e: KeyboardEvent): void {
    if (!folder || !store.escapesForm(e)) return;
    e.preventDefault();
    if (iconPickerOpen) iconPickerOpen = false;
    else if (busy) close();
    else void guard.leave(folder.name.trim() || texts.label, close);
  }
</script>

<svelte:window onkeydown={handleKeydown} />

{#if folder}
  <WizardShell
    title={folder.id ? tr("Edit {label}", { label: texts.label }) : tr("New {label}", { label: texts.label })}
    subtitle={texts.subtitle}
    {sections}
    bind:active={section}
    testLabel={folder.kind === "script" ? tr("Test Script") : folder.kind === "mesh" ? tr("Look for Devices") : tr("Test Connection")}
    {testing}
    testDisabled={sourceMissing}
    {testResult}
    {missing}
    ontest={() => void test()}
    onsubmit={submit}
    onclose={close}
  >
    {#if section === "basic"}
      <div class="cm-card identity-card">
        <div class="cm-card-title">{tr("Identity")}</div>
        <div class="cm-row">
          <div class="cm-meta"><strong>{tr("Name")}</strong></div>
          <input
            bind:this={nameInput}
            type="text"
            class="cm-input lg"
            aria-label={tr("Name")}
            placeholder={texts.name}
            bind:value={folder.name}
          />
        </div>
        <div class="cm-row">
          <div class="cm-meta"><strong>{tr("Icon")}</strong></div>
          <IconField bind:value={folder.icon} bind:pickerOpen={iconPickerOpen} fallback={texts.icon} />
        </div>
      </div>

      {#if folder.kind === "proxmox"}
        <ProxmoxSection part="server" bind:folder bind:password keepsPassword={hadPassword} />
      {:else if folder.kind === "docker"}
        <DockerSection part="server" bind:folder bind:password keepsPassword={hadPassword} />
      {:else if folder.kind === "mesh"}
        <MeshSection part="network" bind:folder bind:password keepsPassword={hadPassword} />
      {:else}
        <ScriptSection part="command" bind:folder />
      {/if}

      <div class="cm-card">
        <div class="cm-card-title">{tr("Organization")}</div>
        <div class="cm-row">
          <div class="cm-meta"><strong>{tr("Group")}</strong></div>
          <select
            class="cm-select lg"
            aria-label={tr("Group")}
            value={folder.parent_id ?? ""}
            onchange={(e) => {
              if (folder) folder.parent_id = e.currentTarget.value || null;
            }}
          >
            <option value="">{tr("(Root)")}</option>
            {#each parents as [id, path] (id)}
              <option value={id}>{path}</option>
            {/each}
          </select>
        </div>
        <div class="cm-row">
          <div class="cm-meta">
            <strong>{tr("Environment")}</strong>
            <span>{tr("In protected environments Nook asks before it pastes several lines, runs scripts or broadcasts")}</span>
          </div>
          <EnvironmentField bind:value={folder.environment} groupId={folder.parent_id} />
        </div>
        <div class="cm-row">
          <div class="cm-meta"><strong>{tr("Description")}</strong></div>
          <input
            type="text"
            class="cm-input lg"
            aria-label={tr("Description")}
            placeholder={tr("Optional notes")}
            value={folder.description ?? ""}
            oninput={(e) => {
              if (folder) folder.description = e.currentTarget.value;
            }}
          />
        </div>
      </div>
    {:else if folder.session && section !== "protocol"}
      <div class="cm-sec-head">
        <p>
          {folder.kind === "docker"
            ? tr("These settings are for every container of the folder, and reach them at its next refresh.")
            : folder.kind === "mesh"
            ? tr("These settings are for every device of the folder, and reach them at its next refresh.")
            : tr("These settings are for every VM and container of the folder, and reach them at its next refresh.")}
        </p>
      </div>
      {#if section === "variables"}
        <ConnVariablesSection bind:draft={folder.session} bind:pending />
      {:else if section === "logging"}
        <ConnLoggingSection bind:draft={folder.session} />
      {:else if section === "automation"}
        <ConnAutomationSection bind:draft={folder.session} />
      {:else}
        <ConnAdvancedSection bind:draft={folder.session} bind:pending={pending.rule} />
      {/if}
    {:else if folder.kind === "proxmox"}
      <ProxmoxSection part="options" bind:folder bind:password keepsPassword={hadPassword} />
    {:else if folder.kind === "docker"}
      <DockerSection part="options" bind:folder bind:password keepsPassword={hadPassword} />
    {:else if folder.kind === "mesh"}
      <MeshSection part="options" bind:folder bind:password keepsPassword={hadPassword} />
    {:else}
      <ScriptSection part="output" bind:folder />
    {/if}

    {#snippet actions()}
      <button
        type="submit"
        class="cm-btn-blue"
        disabled={busy || missing !== null}
      >
        {busy ? tr("Saving…") : folder?.id ? tr("Save") : tr("Create")}
      </button>
    {/snippet}
  </WizardShell>
{/if}
