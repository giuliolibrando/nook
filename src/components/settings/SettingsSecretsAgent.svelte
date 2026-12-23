<script lang="ts">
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
  let profileUnlockSecrets = $state<Record<string, string>>({});

  let agentInfo = $state<SshAgentInfoDto | null>(null);
  let agentBusy = $state(false);
  let customKeyPath = $state("");
  let showAddKeyInput = $state(false);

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

  async function unlockProfile(id: string): Promise<void> {
    const secret = profileUnlockSecrets[id] ?? "";
    if (!secret || profileBusy) return;
    profileBusy = true;
    const ok = await store.unlockVaultProfileById(id, secret);
    if (ok) {
      profileUnlockSecrets = { ...profileUnlockSecrets, [id]: "" };
    }
    profileBusy = false;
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
      store.showToast("SSH agent started");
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
      store.showToast("SSH key loaded into agent");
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
      store.showToast("SSH key removed from agent");
    } catch (err) {
      store.showToast(err instanceof Error ? err.message : String(err), "error");
    } finally {
      agentBusy = false;
    }
  }
</script>

<div class="sec-head">
  <div>
    <h3>Secrets &amp; SSH Agent</h3>
    <p class="sec-sub">Encryption, credential storage, and SSH agent configuration</p>
  </div>
</div>

<div class="s-card">
  <div class="s-card-title">Secret Backend</div>

  <div class="primary-block">
    <strong class="primary-label">Primary Backend</strong>
    <div class="primary-select-wrap">
      <svg class="primary-select-ico" viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.5">
        <circle cx="7.2" cy="7.2" r="4.6" />
        <path d="M10.8 10.8 14 14" stroke-linecap="round" />
      </svg>
      <select
        class="primary-select"
        aria-label="Primary Backend"
        bind:value={vaultDraft.preferred_backend}
        onchange={() => void saveVault()}
      >
        <option value="macos_keychain">macOS Keychain</option>
        <option value="libsecret">Linux Secret Service (libsecret)</option>
        <option value="encrypted_file">Encrypted File (local)</option>
        <option value="portable_encrypted_file">Portable Encrypted File</option>
        <option value="kdbx_file">KeePass (.kdbx file)</option>
        <option value="keepassxc">KeePassXC</option>
        <option value="bitwarden">Bitwarden CLI (bw)</option>
        <option value="onepassword">1Password CLI (op)</option>
        <option value="pass">pass (Unix Password Store)</option>
        <option value="passbolt">Passbolt CLI</option>
        <option value="proton_pass">Proton Pass CLI</option>
      </select>
      <svg class="primary-select-chev" viewBox="0 0 12 12" width="11" height="11" fill="none" stroke="currentColor" stroke-width="1.6">
        <path d="M2.8 4.4 6 7.6l3.2-3.2" stroke-linecap="round" stroke-linejoin="round" />
      </svg>
    </div>
    <p class="primary-desc">
      Choose the default secure storage for your secrets, SSH keys, and credentials.
    </p>
  </div>

  <div class="s-row">
    <div class="s-meta">
      <strong>Also read from encrypted file</strong>
      <span>Look for passwords in fallback stores if the primary backend has no match</span>
    </div>
    <ToggleSwitch
      bind:checked={vaultDraft.enable_fallback}
      ariaLabel="Enable fallback chain"
      onchange={() => void saveVault()}
    />
  </div>

  {#if vaultDraft.preferred_backend === "kdbx_file" || vaultDraft.preferred_backend === "keepassxc"}
    <div class="s-row">
      <div class="s-meta">
        <strong>KeePass database (.kdbx)</strong>
        <span>Absolute path to your KDBX database file</span>
      </div>
      <input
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
        <strong>Bitwarden server URL</strong>
        <span>Leave empty for bitwarden.com or enter your self-hosted URL</span>
      </div>
      <input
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
        <strong>Password store directory</strong>
        <span>Defaults to ~/.password-store</span>
      </div>
      <input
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
        <strong>Session Unlock</strong>
        <span>
          {selectedBackendUnlocked
            ? "Unlocked in memory for this Nook session"
            : "Enter master password or token to unlock"}
        </span>
      </div>
      <div class="inline-controls">
        <input
          type="password"
          class="s-input compact-input"
          placeholder={vaultDraft.preferred_backend === "onepassword"
            ? "Service token…"
            : "Master password…"}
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
          {unlockBusy ? "…" : "Unlock"}
        </button>
        {#if selectedBackendUnlocked}
          <button
            type="button"
            class="s-btn-subtle"
            disabled={unlockBusy}
            onclick={() => void handleLock()}
          >
            Lock
          </button>
        {/if}
      </div>
    </div>
  {/if}

  <div class="s-row">
    <div class="s-meta">
      <strong>Backends &amp; Profiles</strong>
      <span>
        {store.vaultStatus
          ? `${store.vaultStatus.backend_profiles.length} configured · ${installedManagers.length} system managers detected`
          : "Configure multiple vaults (Bitwarden, Vaultwarden, KeePass…)"}
      </span>
    </div>
    <button
      type="button"
      class="s-btn-primary"
      onclick={openNewProfileWizard}
    >
      + Add Backend
    </button>
  </div>

  {#if store.vaultStatus}
    <div class="profiles-table-wrap">
      <div class="profiles-table">
        <div class="pt-head">
          <span>Name</span>
          <span>Type</span>
          <span>Status</span>
          <span class="pt-actions-col">Actions</span>
        </div>

        {#if store.vaultStatus.backend_profiles.length === 0}
          <div class="pt-empty">
            No named backend profiles yet. Click <strong>+ Add Backend</strong> to configure one.
          </div>
        {:else}
          {#each store.vaultStatus.backend_profiles as prof (prof.id)}
            <div class="pt-row-group">
              <div class="pt-row">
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
                <div class="pt-type">{prof.backend_label}</div>
                <div class="pt-status">
                  <span class={["pt-status-pill", prof.unlocked && "ready"]}>
                    <span class="pt-dot"></span>
                    {prof.unlocked ? "Ready" : "Locked"}
                  </span>
                </div>
                <div class="pt-actions">
                  {#if profileNeedsUnlock(prof.backend_type) && prof.unlocked}
                    <button
                      type="button"
                      class="pt-btn"
                      title="Lock session"
                      disabled={profileBusy}
                      onclick={() => void store.lockVaultProfileById(prof.id)}
                    >
                      <i class="fa-solid fa-lock" aria-hidden="true"></i>
                      <span>Lock</span>
                    </button>
                  {/if}
                  <button
                    type="button"
                    class="pt-btn"
                    onclick={() => openEditProfileWizard(prof)}
                  >
                    <svg viewBox="0 0 16 16" width="12" height="12" fill="none" stroke="currentColor" stroke-width="1.35" stroke-linejoin="round">
                      <path d="M11.2 2.6a1.6 1.6 0 0 1 2.2 2.2L5.6 12.6l-3 .8.8-3 7.8-7.8Z" />
                    </svg>
                    <span>Edit</span>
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
                    <span>Delete</span>
                  </button>
                </div>
              </div>

              {#if profileNeedsUnlock(prof.backend_type) && !prof.unlocked}
                <div class="pt-unlock-row">
                  <input
                    type="password"
                    class="s-input unlock-field"
                    placeholder="Master password..."
                    value={profileUnlockSecrets[prof.id] ?? ""}
                    oninput={(e) => {
                      profileUnlockSecrets = {
                        ...profileUnlockSecrets,
                        [prof.id]: e.currentTarget.value,
                      };
                    }}
                    onkeydown={(e) => {
                      if (e.key === "Enter") {
                        e.preventDefault();
                        void unlockProfile(prof.id);
                      }
                    }}
                  />
                  <button
                    type="button"
                    class="s-btn-primary"
                    disabled={profileBusy || !(profileUnlockSecrets[prof.id] ?? "")}
                    onclick={() => void unlockProfile(prof.id)}
                  >
                    Unlock
                  </button>
                </div>
              {/if}
            </div>
          {/each}
        {/if}
      </div>
    </div>

    <div class="detected-section">
      <div class="sub-section-head">Detected System Password Managers</div>
      {#if installedManagers.length === 0}
        <div class="detected-empty">No external CLI password managers detected on this system.</div>
      {:else}
        {#each installedManagers as mgr (mgr.id)}
          <div class="detected-row">
            <div class="detected-meta">
              <strong>{mgr.name}</strong>
              {#if mgr.status_message}
                <span>{mgr.status_message}</span>
              {/if}
            </div>
            <span class="version-badge">{mgr.version ?? "Available"}</span>
          </div>
        {/each}
      {/if}
    </div>
  {/if}
</div>

<div class="s-card">
  <div class="s-card-title">SSH Agent Status</div>

  <div class="s-row">
    <div class="s-meta">
      <strong>Status</strong>
    </div>
    <span class={["status-pill", agentInfo?.running && "ready"]}>
      {agentInfo?.running ? "Running" : "Stopped"}
    </span>
  </div>

  <div class="s-row">
    <div class="s-meta">
      <strong>Socket</strong>
    </div>
    <span class="socket-val">
      {agentInfo?.socket_path ?? "No agent socket detected"}
    </span>
  </div>

  <div class="s-row">
    <div class="s-meta">
      <strong>Controls</strong>
    </div>
    <div class="inline-controls">
      <button
        type="button"
        class="s-btn-subtle"
        disabled={agentBusy}
        onclick={() => void handleStartAgent()}
      >
        ▷ Start Agent
      </button>
      <button
        type="button"
        class="s-btn-icon"
        title="Refresh SSH Agent status"
        disabled={agentBusy}
        onclick={() => void refreshAgent()}
      >
        ↻
      </button>
    </div>
  </div>
</div>

<div class="s-card">
  <div class="s-card-title">Custom Socket</div>
  <div class="s-row">
    <div class="s-meta">
      <strong>Custom SSH Agent Socket Path</strong>
      <span>Used by every SSH, SFTP, and tunnel session</span>
    </div>
    <input
      type="text"
      class="s-input"
      placeholder="System default"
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
    <div class="s-card-title">Loaded Keys</div>
    <button
      type="button"
      class="s-btn-subtle"
      onclick={() => (showAddKeyInput = !showAddKeyInput)}
    >
      + Add Key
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
        Load
      </button>
    </div>
  {/if}

  {#if !agentInfo || agentInfo.loaded_keys.length === 0}
    <div class="s-row">
      <div class="s-meta">
        <strong>No keys loaded</strong>
        <span>Add keys using ssh-add or the + button below</span>
      </div>
    </div>
  {:else}
    {#each agentInfo.loaded_keys as key (key.fingerprint)}
      <div class="s-row">
        <div class="s-meta">
          <strong>{key.comment || key.key_type}</strong>
          <span class="mono-text">{key.key_type} {key.bits}-bit · {key.fingerprint}</span>
        </div>
        {#if key.comment.startsWith("/") || key.comment.startsWith("~")}
          <button
            type="button"
            class="s-btn-subtle"
            disabled={agentBusy}
            onclick={() => void handleRemoveKey(key.comment)}
          >
            Unload
          </button>
        {/if}
      </div>
    {/each}
  {/if}
</div>

<div class="s-card">
  <div class="s-card-title">Available Key Files (found in ~/.ssh/)</div>
  {#if !agentInfo || agentInfo.available_keys.length === 0}
    <div class="s-empty">No private key files found in ~/.ssh/</div>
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
          title="Load key into SSH agent"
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
    background: #141519;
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

  .unlock-field {
    width: 240px;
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

  .profiles-table-wrap {
    padding: 0 16px 14px;
  }

  .profiles-table {
    border-radius: 9px;
    background: #141519;
    border: 1px solid var(--border-subtle);
    overflow: hidden;
  }

  .pt-head,
  .pt-row {
    display: grid;
    grid-template-columns: minmax(150px, 1.4fr) minmax(120px, 1.1fr) 105px auto;
    align-items: center;
    gap: 12px;
    padding: 10px 14px;
  }

  .pt-head {
    font-size: 10.5px;
    font-weight: 700;
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--text-muted);
    border-bottom: 1px solid rgba(255, 255, 255, 0.06);
  }

  .pt-actions-col {
    text-align: right;
  }

  .pt-row-group {
    border-top: 1px solid rgba(255, 255, 255, 0.05);
  }

  .pt-row-group:first-of-type {
    border-top: none;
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

  .pt-status-pill {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 3px 9px;
    border-radius: 999px;
    background: rgba(255, 255, 255, 0.06);
    color: var(--text-muted);
    font-size: 11.5px;
    font-weight: 500;
    white-space: nowrap;
  }

  .pt-status-pill.ready {
    background: rgba(34, 197, 94, 0.14);
    color: #4ade80;
  }

  .pt-dot {
    width: 6px;
    height: 6px;
    border-radius: 999px;
    background: currentColor;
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
    border-color: rgba(241, 92, 92, 0.45);
    color: #fca5a5;
  }

  .pt-btn:disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }

  .pt-unlock-row {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 0 14px 12px;
  }

  .pt-empty {
    padding: 16px 14px;
    font-size: 12px;
    color: var(--text-muted);
    text-align: center;
  }

  .detected-section {
    border-top: 1px solid rgba(255, 255, 255, 0.05);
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

  .detected-meta span {
    display: block;
    font-size: 11px;
    color: var(--text-muted);
    margin-top: 1px;
  }

  .version-badge {
    font-family: var(--font-mono);
    font-size: 11.5px;
    padding: 3px 9px;
    border-radius: 6px;
    background: rgba(255, 255, 255, 0.06);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
    white-space: nowrap;
  }
</style>
