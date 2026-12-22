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

  interface BackendCardMeta {
    id: string;
    name: string;
    description: string;
    accent: string;
    iconClass: string;
    systemNative?: boolean;
    detectorIds: string[];
    alwaysLocal?: boolean;
  }

  let { draft = $bindable(), oncommit }: Props = $props();

  const isMac = $derived(store.platform === "macos");

  const backendCards = $derived<BackendCardMeta[]>([
    {
      id: isMac ? "macos_keychain" : "libsecret",
      name: isMac ? "macOS Keychain" : "Secret Service",
      description: isMac
        ? "This device's login keychain, unlocked with your session"
        : "GNOME Keyring / KWallet unlocked with your login session",
      accent: "#94a3b8",
      iconClass: "fa-solid fa-key",
      systemNative: true,
      detectorIds: ["libsecret"],
      alwaysLocal: true,
    },
    {
      id: "bitwarden",
      name: "Vaultwarden / Bitwarden",
      description: "Self-hosted or cloud-based vaults via API/CLI",
      accent: "#f8fafc",
      iconClass: "fa-solid fa-shield-halved",
      detectorIds: ["bitwarden"],
    },
    {
      id: "keepassxc",
      name: "KeePassXC",
      description: "Local encrypted KDBX credential database",
      accent: "#4ade80",
      iconClass: "fa-solid fa-database",
      detectorIds: ["keepassxc", "keepass"],
    },
    {
      id: "onepassword",
      name: "1Password CLI",
      description: "Integrate with 1Password command-line tool",
      accent: "#38bdf8",
      iconClass: "fa-solid fa-circle-dot",
      detectorIds: ["onepassword"],
    },
    {
      id: "proton_pass",
      name: "Proton Pass",
      description: "Cloud-based encrypted password and identity manager",
      accent: "#c084fc",
      iconClass: "fa-solid fa-gem",
      detectorIds: ["proton_pass"],
    },
    {
      id: "passbolt",
      name: "Passbolt",
      description: "Team password manager via API/CLI",
      accent: "#ef4444",
      iconClass: "fa-solid fa-diamond",
      detectorIds: ["passbolt"],
    },
    {
      id: "pass",
      name: "pass (Unix Store)",
      description: "Standard GPG-encrypted Unix password store",
      accent: "#cbd5e1",
      iconClass: "fa-solid fa-terminal",
      detectorIds: ["pass"],
    },
    {
      id: "encrypted_file",
      name: "Encrypted File",
      description: "Local encrypted file-based credential storage",
      accent: "#e2e8f0",
      iconClass: "fa-solid fa-file-shield",
      detectorIds: [],
      alwaysLocal: true,
    },
  ]);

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

  const activeCardMeta = $derived.by(() => {
    const target =
      vaultDraft.preferred_backend === "kdbx_file"
        ? "keepassxc"
        : vaultDraft.preferred_backend;
    return backendCards.find((c) => c.id === target) ?? backendCards[0];
  });

  const installedManagersCount = $derived(
    store.vaultStatus?.detected_managers.filter((m) => m.installed).length ?? 0,
  );

  function isCardSelected(cardId: string): boolean {
    if (cardId === "keepassxc") {
      return (
        vaultDraft.preferred_backend === "keepassxc" ||
        vaultDraft.preferred_backend === "kdbx_file"
      );
    }
    return vaultDraft.preferred_backend === cardId;
  }

  function profileCountForCard(cardId: string): number {
    const profiles = store.vaultStatus?.backend_profiles ?? [];
    if (cardId === "keepassxc") {
      return profiles.filter(
        (p) => p.backend_type === "keepassxc" || p.backend_type === "kdbx_file",
      ).length;
    }
    return profiles.filter((p) => p.backend_type === cardId).length;
  }

  function isManagerInstalled(card: BackendCardMeta): boolean {
    if (card.alwaysLocal) return true;
    const detected = store.vaultStatus?.detected_managers ?? [];
    if (card.detectorIds.length === 0) return false;
    return detected.some((m) => card.detectorIds.includes(m.id) && m.installed);
  }

  function hasDetectorEntry(card: BackendCardMeta): boolean {
    const detected = store.vaultStatus?.detected_managers ?? [];
    return detected.some((m) => card.detectorIds.includes(m.id));
  }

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

  async function selectPrimaryBackend(backendId: string): Promise<void> {
    vaultDraft.preferred_backend = backendId;
    await saveVault();
  }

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
    <div class="primary-head">
      <strong>Primary Backend</strong>
      <span>Choose the default secure storage for your secrets, SSH keys, and credentials</span>
    </div>

    <div class="backend-grid" role="radiogroup" aria-label="Primary secret backend">
      {#each backendCards as card (card.id)}
        <button
          type="button"
          role="radio"
          aria-checked={isCardSelected(card.id)}
          class={["backend-card", isCardSelected(card.id) && "selected"]}
          onclick={() => void selectPrimaryBackend(card.id)}
        >
          <div class="card-top">
            <span class="card-ico" style="--ico-color: {card.accent}">
              <i class={card.iconClass} aria-hidden="true"></i>
            </span>
            <div class="card-badges">
              {#if card.systemNative}
                <span class="pill-blue">System Native</span>
              {/if}
              {#if profileCountForCard(card.id) > 0}
                <span class="pill-neutral">
                  {profileCountForCard(card.id)}
                  {profileCountForCard(card.id) === 1 ? "Profile" : "Profiles"} Configured
                </span>
              {:else if isCardSelected(card.id)}
                <span class={["pill-status", selectedBackendUnlocked && "ready"]}>
                  {selectedBackendUnlocked ? "Ready" : "Locked"}
                </span>
              {:else if card.alwaysLocal && !card.systemNative}
                <span class="pill-neutral">Local</span>
              {:else if hasDetectorEntry(card)}
                <span class={["pill-status", isManagerInstalled(card) && "ready"]}>
                  {isManagerInstalled(card) ? "Installed" : "Not found"}
                </span>
              {:else}
                <span class="pill-neutral">Not found</span>
              {/if}
            </div>
          </div>

          <div class="card-body">
            <strong>{card.name}</strong>
            <span>{card.description}</span>
          </div>
        </button>
      {/each}
    </div>
  </div>

  <div class="s-row status-inline-row">
    <div class="status-inline">
      <strong>Status:</strong>
      <span class={["status-text", selectedBackendUnlocked && "ready"]}>
        {selectedBackendUnlocked ? "Ready" : "Locked"}
      </span>
      <span class="status-detail">
        ({selectedBackendUnlocked
          ? `Connected to ${activeCardMeta.name}`
          : `${activeCardMeta.name} needs unlock`})
      </span>
    </div>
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
          ? `${store.vaultStatus.backend_profiles.length} configured · ${installedManagersCount} system managers detected`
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
    <div class="profiles-section">
      <div class="sub-section-head">Configured Backend Profiles</div>

      {#if store.vaultStatus.backend_profiles.length === 0}
        <div class="sub-empty">
          No named backend profiles yet. Click <strong>+ Add Backend</strong> to configure one.
        </div>
      {:else}
        {#each store.vaultStatus.backend_profiles as prof (prof.id)}
          <div class="profile-item">
            <div class="profile-top">
              <div class="profile-meta">
                <strong>{prof.name}</strong>
                <span>
                  {prof.backend_label}
                  {#if prof.bitwarden_server_url}
                    · {prof.bitwarden_server_url}
                  {:else if prof.kdbx_path}
                    · {prof.kdbx_path}
                  {:else if prof.pass_store_dir}
                    · {prof.pass_store_dir}
                  {/if}
                </span>
              </div>
              <div class="inline-controls">
                <span class={["status-pill", prof.unlocked && "ready"]}>
                  {prof.unlocked ? "Ready" : "Locked"}
                </span>
                <button
                  type="button"
                  class="s-btn-subtle"
                  onclick={() => openEditProfileWizard(prof)}
                >
                  Edit
                </button>
                <button
                  type="button"
                  class="s-btn-subtle"
                  disabled={profileBusy}
                  onclick={() => void store.removeVaultProfile(prof.id, prof.name)}
                >
                  Delete
                </button>
              </div>
            </div>

            {#if profileNeedsUnlock(prof.backend_type) && !prof.unlocked}
              <div class="profile-unlock-row">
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
            {:else if profileNeedsUnlock(prof.backend_type) && prof.unlocked}
              <div class="profile-unlock-row">
                <button
                  type="button"
                  class="s-btn-subtle"
                  disabled={profileBusy}
                  onclick={() => void store.lockVaultProfileById(prof.id)}
                >
                  Lock Session
                </button>
              </div>
            {/if}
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
    gap: 12px;
  }

  .primary-head strong {
    display: block;
    font-size: 13px;
    font-weight: 600;
    color: var(--text-primary);
  }

  .primary-head span {
    display: block;
    font-size: 11.5px;
    color: var(--text-muted);
    margin-top: 2px;
  }

  .backend-grid {
    display: grid;
    grid-template-columns: repeat(4, minmax(0, 1fr));
    gap: 10px;
  }

  @media (max-width: 980px) {
    .backend-grid {
      grid-template-columns: repeat(2, minmax(0, 1fr));
    }
  }

  .backend-card {
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 12px;
    border-radius: 9px;
    background: #17181c;
    border: 1px solid var(--border-subtle);
    text-align: left;
    min-height: 118px;
  }

  .backend-card:hover {
    background: #1c1e24;
    border-color: var(--border-strong);
  }

  .backend-card.selected {
    background: rgba(47, 109, 246, 0.14);
    border-color: var(--accent-blue);
    box-shadow: inset 0 0 0 1px rgba(47, 109, 246, 0.45);
  }

  .card-top {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 8px;
  }

  .card-ico {
    width: 28px;
    height: 28px;
    border-radius: 7px;
    background: rgba(255, 255, 255, 0.05);
    color: var(--ico-color, var(--text-primary));
    display: inline-flex;
    align-items: center;
    justify-content: center;
    font-size: 14px;
    flex-shrink: 0;
  }

  .card-badges {
    display: flex;
    flex-direction: column;
    align-items: flex-end;
    gap: 4px;
  }

  .pill-blue,
  .pill-neutral,
  .pill-status {
    font-size: 10.5px;
    font-weight: 600;
    line-height: 1;
    padding: 4px 8px;
    border-radius: 999px;
    white-space: nowrap;
  }

  .pill-blue {
    background: #2f6df6;
    color: #ffffff;
  }

  .pill-neutral {
    background: rgba(255, 255, 255, 0.08);
    color: var(--text-secondary);
  }

  .pill-status {
    background: rgba(255, 255, 255, 0.07);
    color: var(--text-muted);
  }

  .pill-status.ready {
    background: rgba(34, 197, 94, 0.2);
    color: #4ade80;
  }

  .card-body {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .card-body strong {
    font-size: 12.6px;
    font-weight: 600;
    color: var(--text-primary);
    line-height: 1.25;
  }

  .card-body span {
    font-size: 11px;
    color: var(--text-muted);
    line-height: 1.35;
  }

  .status-inline-row {
    padding-top: 10px;
    padding-bottom: 10px;
  }

  .status-inline {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: 12.5px;
  }

  .status-inline strong {
    color: var(--text-primary);
    font-weight: 600;
  }

  .status-text {
    color: var(--text-muted);
    font-weight: 600;
  }

  .status-text.ready {
    color: #4ade80;
  }

  .status-detail {
    color: var(--text-muted);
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

  .profiles-section {
    border-top: 1px solid rgba(255, 255, 255, 0.05);
    padding: 12px 16px 14px;
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .sub-section-head {
    font-size: 10.5px;
    font-weight: 700;
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--text-muted);
    margin-bottom: 4px;
  }

  .sub-empty {
    font-size: 12px;
    color: var(--text-muted);
    padding: 8px 0 2px;
  }

  .profile-item {
    padding: 10px 0;
    border-top: 1px solid rgba(255, 255, 255, 0.05);
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .profile-item:first-of-type {
    border-top: none;
  }

  .profile-top {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
  }

  .profile-meta strong {
    display: block;
    font-size: 13px;
    font-weight: 600;
    color: var(--text-primary);
  }

  .profile-meta span {
    display: block;
    font-size: 11.5px;
    color: var(--text-muted);
    margin-top: 2px;
  }

  .profile-unlock-row {
    display: flex;
    align-items: center;
    gap: 8px;
  }
</style>
