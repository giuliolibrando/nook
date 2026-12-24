<script lang="ts">
  import { store } from "../lib/stores.svelte";
  import type { FolderDto } from "../lib/types";
  import IconField from "./connection/IconField.svelte";
  import ProxmoxSection from "./connection/ProxmoxSection.svelte";
  import ScriptSection from "./connection/ScriptSection.svelte";
  import WizardShell, { type TestResult } from "./connection/WizardShell.svelte";

  const TEXTS = {
    proxmox: {
      label: "Proxmox VE",
      subtitle: "List the VMs and containers of a Proxmox VE host or cluster",
      icon: "fa-solid fa-server",
      name: "Homelab",
      second: { id: "protocol", label: "Options" },
    },
    script: {
      label: "Dynamic Script",
      subtitle: "Fill a folder with the hosts that a command of yours prints",
      icon: "fa-solid fa-folder",
      name: "Inventory",
      second: { id: "variables", label: "Script Output" },
    },
  } as const;

  let folder = $state<FolderDto | null>(null);
  let password = $state("");
  let hadPassword = $state(false);
  let section = $state("basic");
  let iconPickerOpen = $state(false);
  let testing = $state(false);
  let testResult = $state<TestResult | null>(null);
  let busy = $state(false);
  let probeCount = 0;
  let nameInput = $state<HTMLInputElement | null>(null);

  $effect(() => {
    const form = store.folderForm;
    folder = form && { ...form };
    password = "";
    hadPassword = Boolean(form?.id) && form?.auth === "password";
    section = "basic";
    iconPickerOpen = false;
    testing = false;
    testResult = null;
    busy = false;
    probeCount += 1;
    if (form) requestAnimationFrame(() => nameInput?.focus());
  });

  const texts = $derived(TEXTS[folder?.kind ?? "proxmox"]);
  const sourceMissing = $derived(
    folder?.kind === "script" ? !folder.script.trim() : !folder?.host.trim(),
  );
  const parents = $derived(store.groups.filter((g) => g.id !== folder?.id));

  function typedPassword(form: FolderDto): string | null {
    return (form.kind === "proxmox" && form.auth === "password" && password) || null;
  }

  async function test(): Promise<void> {
    if (!folder || testing) return;
    const input = $state.snapshot(folder);
    probeCount += 1;
    const mine = probeCount;
    testing = true;
    testResult = null;
    let result: TestResult | null = null;
    try {
      const found = await store.probeFolder(input, typedPassword(input));
      if (found) {
        const count = `${found.names.length} connection${found.names.length === 1 ? "" : "s"} found`;
        result = {
          ok: true,
          status: input.kind === "script" ? "Script finished" : "Connection successful",
          detail: [count, ...found.warnings].join(" · "),
        };
      }
    } catch (err) {
      const detail = err instanceof Error ? err.message : String(err);
      result = { ok: false, status: "Failed", detail };
    }
    // Another test, or another folder, meanwhile.
    if (mine !== probeCount) return;
    testResult = result;
    testing = false;
  }

  async function submit(e: Event): Promise<void> {
    e.preventDefault();
    if (!folder?.name.trim() || sourceMissing || busy) return;
    busy = true;
    const input = { ...$state.snapshot(folder), name: folder.name.trim() };
    await store.persistFolder(input, typedPassword(input));
    busy = false;
  }

  function close(): void {
    store.folderForm = null;
  }

  function handleKeydown(e: KeyboardEvent): void {
    if (!folder || !store.escapesForm(e)) return;
    e.preventDefault();
    if (iconPickerOpen) iconPickerOpen = false;
    else close();
  }
</script>

<svelte:window onkeydown={handleKeydown} />

{#if folder}
  <WizardShell
    title={`${folder.id ? "Edit" : "New"} ${texts.label}`}
    subtitle={texts.subtitle}
    sections={[{ id: "basic", label: "Basic" }, texts.second]}
    bind:active={section}
    testLabel={folder.kind === "script" ? "Test Script" : "Test Connection"}
    {testing}
    testDisabled={sourceMissing}
    {testResult}
    ontest={() => void test()}
    onsubmit={submit}
    onclose={close}
  >
    {#if section === "basic"}
      <div class="cm-card identity-card">
        <div class="cm-card-title">Identity</div>
        <div class="cm-row">
          <div class="cm-meta"><strong>Name</strong></div>
          <input
            bind:this={nameInput}
            type="text"
            class="cm-input lg"
            aria-label="Name"
            placeholder={texts.name}
            bind:value={folder.name}
          />
        </div>
        <div class="cm-row">
          <div class="cm-meta"><strong>Icon</strong></div>
          <IconField bind:value={folder.icon} bind:pickerOpen={iconPickerOpen} fallback={texts.icon} />
        </div>
      </div>

      {#if folder.kind === "proxmox"}
        <ProxmoxSection part="server" bind:folder bind:password keepsPassword={hadPassword} />
      {:else}
        <ScriptSection part="command" bind:folder />
      {/if}

      <div class="cm-card">
        <div class="cm-card-title">Organization</div>
        <div class="cm-row">
          <div class="cm-meta"><strong>Group</strong></div>
          <select
            class="cm-select lg"
            aria-label="Group"
            value={folder.parent_id ?? ""}
            onchange={(e) => {
              if (folder) folder.parent_id = e.currentTarget.value || null;
            }}
          >
            <option value="">(Root)</option>
            {#each parents as g (g.id)}
              <option value={g.id}>{g.name}</option>
            {/each}
          </select>
        </div>
        <div class="cm-row">
          <div class="cm-meta"><strong>Description</strong></div>
          <input
            type="text"
            class="cm-input lg"
            aria-label="Description"
            placeholder="Optional notes"
            value={folder.description ?? ""}
            oninput={(e) => {
              if (folder) folder.description = e.currentTarget.value;
            }}
          />
        </div>
      </div>
    {:else if folder.kind === "proxmox"}
      <ProxmoxSection part="options" bind:folder bind:password keepsPassword={hadPassword} />
    {:else}
      <ScriptSection part="output" bind:folder />
    {/if}

    {#snippet actions()}
      <button
        type="submit"
        class="cm-btn-blue"
        disabled={busy || !folder?.name.trim() || sourceMissing}
      >
        {busy ? "Saving…" : folder?.id ? "Save" : "Create"}
      </button>
    {/snippet}
  </WizardShell>
{/if}
