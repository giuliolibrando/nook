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
    SettingsDto,
    SshAgentInfoDto,
  } from "../../lib/types";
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
  let showBackendsList = $state(false);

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
    if (!vs) return false;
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

  const backendSubtext = $derived.by(() => {
    switch (vaultDraft.preferred_backend) {
      case "macos_keychain":
        return "This device's login keychain, unlocked with your session";
      case "libsecret":
        return "Linux Secret Service (GNOME Keyring / KWallet)";
      case "encrypted_file":
        return "Local AES-256-GCM encrypted file derived from machine key";
      case "portable_encrypted_file":
        return "Passphrase-protected encrypted store portable across devices";
      case "kdbx_file":
      case "keepassxc":
        return "KeePass KDBX database backed by keepassxc-cli";
      case "bitwarden":
        return "Bitwarden / Vaultwarden CLI integration (bw)";
      case "onepassword":
        return "1Password CLI service account integration (op)";
      case "pass":
        return "Standard Unix Password Store (GPG-encrypted files)";
      case "passbolt":
        return "Passbolt CLI team vault";
      case "proton_pass":
        return "Proton Pass CLI vault";
      default:
        return "Primary credential store for SSH, RDP, and VNC";
    }
  });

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

  <div class="s-row">
    <div class="s-meta">
      <strong>Backend</strong>
      <span>{backendSubtext}</span>
    </div>
    <select
      class="s-select"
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
  </div>

  <div class="s-row">
    <div class="s-meta">
      <strong>Status</strong>
    </div>
    <span class={["status-pill", selectedBackendUnlocked && "ready"]}>
      {selectedBackendUnlocked ? "Ready" : "Locked"}
    </span>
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
      <strong>Backends…</strong>
      <span>
        {store.vaultStatus
          ? `${store.vaultStatus.detected_managers.filter((m) => m.installed).length} detected on this system`
          : "Inspect detected password managers"}
      </span>
    </div>
    <button
      type="button"
      class="s-btn-subtle"
      onclick={() => (showBackendsList = !showBackendsList)}
    >
      {showBackendsList ? "Hide" : "View… →"}
    </button>
  </div>

  {#if showBackendsList && store.vaultStatus}
    <div class="sub-list">
      {#each store.vaultStatus.detected_managers as mgr (mgr.id)}
        <div class="sub-item">
          <div>
            <strong>{mgr.name}</strong>
            {#if mgr.status_message}
              <span>{mgr.status_message}</span>
            {/if}
          </div>
          <span class={["status-pill", mgr.installed && "ready"]}>
            {mgr.installed ? (mgr.version ?? "Available") : "Not found"}
          </span>
        </div>
      {/each}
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

<style>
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

  .sub-list {
    border-top: 1px solid var(--border-subtle);
    padding: 4px 16px 10px;
    background: var(--bg-app);
  }

  .sub-item {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 8px 0;
    border-top: 1px solid rgba(255, 255, 255, 0.04);
  }

  .sub-item:first-child {
    border-top: none;
  }

  .sub-item strong {
    display: block;
    font-size: 12.5px;
    color: var(--text-primary);
  }

  .sub-item span {
    display: block;
    font-size: 11px;
    color: var(--text-muted);
  }
</style>
