<script lang="ts">
  import EnvironmentField from "./EnvironmentField.svelte";
  import { groupChoices } from "../lib/groupPaths";
  import { tr } from "../lib/i18n.svelte";
  import { resolveFaClass } from "../lib/iconClass";
  import { store } from "../lib/stores.svelte";
  import { getSshAgentInfo } from "../lib/api";
  import type { GroupLoginDto, TerminalColorsDto } from "../lib/types";
  import TerminalColors from "./TerminalColors.svelte";
  import { focusFirstField, modalFocus } from "../lib/modalFocus";
  import { FormGuard } from "../lib/unsaved";

  const NO_COLORS: TerminalColorsDto = { background: null, foreground: null, cursor: null };

  let name = $state("");
  let icon = $state("");
  let iconPickerOpen = $state(false);
  let parentId = $state("");
  let description = $state("");
  let environment = $state<string | null>(null);
  let busy = $state(false);
  let login = $state<GroupLoginDto>(emptyLogin());
  let password = $state("");
  let showLogin = $state(false);
  let theme = $state<TerminalColorsDto>({ ...NO_COLORS });
  let showTheme = $state(false);
  let keyFiles = $state<string[]>([]);
  let inputEl = $state<HTMLInputElement | null>(null);

  function emptyLogin(): GroupLoginDto {
    return {
      username: null,
      domain: null,
      has_password: false,
      ssh_key_path: null,
      ssh_jump_host_id: null,
    };
  }

  const inherited = $derived(store.inheritedLogin(parentId || null));
  const jumpHosts = $derived(store.connections.filter((c) => c.protocol.toLowerCase() === "ssh"));

  function connectionName(id: string | null): string | null {
    return store.connections.find((c) => c.id === id)?.name ?? null;
  }

  function fromParent(value: string | null, otherwise: string): string {
    return value ? tr("{value} (from the group above)", { value }) : otherwise;
  }

  const isEdit = $derived(store.editingGroup !== null);

  const iconPreview = $derived.by(() => {
    const raw = icon.trim();
    if (!raw) return null;
    if (/[^\x20-\x7E]/.test(raw)) return { emoji: raw };
    const faClass = resolveFaClass(raw);
    if (faClass) return { faClass };
    return null;
  });

  /** The groups that this one can go in: not itself, nor one inside it. */
  const parentCandidates = $derived(groupChoices(store.groups, store.editingGroup?.id));

  const guard = new FormGuard(() => [name, icon, parentId, description, environment, login, password, theme]);
  let formId = 0;

  $effect(() => {
    formId += 1;
    guard.stop();
    if (store.groupModalOpen) {
      busy = false;
      const editing = store.editingGroup;
      if (editing) {
        name = editing.name;
        icon = editing.icon ?? "";
        parentId = editing.parent_id ?? "";
        description = editing.description ?? "";
        environment = editing.environment ?? null;
      } else {
        name = "";
        icon = "";
        parentId = store.groupModalInitialParentId ?? "";
        description = "";
        environment = null;
      }
      const saved = editing?.login ?? emptyLogin();
      login = { ...saved };
      password = "";
      showLogin = Object.values(saved).some(Boolean);
      const colors = editing?.theme ?? NO_COLORS;
      theme = { ...colors };
      showTheme = Object.values(colors).some(Boolean);
      iconPickerOpen = false;
      void getSshAgentInfo()
        .then((info) => (keyFiles = info.available_keys.map((k) => k.path)))
        .catch(() => {});
      focusFirstField(() => inputEl);
      guard.start();
    }
  });

  async function submit(e: Event): Promise<void> {
    e.preventDefault();
    if (!name.trim() || busy) return;
    busy = true;
    const editing = store.editingGroup;
    const input = {
      name: name.trim(),
      parent_id: parentId || null,
      description: description.trim() || null,
      icon: icon.trim() || null,
      environment,
      theme: Object.values(theme).some(Boolean) ? $state.snapshot(theme) : null,
    };
    const typed = login.has_password && password ? password : null;
    const savedLogin = $state.snapshot(login);
    const mine = formId;
    const saved = editing
      ? await store.updateGroupById(editing.id, input, savedLogin, typed)
      : await store.addGroup(input, savedLogin, typed);
    // Another form may be open by now, with what was typed in it.
    if (mine !== formId) return;
    busy = false;
    if (saved) {
      store.groupModalOpen = false;
      store.editingGroup = null;
    }
  }

  function handleKeydown(e: KeyboardEvent): void {
    if (!store.groupModalOpen || !store.escapesForm(e)) return;
    e.preventDefault();
    if (iconPickerOpen) iconPickerOpen = false;
    else if (busy) store.groupModalOpen = false;
    else {
      void guard.leave(name.trim() || (isEdit ? tr("Edit Group") : tr("New Group")), () => {
        store.groupModalOpen = false;
      });
    }
  }
</script>

<svelte:window onkeydown={handleKeydown} />

{#if store.groupModalOpen}
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <div class="backdrop" {@attach modalFocus}>
    <form class="modal" onsubmit={submit}>
      <div class="modal-header">
        <h3>{isEdit ? tr("Edit Group") : tr("New Group")}</h3>
        <button type="button" class="close-btn" onclick={() => (store.groupModalOpen = false)}>
          ×
        </button>
      </div>

      <label class="field">
        <span>{tr("Group name")}</span>
        <input
          bind:this={inputEl}
          type="text"
          placeholder={tr("Production")}
          bind:value={name}
          required
        />
      </label>

      <div class="field">
        <span>{tr("Icon")}</span>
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
              placeholder={tr("Emoji or Font Awesome icon name")}
              bind:value={icon}
            />
          </div>
          <button
            type="button"
            class={["picker-btn", iconPickerOpen && "active"]}
            title={tr("Choose icon")}
            aria-label={tr("Choose group icon")}
            onclick={() => (iconPickerOpen = !iconPickerOpen)}
          >
            <i class="fa-solid fa-grip" aria-hidden="true"></i>
          </button>
          {#if icon.trim()}
            <button
              type="button"
              class="picker-btn"
              title={tr("Reset icon")}
              aria-label={tr("Reset group icon")}
              onclick={() => (icon = "")}
            >
              ×
            </button>
          {/if}
          {#if iconPickerOpen}
            <div class="picker-anchor">
              {#await import("./connection/IconPicker.svelte") then { default: IconPicker }}
                <IconPicker
                  selected={icon}
                  onselect={(val) => {
                    icon = val;
                    iconPickerOpen = false;
                  }}
                  onclose={() => (iconPickerOpen = false)}
                />
              {/await}
            </div>
          {/if}
        </div>
      </div>

      <label class="field">
        <span>{tr("Parent group")}</span>
        <select bind:value={parentId}>
          <option value="">{tr("None (top-level)")}</option>
          {#each parentCandidates as [id, path] (id)}
            <option value={id}>{path}</option>
          {/each}
        </select>
      </label>

      <div class="field environment">
        <span>{tr("Environment")}</span>
        <EnvironmentField bind:value={environment} groupId={parentId || null} />
        <small>{tr("In protected environments Nook asks before it pastes several lines, runs scripts or broadcasts")}</small>
      </div>

      <label class="field">
        <span>{tr("Description")}</span>
        <input type="text" placeholder={tr("Optional notes")} bind:value={description} />
      </label>

      <button type="button" class="login-head" aria-expanded={showLogin} onclick={() => (showLogin = !showLogin)}>
        <span>
          <strong>{tr("Login of the Group")}</strong>
          <small>{tr("Used by the connections in it that have none of their own")}</small>
        </span>
        <i class={["fa-solid", showLogin ? "fa-chevron-up" : "fa-chevron-down"]} aria-hidden="true"></i>
      </button>

      {#if showLogin}
        <div class="pair">
          <label class="field">
            <span>{tr("Username")}</span>
            <input
              type="text"
              autocapitalize="off"
              autocomplete="off"
              spellcheck="false"
              placeholder={fromParent(inherited.username, "")}
              value={login.username ?? ""}
              oninput={(e) => (login.username = e.currentTarget.value || null)}
            />
          </label>
          <label class="field">
            <span>{tr("Domain")}</span>
            <input
              type="text"
              autocomplete="off"
              spellcheck="false"
              placeholder={fromParent(inherited.domain, tr("CORP (optional)"))}
              value={login.domain ?? ""}
              oninput={(e) => (login.domain = e.currentTarget.value || null)}
            />
          </label>
        </div>

        <div class="pair">
          <label class="field">
            <span>{tr("Password")}</span>
            <select
              value={login.has_password ? "vault" : "none"}
              onchange={(e) => (login.has_password = e.currentTarget.value === "vault")}
            >
              <option value="none">
                {inherited.has_password ? tr("From the group above") : tr("Not saved")}
              </option>
              <option value="vault">{tr("In the vault")}</option>
            </select>
          </label>
          {#if login.has_password}
            <label class="field">
              <span>{tr("Vault Password")}</span>
              <input
                type="password"
                autocomplete="off"
                required={!store.editingGroup?.login?.has_password}
                placeholder={store.editingGroup?.login?.has_password ? tr("unchanged") : ""}
                bind:value={password}
              />
            </label>
          {/if}
        </div>
        {#if login.has_password}
          <p class="note">{tr("A connection uses it when its Password Source is \"Inherit (from group)\".")}</p>
        {/if}

        <label class="field">
          <span>{tr("SSH key file")}</span>
          <input
            type="text"
            autocapitalize="off"
            spellcheck="false"
            list="group-key-files"
            placeholder={fromParent(inherited.ssh_key_path, "~/.ssh/id_ed25519")}
            value={login.ssh_key_path ?? ""}
            oninput={(e) => (login.ssh_key_path = e.currentTarget.value || null)}
          />
          <datalist id="group-key-files">
            {#each keyFiles as path (path)}
              <option value={path}></option>
            {/each}
          </datalist>
        </label>
        {#if login.ssh_key_path}
          <p class="note">{tr("A connection uses it when its method is Public Key and it names no key.")}</p>
        {/if}

        <label class="field">
          <span>{tr("Jump Host")}</span>
          <select
            value={login.ssh_jump_host_id ?? ""}
            onchange={(e) => (login.ssh_jump_host_id = e.currentTarget.value || null)}
          >
            <option value="">{fromParent(connectionName(inherited.ssh_jump_host_id), tr("(None)"))}</option>
            {#each jumpHosts as host (host.id)}
              <option value={host.id}>{host.name} ({host.host})</option>
            {/each}
          </select>
        </label>
      {/if}

      <button type="button" class="login-head" aria-expanded={showTheme} onclick={() => (showTheme = !showTheme)}>
        <span>
          <strong>{tr("Terminal Theme")}</strong>
          <small>{tr("Used by the connections in it that have none of their own")}</small>
        </span>
        <i class={["fa-solid", showTheme ? "fa-chevron-up" : "fa-chevron-down"]} aria-hidden="true"></i>
      </button>

      {#if showTheme}
        <TerminalColors colors={theme} inherited={store.terminalColorsOf(parentId)} onchange={(colors) => (theme = colors)} />
      {/if}

      <div class="modal-footer">
        <button type="button" class="btn" onclick={() => (store.groupModalOpen = false)}>
          {tr("Cancel")}
        </button>
        <button type="submit" class="btn primary" disabled={busy || !name.trim()}>
          {#if busy}
            {isEdit ? tr("Saving…") : tr("Creating…")}
          {:else}
            {isEdit ? tr("Save Changes") : tr("Create Group")}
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
    width: min(460px, calc(100vw - 32px));
    max-height: calc(100vh - 32px);
    overflow-y: auto;
    background: var(--bg-surface);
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

  .field small {
    font-size: 11px;
    line-height: 1.4;
    color: var(--text-muted);
  }

  .field input,
  .field select,
  .field.environment :global(input),
  .field.environment :global(select) {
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

  .login-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 10px 2px 2px;
    border-top: 1px solid var(--border-subtle);
    text-align: left;
    color: var(--text-muted);
  }

  .login-head span {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .login-head strong {
    font-size: 12.8px;
    font-weight: 500;
    color: var(--text-primary);
  }

  .login-head small,
  .note {
    margin: 0;
    font-size: 11.5px;
    color: var(--text-muted);
  }

  .pair {
    display: flex;
    gap: 10px;
  }

  .pair .field {
    flex: 1 1 0;
    min-width: 0;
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
