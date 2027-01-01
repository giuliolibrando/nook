<script lang="ts">
  import { rich, tr } from "../../lib/i18n.svelte";
  import { onMount } from "svelte";
  import {
    addSshAgentKey,
    getSshAgentInfo,
    removeSshAgentKey,
    startSshAgent,
  } from "../../lib/api";
  import { store } from "../../lib/stores.svelte";
  import type {
    SaveVaultSettingsInput,
    SecretBackendProfileDto,
    SettingsDto,
    SshAgentInfoDto,
  } from "../../lib/types";
  import AddSecretBackendModal from "./AddSecretBackendModal.svelte";
  import NewSshKey from "./NewSshKey.svelte";
  import ToggleSwitch from "./ToggleSwitch.svelte";

  interface Props {
    draft: SettingsDto;
    oncommit: () => void;
  }

  let { draft = $bindable(), oncommit }: Props = $props();

  let vaultDraft = $state<SaveVaultSettingsInput>({
    preferred_backend: "macos_keychain",
    enable_fallback: true,
    kdbx_enabled: false,
    kdbx_path: null,
    bitwarden_server_url: null,
    pass_store_dir: null,
  });

  let unlockSecret = $state("");
  let unlockBusy = $state(false);

  // Modal wizard state for adding/editing named profiles
  let wizardOpen = $state(false);
  let editingProfile = $state<SecretBackendProfileDto | null>(null);
  let profileBusy = $state(false);
  let testingProfileId = $state<string | null>(null);

  let agentInfo = $state<SshAgentInfoDto | null>(null);
  let agentBusy = $state(false);
  let customKeyPath = $state("");
  let showAddKeyInput = $state(false);
  let newKeyOpen = $state(false);

  const backendNeedsUnlock = $derived(
    [
      "bitwarden",
      "kdbx_file",
      "keepassxc",
      "onepassword",
      "passbolt",
      "portable_encrypted_file",
    ].includes(vaultDraft.preferred_backend),
  );

  const selectedBackendUnlocked = $derived.by(() => {
    const vs = store.vaultStatus;
    if (!vs) return true;
    switch (vaultDraft.preferred_backend) {
      case "bitwarden":
        return vs.bitwarden_unlocked;
      case "kdbx_file":
      case "keepassxc":
        return vs.kdbx_unlocked;
      case "onepassword":
        return vs.onepassword_unlocked;
      case "passbolt":
        return vs.passbolt_unlocked;
      case "portable_encrypted_file":
        return vs.portable_unlocked;
      default:
        return true;
    }
  });

  const installedManagers = $derived(
    (store.vaultStatus?.detected_managers ?? []).filter((m) => m.installed),
  );

  $effect(() => {
    const vs = store.vaultStatus;
    if (!vs) return;
    vaultDraft = {
      preferred_backend: vs.preferred_backend,
      enable_fallback: vs.enable_fallback,
      kdbx_enabled: vs.kdbx_enabled,
      kdbx_path: vs.kdbx_path,
      bitwarden_server_url: vs.bitwarden_server_url,
      pass_store_dir: vs.pass_store_dir,
    };
  });

  onMount(() => {
    void store.loadVaultStatus();
    void refreshAgent();
  });

  async function saveVault(): Promise<void> {
    await store.persistVaultSettings({
      ...vaultDraft,
      kdbx_enabled:
        vaultDraft.preferred_backend === "kdbx_file" ||
        vaultDraft.preferred_backend === "keepassxc",
      kdbx_path: vaultDraft.kdbx_path?.trim() || null,
      bitwarden_server_url: vaultDraft.bitwarden_server_url?.trim() || null,
      pass_store_dir: vaultDraft.pass_store_dir?.trim() || null,
    });
  }

  async function handleUnlock(): Promise<void> {
    if (!unlockSecret || unlockBusy) return;
    unlockBusy = true;
    const ok = await store.unlockVault(vaultDraft.preferred_backend, unlockSecret);
    if (ok) unlockSecret = "";
    unlockBusy = false;
  }

  async function handleLock(): Promise<void> {
    if (unlockBusy) return;
    unlockBusy = true;
    await store.lockVault(vaultDraft.preferred_backend);
    unlockBusy = false;
  }

  function openNewProfileWizard(): void {
    editingProfile = null;
    wizardOpen = true;
  }

  function openEditProfileWizard(p: SecretBackendProfileDto): void {
    editingProfile = p;
    wizardOpen = true;
  }

  async function testProfile(prof: SecretBackendProfileDto): Promise<void> {
    if (testingProfileId) return;
    testingProfileId = prof.id;
    try {
      if (profileNeedsUnlock(prof.backend_type) && !prof.unlocked) {
        const unlocked = await store.promptUnlockVaultProfile(prof);
        if (unlocked) {
          store.showToast(tr("\"{name}\" connected and unlocked", { name: prof.name }));
        }
      } else {
        await store.loadVaultStatus();
        store.showToast(tr("\"{name}\" is ready", { name: prof.name }));
      }
    } finally {
      testingProfileId = null;
    }
  }

  function profileNeedsUnlock(backendType: string): boolean {
    return [
      "bitwarden",
      "kdbx_file",
      "keepassxc",
      "onepassword",
      "passbolt",
      "portable_encrypted_file",
    ].includes(backendType);
  }

  async function refreshAgent(): Promise<void> {
    agentBusy = true;
    try {
      agentInfo = await getSshAgentInfo();
    } catch (err) {
      store.showToast(err instanceof Error ? err.message : String(err), "error");
    } finally {
      agentBusy = false;
    }
  }

  async function handleStartAgent(): Promise<void> {
    agentBusy = true;
    try {
      agentInfo = await startSshAgent();
      store.showToast(tr("SSH agent started"));
    } catch (err) {
      store.showToast(err instanceof Error ? err.message : String(err), "error");
    } finally {
      agentBusy = false;
    }
  }

  async function handleAddKey(path: string): Promise<void> {
    if (!path.trim()) return;
    agentBusy = true;
    try {
      agentInfo = await addSshAgentKey(path);
      customKeyPath = "";
      showAddKeyInput = false;
      store.showToast(tr("SSH key loaded into agent"));
    } catch (err) {
      store.showToast(err instanceof Error ? err.message : String(err), "error");
    } finally {
      agentBusy = false;
    }
  }

  async function handleRemoveKey(path: string): Promise<void> {
    agentBusy = true;
    try {
      agentInfo = await removeSshAgentKey(path);
      store.showToast(tr("SSH key removed from agent"));
    } catch (err) {
      store.showToast(err instanceof Error ? err.message : String(err), "error");
    } finally {
      agentBusy = false;
    }
  }

  /** Whether an administrator lets passwords go in this vault. */
  const allowed = (vault: string): boolean => store.settings.policy.vaults?.includes(vault) ?? true;
</script>

<div class="sec-head">
  <div>
    <h3>{tr("Secrets & SSH Agent")}</h3>
    <p class="sec-sub">{tr("Encryption, credential storage, and SSH agent configuration")}</p>
  </div>
</div>

<div class="s-card">
  <div class="s-card-title">{tr("Secret Backend")}</div>

  <div class="primary-block">
    <strong class="primary-label">{tr("Primary Backend")}</strong>
    <div class="primary-select-wrap">
      <svg class="primary-select-ico" viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.5">
        <circle cx="7.2" cy="7.2" r="4.6" />
        <path d="M10.8 10.8 14 14" stroke-linecap="round" />
      </svg>
      <select
        class="primary-select"
        aria-label={tr("Primary Backend")}
        bind:value={vaultDraft.preferred_backend}
        onchange={() => void saveVault()}
      >
        {#if store.platform === "macos" || vaultDraft.preferred_backend === "macos_keychain"}
          <option value="macos_keychain" disabled={!allowed("macos_keychain")}>macOS Keychain</option>
        {/if}
        {#if store.platform === "linux" || vaultDraft.preferred_backend === "libsecret"}
          <option value="libsecret" disabled={!allowed("libsecret")}>{tr("Linux Secret Service (libsecret)")}</option>
        {/if}
        <option value="encrypted_file" disabled={!allowed("encrypted_file")}>{tr("Encrypted File (local)")}</option>
        <option value="portable_encrypted_file" disabled={!allowed("portable_encrypted_file")}>{tr("Portable Encrypted File")}</option>
        <option value="kdbx_file" disabled={!allowed("kdbx_file")}>{tr("KeePass (.kdbx file)")}</option>
        <option value="keepassxc" disabled={!allowed("keepassxc")}>KeePassXC</option>
        <option value="bitwarden" disabled={!allowed("bitwarden")}>{tr("Bitwarden CLI (bw)")}</option>
        <option value="onepassword" disabled={!allowed("onepassword")}>{tr("1Password CLI (op)")}</option>
        <option value="pass" disabled={!allowed("pass")}>{tr("pass (Unix Password Store)")}</option>
        <option value="passbolt" disabled={!allowed("passbolt")}>{tr("Passbolt CLI")}</option>
        <option value="proton_pass" disabled={!allowed("proton_pass")}>{tr("Proton Pass CLI")}</option>
      </select>
      <svg class="primary-select-chev" viewBox="0 0 12 12" width="11" height="11" fill="none" stroke="currentColor" stroke-width="1.6">
        <path d="M2.8 4.4 6 7.6l3.2-3.2" stroke-linecap="round" stroke-linejoin="round" />
      </svg>
    </div>
    {#if store.settings.policy.vaults || !store.settings.policy.saving_passwords}
      <p class="primary-desc">
        {store.settings.policy.saving_passwords
          ? tr("Your organization chooses the vaults where passwords can be saved.")
          : tr("Your organization does not allow passwords to be saved.")}
      </p>
    {/if}
    <p class="primary-desc">
      {tr("Choose the default secure storage for your secrets, SSH keys, and credentials.")}
    </p>
  </div>

  <div class="s-row">
    <div class="s-meta">
      <strong>{tr("Also read from encrypted file")}</strong>
      <span>{tr("Look for passwords in fallback stores if the primary backend has no match")}</span>
    </div>
    <ToggleSwitch
      bind:checked={vaultDraft.enable_fallback}
      ariaLabel={tr("Enable fallback chain")}
      onchange={() => void saveVault()}
    />
  </div>

  {#if vaultDraft.preferred_backend === "kdbx_file" || vaultDraft.preferred_backend === "keepassxc"}
    <div class="s-row">
      <div class="s-meta">
        <strong>{tr("KeePass database (.kdbx)")}</strong>
        <span>{tr("Absolute path to your KDBX database file")}</span>
      </div>
      <input
        aria-label={tr("KeePass database (.kdbx)")}
        type="text"
        class="s-input"
        placeholder="~/Vault/passwords.kdbx"
        value={vaultDraft.kdbx_path ?? ""}
        oninput={(e) => (vaultDraft.kdbx_path = e.currentTarget.value)}
        onblur={() => void saveVault()}
      />
    </div>
  {:else if vaultDraft.preferred_backend === "bitwarden"}
    <div class="s-row">
      <div class="s-meta">
        <strong>{tr("Bitwarden server URL")}</strong>
        <span>{tr("Leave empty for the server that bw uses already, or enter another URL")}</span>
      </div>
      <input
        aria-label={tr("Bitwarden server URL")}
        type="text"
        class="s-input"
        placeholder="https://vault.bitwarden.com"
        value={vaultDraft.bitwarden_server_url ?? ""}
        oninput={(e) => (vaultDraft.bitwarden_server_url = e.currentTarget.value)}
        onblur={() => void saveVault()}
      />
    </div>
  {:else if vaultDraft.preferred_backend === "pass"}
    <div class="s-row">
      <div class="s-meta">
        <strong>{tr("Password store directory")}</strong>
        <span>{tr("Defaults to ~/.password-store")}</span>
      </div>
      <input
        aria-label={tr("Password store directory")}
        type="text"
        class="s-input"
        placeholder="~/.password-store"
        value={vaultDraft.pass_store_dir ?? ""}
        oninput={(e) => (vaultDraft.pass_store_dir = e.currentTarget.value)}
        onblur={() => void saveVault()}
      />
    </div>
  {/if}

  {#if backendNeedsUnlock}
    <div class="s-row unlock-inline">
      <div class="s-meta">
        <strong>{tr("Session Unlock")}</strong>
        <span>
          {selectedBackendUnlocked
            ? tr("Unlocked in memory for this Nook session")
            : tr("Enter master password or token to unlock")}
        </span>
        {#if vaultDraft.preferred_backend === "bitwarden" && !selectedBackendUnlocked}
          <button
            type="button"
            class="sign-in-link"
            onclick={() => void store.signInToBitwarden(null)}
          >{tr("Sign in, also with a 2FA code")}</button>
        {/if}
      </div>
      <div class="inline-controls">
        <input
          aria-label={tr("Session Unlock")}
          type="password"
          class="s-input compact-input"
          placeholder={vaultDraft.preferred_backend === "onepassword"
            ? tr("Service token…")
            : tr("Master password…")}
          bind:value={unlockSecret}
          onkeydown={(e) => {
            if (e.key === "Enter") {
              e.preventDefault();
              void handleUnlock();
            }
          }}
        />
        <button
          type="button"
          class="s-btn-primary"
          disabled={unlockBusy || !unlockSecret}
          onclick={() => void handleUnlock()}
        >
          {unlockBusy ? "…" : tr("Unlock")}
        </button>
        {#if selectedBackendUnlocked}
          <button
            type="button"
            class="s-btn-subtle"
            disabled={unlockBusy}
            onclick={() => void handleLock()}
          >
            {tr("Lock")}
          </button>
        {/if}
      </div>
    </div>
  {/if}

</div>

<div class="s-card">
  <div class="s-row profiles-card-head">
    <div class="s-meta">
      <strong>{tr("Backends & Profiles")}</strong>
      <span>
        {store.vaultStatus
          ? tr("Configured: {count} · Found in the system: {detected}", { count: store.vaultStatus.backend_profiles.length, detected: installedManagers.length })
          : tr("Configure multiple vaults (Bitwarden, Vaultwarden, KeePass…)")}
      </span>
    </div>
    <button
      type="button"
      class="s-btn-primary"
      onclick={openNewProfileWizard}
    >
      {tr("+ Add Backend")}
    </button>
  </div>

  {#if store.vaultStatus}
    <div class="profiles-table-wrap">
      <div class="profiles-table">
        <div class="pt-head">
          <span>{tr("Name")}</span>
          <span>{tr("Type")}</span>
          <span class="pt-actions-col">{tr("Actions")}</span>
        </div>

        {#if store.vaultStatus.backend_profiles.length === 0}
          <div class="pt-empty">
            {#each rich("No named backend profiles yet. Click <1>+ Add Backend</1> to configure one.") as part}{#if part.tag === 1}<strong>{part.text}</strong>{:else}{part.text}{/if}{/each}
          </div>
        {:else}
          {#each store.vaultStatus.backend_profiles as prof (prof.id)}
            <div class="pt-row-group">
              <div class="pt-row">
                <div class="pt-name-cell">
                  <span class="pt-icon-box" aria-hidden="true">
                    {#if prof.backend_type === "bitwarden"}
                      <svg viewBox="0 0 18 18" width="16" height="16" fill="currentColor">
                        <path d="M9 1.6 2.8 4.1v4.7c0 3.9 2.6 6.7 6.2 7.6 3.6-.9 6.2-3.7 6.2-7.6V4.1L9 1.6Zm0 1.8v11.1c-2.5-.8-4.4-2.8-4.4-5.7V5.3L9 3.4Z" />
                      </svg>
                    {:else if prof.backend_type === "kdbx_file" || prof.backend_type === "keepassxc"}
                      <i class="fa-solid fa-key"></i>
                    {:else if prof.backend_type === "onepassword"}
                      <i class="fa-solid fa-lock"></i>
                    {:else if prof.backend_type === "passbolt" || prof.backend_type === "proton_pass"}
                      <i class="fa-solid fa-shield-halved"></i>
                    {:else}
                      <i class="fa-solid fa-vault"></i>
                    {/if}
                  </span>
                  <div class="pt-name">
                    <strong>{prof.name}</strong>
                    {#if prof.bitwarden_server_url}
                      <span>{prof.bitwarden_server_url}</span>
                    {:else if prof.kdbx_path}
                      <span>{prof.kdbx_path}</span>
                    {:else if prof.pass_store_dir}
                      <span>{prof.pass_store_dir}</span>
                    {/if}
                  </div>
                </div>
                <div class="pt-type">{prof.backend_label}</div>
                <div class="pt-actions">
                  <button
                    type="button"
                    class="pt-btn"
                    onclick={() => openEditProfileWizard(prof)}
                  >
                    <svg viewBox="0 0 16 16" width="12" height="12" fill="none" stroke="currentColor" stroke-width="1.35" stroke-linejoin="round">
                      <path d="M11.2 2.6a1.6 1.6 0 0 1 2.2 2.2L5.6 12.6l-3 .8.8-3 7.8-7.8Z" />
                    </svg>
                    <span>{tr("Edit")}</span>
                  </button>
                  <button
                    type="button"
                    class="pt-btn danger"
                    disabled={profileBusy}
                    onclick={() => void store.removeVaultProfile(prof.id, prof.name)}
                  >
                    <svg viewBox="0 0 16 16" width="12" height="12" fill="none" stroke="currentColor" stroke-width="1.35" stroke-linecap="round" stroke-linejoin="round">
                      <path d="M3 4.5h10M6 4.5V3.1a.8.8 0 0 1 .8-.8h2.4a.8.8 0 0 1 .8.8v1.4M4.3 4.5l.6 8.3a1.2 1.2 0 0 0 1.2 1.1h3.8a1.2 1.2 0 0 0 1.2-1.1l.6-8.3" />
                    </svg>
                    <span>{tr("Delete")}</span>
                  </button>
                  <button
                    type="button"
                    class="pt-btn"
                    disabled={testingProfileId === prof.id}
                    onclick={() => void testProfile(prof)}
                  >
                    <svg viewBox="0 0 16 16" width="12" height="12" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round">
                      <path d="M3.2 8.4 6.5 11.6 12.8 4.6" />
                    </svg>
                    <span>{testingProfileId === prof.id ? tr("Testing…") : tr("Test")}</span>
                  </button>
                </div>
              </div>
            </div>
          {/each}
        {/if}
      </div>
    </div>

    <div class="detected-section">
      <div class="sub-section-head">{tr("Detected System Password Managers")}</div>
      {#if installedManagers.length === 0}
        <div class="detected-empty">{tr("No external CLI password managers detected on this system.")}</div>
      {:else}
        {#each installedManagers as mgr (mgr.id)}
          <div class="detected-row">
            <div class="detected-meta">
              <strong>{mgr.name}</strong>
            </div>
            <span class="version-badge">{mgr.version ?? tr("Available")}</span>
          </div>
        {/each}
      {/if}
    </div>
  {/if}
</div>

<div class="s-card">
  <div class="s-card-title">{tr("SSH Agent Status")}</div>

  <div class="s-row">
    <div class="s-meta">
      <strong>{tr("Status")}</strong>
    </div>
    <span class={["status-pill", agentInfo?.running && "ready"]}>
      {agentInfo?.running ? tr("Running") : tr("Stopped")}
    </span>
  </div>

  <div class="s-row">
    <div class="s-meta">
      <strong>{tr("Socket")}</strong>
    </div>
    <span class="socket-val">
      {agentInfo?.socket_path ?? tr("No agent socket detected")}
    </span>
  </div>

  <div class="s-row">
    <div class="s-meta">
      <strong>{tr("Controls")}</strong>
    </div>
    <div class="inline-controls">
      <button
        type="button"
        class="s-btn-subtle"
        disabled={agentBusy || Boolean(agentInfo?.running)}
        onclick={() => void handleStartAgent()}
      >
        {agentInfo?.running ? tr("Agent Running") : tr("▷ Start Agent")}
      </button>
      <button
        type="button"
        class="s-btn-icon"
        title={tr("Refresh SSH Agent status")}
        disabled={agentBusy}
        onclick={() => void refreshAgent()}
      >
        ↻
      </button>
    </div>
  </div>
</div>

<div class="s-card">
  <div class="s-card-title">{tr("Custom Socket")}</div>
  <div class="s-row">
    <div class="s-meta">
      <strong>{tr("Custom SSH Agent Socket Path")}</strong>
      <span>{tr("Used by every SSH, SFTP, and tunnel session")}</span>
    </div>
    <input
      aria-label={tr("Custom SSH Agent Socket Path")}
      type="text"
      class="s-input"
      placeholder={tr("System default")}
      value={draft.ssh_agent_socket ?? ""}
      oninput={(e) => (draft.ssh_agent_socket = e.currentTarget.value)}
      onblur={() => {
        oncommit();
        void refreshAgent();
      }}
    />
  </div>
</div>

<div class="s-card">
  <div class="s-card-header-bar">
    <div class="s-card-title">{tr("Loaded Keys")}</div>
    <button
      type="button"
      class="s-btn-subtle"
      onclick={() => (showAddKeyInput = !showAddKeyInput)}
    >
      {tr("+ Add Key")}
    </button>
  </div>

  {#if showAddKeyInput}
    <div class="s-row">
      <input
        type="text"
        class="s-input full-input"
        placeholder="~/.ssh/id_ed25519"
        bind:value={customKeyPath}
      />
      <button
        type="button"
        class="s-btn-primary"
        disabled={agentBusy || !customKeyPath.trim()}
        onclick={() => void handleAddKey(customKeyPath)}
      >
        {tr("Load")}
      </button>
    </div>
  {/if}

  {#if !agentInfo || agentInfo.loaded_keys.length === 0}
    <div class="s-row">
      <div class="s-meta">
        <strong>{tr("No keys loaded")}</strong>
        <span>{tr("Add keys using ssh-add or the + button below")}</span>
      </div>
    </div>
  {:else}
    {#each agentInfo.loaded_keys as key (key.fingerprint)}
      <div class="s-row">
        <div class="s-meta">
          <strong>{key.comment || key.key_type}</strong>
          <span class="mono-text">{tr("{key_type} {bits}-bit · {fingerprint}", { key_type: key.key_type, bits: key.bits, fingerprint: key.fingerprint })}</span>
        </div>
        {#if key.comment.startsWith("/") || key.comment.startsWith("~")}
          <button
            type="button"
            class="s-btn-subtle"
            disabled={agentBusy}
            onclick={() => void handleRemoveKey(key.comment)}
          >
            {tr("Unload")}
          </button>
        {/if}
      </div>
    {/each}
  {/if}
</div>

<div class="s-card">
  <div class="s-row profiles-card-head">
    <div class="s-card-title">{tr("Available Key Files (found in ~/.ssh/)")}</div>
    <button type="button" class="s-btn-subtle" onclick={() => (newKeyOpen = !newKeyOpen)}>
      {tr("+ New Key")}
    </button>
  </div>
  {#if newKeyOpen}
    <NewSshKey
      agentRunning={agentInfo?.running ?? false}
      oncreated={() => void refreshAgent()}
      onclose={() => (newKeyOpen = false)}
    />
  {/if}
  {#if !agentInfo || agentInfo.available_keys.length === 0}
    <div class="s-empty">{tr("No private key files found in ~/.ssh/")}</div>
  {:else}
    {#each agentInfo.available_keys as keyfile (keyfile.path)}
      <div class="s-row">
        <div class="s-meta">
          <strong>{keyfile.name}</strong>
          <span class="mono-text">{keyfile.path}</span>
        </div>
        <button
          type="button"
          class="s-btn-icon"
          title={tr("Load key into SSH agent")}
          disabled={agentBusy}
          onclick={() => void handleAddKey(keyfile.path)}
        >
          +
        </button>
      </div>
    {/each}
  {/if}
</div>

{#if wizardOpen}
  <AddSecretBackendModal
    profile={editingProfile}
    onclose={() => {
      wizardOpen = false;
      editingProfile = null;
    }}
  />
{/if}

<style>
  .sign-in-link {
    align-self: flex-start;
    margin-top: 4px;
    padding: 0;
    border: none;
    background: none;
    font: inherit;
    font-size: 12px;
    color: var(--accent-blue);
    text-decoration: underline;
    cursor: pointer;
  }

  .primary-block {
    padding: 4px 16px 14px;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .primary-label {
    font-size: 13px;
    font-weight: 600;
    color: var(--text-primary);
  }

  .primary-select-wrap {
    position: relative;
    display: flex;
    align-items: center;
    max-width: 340px;
    height: 36px;
    border-radius: 7px;
    background: var(--bg-app);
    border: 1px solid var(--border-strong);
  }

  .primary-select-wrap:focus-within {
    border-color: var(--accent-blue);
  }

  .primary-select-ico {
    position: absolute;
    left: 11px;
    color: var(--text-muted);
    pointer-events: none;
  }

  .primary-select {
    width: 100%;
    height: 100%;
    padding: 0 32px 0 33px;
    background: transparent;
    border: none;
    outline: none;
    appearance: none;
    -webkit-appearance: none;
    color: var(--text-primary);
    font-size: 13px;
    cursor: pointer;
  }

  .primary-select-chev {
    position: absolute;
    right: 11px;
    color: var(--text-muted);
    pointer-events: none;
  }

  .primary-desc {
    margin: 0;
    font-size: 11.5px;
    color: var(--text-muted);
    line-height: 1.4;
  }

  .inline-controls {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-shrink: 0;
  }

  .compact-input {
    width: 170px;
  }

  .full-input {
    flex: 1;
    width: auto;
  }

  .socket-val {
    font-family: var(--font-mono);
    font-size: 11.5px;
    color: var(--text-secondary);
    max-width: 340px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .mono-text {
    font-family: var(--font-mono);
    font-size: 11px;
  }

  .profiles-card-head {
    border-top: none !important;
  }

  .profiles-table-wrap {
    padding: 4px 16px 14px;
  }

  /* The rows take their columns from here: each would else make its own, as wide as its buttons. */
  .profiles-table {
    display: grid;
    grid-template-columns: minmax(0, 1.8fr) minmax(110px, 0.9fr) auto;
    column-gap: 14px;
    border-radius: 9px;
    background: var(--bg-app);
    border: 1px solid var(--border-subtle);
    overflow: hidden;
  }

  .pt-head,
  .pt-row-group,
  .pt-row {
    display: grid;
    grid-column: 1 / -1;
    /* For a web view that does not know `subgrid`. */
    grid-template-columns: minmax(210px, 1.8fr) minmax(110px, 0.9fr) auto;
    grid-template-columns: subgrid;
    column-gap: 14px;
    align-items: center;
  }

  .pt-head,
  .pt-row {
    padding: 12px 14px;
  }

  .pt-head {
    padding-top: 10px;
    padding-bottom: 10px;
    font-size: 10.5px;
    font-weight: 700;
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--text-muted);
    border-bottom: 1px solid var(--border-subtle);
  }

  .pt-actions-col {
    text-align: right;
  }

  .pt-row-group {
    border-top: 1px solid var(--border-subtle);
  }

  .pt-row-group:first-of-type {
    border-top: none;
  }

  .pt-name-cell {
    display: flex;
    align-items: center;
    gap: 11px;
    min-width: 0;
  }

  .pt-icon-box {
    width: 30px;
    height: 30px;
    border-radius: 7px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-subtle);
    color: var(--text-primary);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    font-size: 13px;
    flex-shrink: 0;
  }

  .pt-name {
    min-width: 0;
  }

  .pt-name strong {
    display: block;
    font-size: 13px;
    font-weight: 500;
    color: var(--text-primary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .pt-name span {
    display: block;
    font-size: 11px;
    color: var(--text-muted);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    margin-top: 1px;
  }

  .pt-type {
    font-size: 12.5px;
    color: var(--text-secondary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .pt-actions {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: 6px;
  }

  .pt-btn {
    height: 28px;
    padding: 0 10px;
    border-radius: 6px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-strong);
    color: var(--text-primary);
    font-size: 12px;
    font-weight: 500;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    white-space: nowrap;
  }

  .pt-btn:hover:not(:disabled) {
    background: var(--bg-active-row);
  }

  .pt-btn.danger:hover:not(:disabled) {
    border-color: color-mix(in srgb, var(--status-red) 45%, transparent);
    color: var(--status-red);
  }

  .pt-btn:disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }

  .pt-empty {
    grid-column: 1 / -1;
    padding: 16px 14px;
    font-size: 12px;
    color: var(--text-muted);
    text-align: center;
  }

  .detected-section {
    border-top: 1px solid var(--border-subtle);
    padding: 12px 16px 14px;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .sub-section-head {
    font-size: 10.5px;
    font-weight: 700;
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--text-muted);
  }

  .detected-empty {
    font-size: 12px;
    color: var(--text-muted);
  }

  .detected-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 4px 0;
  }

  .detected-meta strong {
    display: block;
    font-size: 13px;
    font-weight: 600;
    color: var(--text-primary);
  }

  .version-badge {
    font-family: var(--font-mono);
    font-size: 11.5px;
    padding: 3px 9px;
    border-radius: 6px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
    white-space: nowrap;
  }
</style>
