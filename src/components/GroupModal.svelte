<script lang="ts">
  import { resolveFaClass } from "../lib/iconCatalog";
  import { store } from "../lib/stores.svelte";
  import IconPicker from "./connection/IconPicker.svelte";

  let kind = $state<"standard" | "proxmox" | "script">("standard");
  let name = $state("");
  let icon = $state("");
  let iconPickerOpen = $state(false);
  let parentId = $state("");
  let description = $state("");
  let pveHost = $state("");
  let pvePort = $state(22);
  let pveUser = $state("root");
  let pveSshThrough = $state(true);
  let pveSerialFallback = $state(true);
  let scriptBody = $state("");
  let busy = $state(false);
  let inputEl = $state<HTMLInputElement | null>(null);

  const isEdit = $derived(store.editingGroup !== null);

  const iconPreview = $derived.by(() => {
    const raw = icon.trim();
    if (!raw) return null;
    if (/[^\x20-\x7E]/.test(raw)) return { emoji: raw };
    const faClass = resolveFaClass(raw);
    if (faClass) return { faClass };
    return null;
  });

  const parentCandidates = $derived(
    store.groups.filter((g) => g.id !== store.editingGroup?.id),
  );

  $effect(() => {
    if (store.groupModalOpen) {
      const editing = store.editingGroup;
      if (editing) {
        kind = "standard";
        name = editing.name;
        icon = editing.icon ?? "";
        parentId = editing.parent_id ?? "";
        description = editing.description ?? "";
      } else {
        kind = store.groupModalInitialKind;
        name = "";
        icon = "";
        parentId = store.groupModalInitialParentId ?? "";
        description = "";
      }
      iconPickerOpen = false;
      pveHost = "";
      pvePort = 22;
      pveUser = "root";
      pveSshThrough = true;
      pveSerialFallback = true;
      scriptBody = "";
      requestAnimationFrame(() => inputEl?.focus());
    }
  });

  async function submit(e: Event): Promise<void> {
    e.preventDefault();
    if (!name.trim() || busy) return;
    busy = true;
    const editing = store.editingGroup;
    if (editing) {
      await store.updateGroupById(
        editing.id,
        name.trim(),
        parentId || null,
        description.trim() || null,
        icon.trim() || null,
      );
    } else if (kind === "standard") {
      await store.addGroup(
        name,
        parentId || null,
        description.trim() || null,
        icon.trim() || null,
      );
    } else {
      await store.addDynamicGroup({
        name: name.trim(),
        parent_id: parentId || null,
        description: description.trim() || null,
        source_kind: kind,
        proxmox_host: kind === "proxmox" ? pveHost.trim() || null : null,
        proxmox_port: kind === "proxmox" ? Number(pvePort) || 22 : null,
        proxmox_username: kind === "proxmox" ? pveUser.trim() || "root" : null,
        proxmox_ssh_through_host: pveSshThrough,
        proxmox_serial_fallback: pveSerialFallback,
        script: kind === "script" ? scriptBody.trim() || null : null,
        working_directory: null,
      });
    }
    busy = false;
  }
</script>

{#if store.groupModalOpen}
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div
    class="backdrop"
    onclick={(e) => {
      if (e.target === e.currentTarget) store.groupModalOpen = false;
    }}
  >
    <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
    <form
      class="modal"
      onsubmit={submit}
      onkeydown={(e) => {
        if (e.key === "Escape") store.groupModalOpen = false;
      }}
    >
      <div class="modal-header">
        <h3>{isEdit ? "Edit Group" : "New Group"}</h3>
        <button type="button" class="close-btn" onclick={() => (store.groupModalOpen = false)}>
          ×
        </button>
      </div>

      {#if !isEdit}
        <div class="kind-switch">
          {#each [
            { id: "standard", label: "Standard" },
            { id: "proxmox", label: "Proxmox VE" },
            { id: "script", label: "Dynamic Script" },
          ] as const as opt (opt.id)}
            <button
              type="button"
              class={["kind-btn", kind === opt.id && "active"]}
              onclick={() => (kind = opt.id)}
            >
              {opt.label}
            </button>
          {/each}
        </div>
      {/if}

      <label class="field">
        <span>Group name</span>
        <input
          bind:this={inputEl}
          type="text"
          placeholder={kind === "proxmox" ? "Proxmox Homelab" : "Production"}
          bind:value={name}
          required
        />
      </label>

      <div class="field">
        <span>Icon</span>
        <div class="icon-row">
          <div class="icon-input-wrap">
            <span class="icon-preview" aria-hidden="true">
              {#if iconPreview?.emoji}
                {iconPreview.emoji}
              {:else if iconPreview?.faClass}
                <i class={iconPreview.faClass}></i>
              {:else}
                <i class="fa-solid fa-folder"></i>
              {/if}
            </span>
            <input
              type="text"
              placeholder="Emoji or Font Awesome icon name"
              bind:value={icon}
            />
          </div>
          <button
            type="button"
            class={["picker-btn", iconPickerOpen && "active"]}
            title="Choose icon"
            aria-label="Choose group icon"
            onclick={() => (iconPickerOpen = !iconPickerOpen)}
          >
            <i class="fa-solid fa-grip" aria-hidden="true"></i>
          </button>
          {#if icon.trim()}
            <button
              type="button"
              class="picker-btn"
              title="Reset icon"
              aria-label="Reset group icon"
              onclick={() => (icon = "")}
            >
              ×
            </button>
          {/if}
          {#if iconPickerOpen}
            <div class="picker-anchor">
              <IconPicker
                selected={icon}
                onselect={(val) => {
                  icon = val;
                  iconPickerOpen = false;
                }}
                onclose={() => (iconPickerOpen = false)}
              />
            </div>
          {/if}
        </div>
      </div>

      {#if !isEdit && kind === "proxmox"}
        <div class="grid-host">
          <label class="field">
            <span>Proxmox VE Node Host</span>
            <input type="text" placeholder="192.168.1.10" bind:value={pveHost} required />
          </label>
          <label class="field">
            <span>SSH Port</span>
            <input type="number" min="1" max="65535" bind:value={pvePort} />
          </label>
        </div>

        <label class="field">
          <span>SSH Username (needs pct/qm/pvesh access)</span>
          <input type="text" placeholder="root" bind:value={pveUser} />
        </label>

        <div class="check-row">
          <label class="check">
            <input type="checkbox" bind:checked={pveSshThrough} />
            <span>Jump through PVE host</span>
          </label>
          <label class="check">
            <input type="checkbox" bind:checked={pveSerialFallback} />
            <span>Serial console fallback</span>
          </label>
        </div>
      {:else if !isEdit && kind === "script"}
        <label class="field">
          <span>Discovery Command (outputs JSON array)</span>
          <input
            type="text"
            placeholder="python3 ~/scripts/inventory.py"
            bind:value={scriptBody}
            required
          />
        </label>
      {/if}

      <label class="field">
        <span>Parent group</span>
        <select bind:value={parentId}>
          <option value="">None (top-level)</option>
          {#each parentCandidates as g (g.id)}
            <option value={g.id}>{g.name}</option>
          {/each}
        </select>
      </label>

      <label class="field">
        <span>Description</span>
        <input type="text" placeholder="Optional notes" bind:value={description} />
      </label>

      <div class="modal-footer">
        <button type="button" class="btn" onclick={() => (store.groupModalOpen = false)}>
          Cancel
        </button>
        <button type="submit" class="btn primary" disabled={busy || !name.trim()}>
          {#if busy}
            {isEdit ? "Saving…" : "Creating…"}
          {:else}
            {isEdit ? "Save Changes" : "Create Group"}
          {/if}
        </button>
      </div>
    </form>
  </div>
{/if}

<style>
  .backdrop {
    position: fixed;
    inset: 0;
    background: rgba(0, 0, 0, 0.58);
    backdrop-filter: blur(2px);
    display: flex;
    align-items: center;
    justify-content: center;
    z-index: 110;
  }

  .modal {
    width: min(420px, calc(100vw - 32px));
    background: #1b1b20;
    border: 1px solid var(--border-strong);
    border-radius: 12px;
    padding: 18px 20px;
    box-shadow: 0 24px 60px rgba(0, 0, 0, 0.65);
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .modal-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }

  .modal-header h3 {
    margin: 0;
    font-size: 15px;
    font-weight: 600;
  }

  .close-btn {
    width: 24px;
    height: 24px;
    border-radius: 6px;
    color: var(--text-muted);
    font-size: 18px;
  }

  .close-btn:hover {
    background: var(--bg-elevated);
    color: var(--text-primary);
  }

  .field {
    display: flex;
    flex-direction: column;
    gap: 5px;
  }

  .field span {
    font-size: 11.5px;
    color: var(--text-secondary);
  }

  .field input,
  .field select {
    height: 34px;
    padding: 0 10px;
    border-radius: 7px;
    background: var(--bg-app);
    border: 1px solid var(--border-strong);
    color: var(--text-primary);
    outline: none;
  }

  .field input:focus,
  .field select:focus {
    border-color: var(--accent-blue);
  }

  .kind-switch {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: 5px;
  }

  .kind-btn {
    height: 30px;
    border-radius: 6px;
    background: var(--bg-app);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
    font-size: 11.5px;
    font-weight: 500;
  }

  .kind-btn.active {
    background: rgba(47, 109, 246, 0.18);
    border-color: var(--accent-blue);
    color: #fff;
  }

  .grid-host {
    display: grid;
    grid-template-columns: minmax(0, 1fr) 92px;
    gap: 8px;
  }

  .check-row {
    display: flex;
    flex-wrap: wrap;
    gap: 12px;
  }

  .check {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: 12px;
    color: var(--text-secondary);
  }

  .check input {
    accent-color: var(--accent-blue);
  }

  .modal-footer {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
    margin-top: 4px;
  }

  .btn {
    height: 33px;
    padding: 0 14px;
    border-radius: 7px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-strong);
    font-size: 12.5px;
  }

  .btn.primary {
    background: var(--accent-blue);
    border-color: var(--accent-blue);
    color: #fff;
  }

  .icon-row {
    position: relative;
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .icon-input-wrap {
    flex: 1;
    min-width: 0;
    height: 34px;
    padding: 0 10px;
    border-radius: 7px;
    background: var(--bg-app);
    border: 1px solid var(--border-strong);
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .icon-input-wrap:focus-within {
    border-color: var(--accent-blue);
  }

  .icon-input-wrap input {
    flex: 1;
    min-width: 0;
    height: 100%;
    padding: 0;
    border: none;
    background: transparent;
    color: var(--text-primary);
    outline: none;
  }

  .icon-preview {
    width: 18px;
    height: 18px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: var(--text-secondary);
    font-size: 13px;
    flex-shrink: 0;
  }

  .picker-btn {
    width: 34px;
    height: 34px;
    border-radius: 7px;
    background: var(--bg-app);
    border: 1px solid var(--border-strong);
    color: var(--text-secondary);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }

  .picker-btn:hover,
  .picker-btn.active {
    border-color: var(--accent-blue);
    color: var(--text-primary);
  }

  .picker-anchor {
    position: absolute;
    top: calc(100% + 6px);
    left: 0;
    z-index: 150;
  }
</style>
