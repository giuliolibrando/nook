<script lang="ts">
  import { searchable } from "../../lib/searchText";
  import { tr } from "../../lib/i18n.svelte";
  import { store } from "../../lib/stores.svelte";
  import type { SaveVaultProfileInput, SecretBackendProfileDto } from "../../lib/types";
  import { modalFocus } from "../../lib/modalFocus";

  interface Props {
    profile?: SecretBackendProfileDto | null;
    onclose: () => void;
    onsaved?: () => void;
  }

  let { profile = null, onclose, onsaved }: Props = $props();

  interface ProviderOption {
    id: string;
    name: string;
    description: string;
    accent: string;
    needsUnlock: boolean;
    keywords: string;
  }

  const isMac = $derived(store.platform === "macos");

  const providers = $derived<ProviderOption[]>([
    {
      id: "bitwarden",
      name: "Vaultwarden / Bitwarden",
      description: tr("Self-hosted or cloud-based vaults via CLI (bw)"),
      accent: "#3b82f6",
      needsUnlock: true,
      keywords: "bitwarden vaultwarden bw cloud self-hosted",
    },
    {
      id: "onepassword",
      name: "1Password CLI",
      description: tr("Integrate with 1Password command-line tool (op)"),
      accent: "#38bdf8",
      needsUnlock: true,
      keywords: "1password op service account token",
    },
    {
      id: "keepassxc",
      name: "KeePassXC",
      description: tr("Local encrypted KDBX credential database"),
      accent: "#22c55e",
      needsUnlock: true,
      keywords: "keepassxc keepass kdbx local database",
    },
    {
      id: "kdbx_file",
      name: tr("KeePass (.kdbx file)"),
      description: tr("Direct KDBX file access (KeePass / GNOME Secrets)"),
      accent: "#16a34a",
      needsUnlock: true,
      keywords: "kdbx keepass file gnome secrets onekeepass",
    },
    {
      id: "passbolt",
      name: "Passbolt",
      description: tr("Team password manager via CLI"),
      accent: "#ef4444",
      needsUnlock: true,
      keywords: "passbolt team gpg cli",
    },
    {
      id: "proton_pass",
      name: "Proton Pass",
      description: tr("Cloud-based encrypted password manager (pass-cli)"),
      accent: "#a78bfa",
      needsUnlock: false,
      keywords: "proton pass cloud encrypted cli",
    },
    {
      id: "pass",
      name: tr("pass (Unix Store)"),
      description: tr("Standard GPG-encrypted Unix password store"),
      accent: "#94a3b8",
      needsUnlock: false,
      keywords: "pass unix gpg password store",
    },
    {
      id: "portable_encrypted_file",
      name: tr("Portable Encrypted File"),
      description: tr("Passphrase-protected store syncable across devices"),
      accent: "#f59e0b",
      needsUnlock: true,
      keywords: "portable encrypted file passphrase sync cloud",
    },
    {
      id: "encrypted_file",
      name: tr("Encrypted File"),
      description: tr("Local AES-256-GCM encrypted credential storage"),
      accent: "#cbd5e1",
      needsUnlock: false,
      keywords: "encrypted file local aes machine",
    },
    // Windows has no keyring that Nook can use.
    ...(store.platform === "windows" ? [] : [{
      id: isMac ? "macos_keychain" : "libsecret",
      name: isMac ? "macOS Keychain" : tr("Linux Secret Service"),
      description: isMac
        ? tr("This device's login keychain, unlocked with your session")
        : tr("GNOME Keyring / KWallet via libsecret"),
      accent: "#60a5fa",
      needsUnlock: false,
      keywords: "macos keychain libsecret keyring kwallet gnome system native",
    }]),
  ]);

  let step = $state<1 | 2 | 3>(1);
  let searchQuery = $state("");
  let selectedType = $state("bitwarden");
  let profileName = $state("");
  let bitwardenServerUrl = $state("");
  let kdbxPath = $state("");
  let passStoreDir = $state("");
  let portableFilePath = $state("");
  let unlockPassword = $state("");
  let busy = $state(false);
  let errorMsg = $state<string | null>(null);

  $effect(() => {
    if (profile) {
      selectedType = profile.backend_type;
      profileName = profile.name;
      bitwardenServerUrl = profile.bitwarden_server_url ?? "";
      kdbxPath = profile.kdbx_path ?? "";
      passStoreDir = profile.pass_store_dir ?? "";
      portableFilePath = profile.portable_file_path ?? "";
      step = 2;
    } else {
      selectedType = "bitwarden";
      profileName = "";
      bitwardenServerUrl = "";
      kdbxPath = "";
      passStoreDir = "";
      portableFilePath = "";
      step = 1;
    }
    unlockPassword = "";
    searchQuery = "";
    errorMsg = null;
  });

  const filteredProviders = $derived.by(() => {
    const q = searchable(searchQuery.trim());
    if (!q) return providers;
    return providers.filter(
      (p) =>
        searchable(p.name).includes(q) ||
        searchable(p.description).includes(q) ||
        searchable(p.keywords).includes(q),
    );
  });

  const activeProvider = $derived(
    providers.find((p) => p.id === selectedType) ?? providers[0],
  );

  const canAdvance = $derived.by(() => {
    if (step === 1) return Boolean(selectedType);
    if (step === 2) return profileName.trim().length > 0;
    return !busy && profileName.trim().length > 0;
  });

  function selectProvider(id: string): void {
    selectedType = id;
    errorMsg = null;
  }

  function providerIconClass(id: string): string {
    switch (id) {
      case "bitwarden":
        return "fa-solid fa-shield-halved";
      case "onepassword":
        return "fa-solid fa-circle-dot";
      case "keepassxc":
      case "kdbx_file":
        return "fa-solid fa-database";
      case "passbolt":
        return "fa-solid fa-diamond";
      case "proton_pass":
        return "fa-solid fa-gem";
      case "pass":
        return "fa-solid fa-terminal";
      case "encrypted_file":
      case "portable_encrypted_file":
        return "fa-solid fa-file-shield";
      default:
        return "fa-solid fa-key";
    }
  }

  function goBack(): void {
    errorMsg = null;
    if (step === 3) {
      step = 2;
    } else if (step === 2 && !profile) {
      step = 1;
    }
  }

  function goNext(): void {
    errorMsg = null;
    if (step === 1) {
      if (!profileName.trim() && activeProvider) {
        profileName = activeProvider.name;
      }
      step = 2;
      return;
    }
    if (step === 2) {
      if (!profileName.trim()) {
        errorMsg = tr("Please enter a profile name.");
        return;
      }
      step = 3;
      return;
    }
    void saveAndConnect();
  }

  async function saveAndConnect(): Promise<void> {
    if (busy || !profileName.trim()) return;
    busy = true;
    errorMsg = null;

    const existingIds = new Set(store.vaultStatus?.backend_profiles.map((p) => p.id) ?? []);
    const payload: SaveVaultProfileInput = {
      id: profile?.id ?? null,
      name: profileName.trim(),
      backend_type: selectedType,
      bitwarden_server_url:
        selectedType === "bitwarden" ? bitwardenServerUrl.trim() || null : null,
      kdbx_path:
        selectedType === "kdbx_file" || selectedType === "keepassxc"
          ? kdbxPath.trim() || null
          : null,
      pass_store_dir: selectedType === "pass" ? passStoreDir.trim() || null : null,
      portable_file_path:
        selectedType === "portable_encrypted_file" ? portableFilePath.trim() || null : null,
    };

    const ok = await store.saveVaultProfileById(payload);
    if (!ok) {
      busy = false;
      errorMsg = tr("Could not save backend profile. Check the configuration and try again.");
      return;
    }

    if (activeProvider?.needsUnlock && unlockPassword.trim().length > 0) {
      const profiles = store.vaultStatus?.backend_profiles ?? [];
      const target =
        (profile?.id ? profiles.find((p) => p.id === profile.id) : null) ??
        profiles.find((p) => !existingIds.has(p.id)) ??
        profiles.find(
          (p) => p.name === payload.name && p.backend_type === payload.backend_type,
        );
      if (target) {
        await store.unlockVaultProfileById(target.id, unlockPassword);
      }
    }

    busy = false;
    onsaved?.();
    onclose();
  }
</script>

<svelte:window
  onkeydown={(e) => {
    if (e.key === "Escape") onclose();
  }}
/>

<!-- svelte-ignore a11y_click_events_have_key_events -->
<div class="modal-backdrop" {@attach modalFocus}>
  <div
    class="wizard-modal"
    role="dialog"
    aria-modal="true"
    aria-labelledby="add-backend-title"
    tabindex="-1"
    onclick={(e) => e.stopPropagation()}
  >
    <div class="wizard-header">
      <h2 id="add-backend-title">
        {profile ? tr("Edit Secret Backend") : tr("Add Secret Backend")}
      </h2>
      <button type="button" class="close-btn" aria-label={tr("Close")} onclick={onclose}>
        <svg viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.7">
          <path d="M4 4l8 8M12 4l-8 8" stroke-linecap="round" />
        </svg>
      </button>
    </div>

    <div class="stepper" role="navigation" aria-label={tr("Setup steps")}>
      <div class={["step-item", step === 1 && "active", step > 1 && "done"]}>
        <span class="step-dot">
          {#if step > 1 || step === 1}
            <svg viewBox="0 0 12 12" width="10" height="10" fill="none" stroke="currentColor" stroke-width="1.9">
              <path d="M2.5 6.2 4.8 8.5 9.5 3.6" stroke-linecap="round" stroke-linejoin="round" />
            </svg>
          {/if}
        </span>
        <span>{tr("Step 1 of 3: Choose Provider")}</span>
      </div>
      <span class="step-arrow" aria-hidden="true">→</span>
      <div class={["step-item", step === 2 && "active", step > 2 && "done"]}>
        <span class="step-dot">{step > 2 ? "✓" : ""}</span>
        <span>{tr("Step 2: Configuration")}</span>
      </div>
      <span class="step-arrow" aria-hidden="true">→</span>
      <div class={["step-item", step === 3 && "active"]}>
        <span class="step-dot"></span>
        <span>{tr("Step 3: Save & Unlock")}</span>
      </div>
    </div>

    <div class="wizard-body">
      {#if step === 1}
        <p class="body-sub">
          {tr("Choose the service or storage provider you want to configure as a secrets backend.")}
        </p>

        <div class="provider-search">
          <svg viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.6">
            <circle cx="7.2" cy="7.2" r="4.6" />
            <path d="M10.8 10.8 14 14" stroke-linecap="round" />
          </svg>
          <input
            type="text"
            placeholder={tr("Search backend providers...")}
            bind:value={searchQuery}
          />
        </div>

        <div class="provider-grid">
          {#each filteredProviders as p (p.id)}
            <button
              type="button"
              class={["provider-card", selectedType === p.id && "selected"]}
              onclick={() => selectProvider(p.id)}
            >
              <span class="provider-icon" style="--ico-color: {p.accent}">
                <i class={providerIconClass(p.id)} aria-hidden="true"></i>
              </span>
              <span class="provider-text">
                <strong>{p.name}</strong>
                <span>{p.description}</span>
              </span>
            </button>
          {/each}
        </div>
      {:else if step === 2}
        <p class="body-sub">
          {tr("Give this profile a recognizable name and configure its connection settings.")}
        </p>

        <div class="selected-banner">
          <span class="banner-icon" style="--ico-color: {activeProvider.accent}">
            <i class={providerIconClass(activeProvider.id)} aria-hidden="true"></i>
          </span>
          <div>
            <strong>{activeProvider.name}</strong>
            <span>{activeProvider.description}</span>
          </div>
        </div>

        <label class="form-field">
          <span class="field-label">{tr("Profile name")}</span>
          <input
            type="text"
            class="field-input"
            placeholder={tr("e.g. Bitwarden Personal")}
            bind:value={profileName}
          />
        </label>

        {#if selectedType === "bitwarden"}
          <label class="form-field">
            <span class="field-label">{tr("Server URL")}</span>
            <input
              type="text"
              class="field-input"
              placeholder={tr("Leave empty for bitwarden.com or enter https://vault.example.com")}
              bind:value={bitwardenServerUrl}
            />
            <span class="field-hint">
              {tr("Self-hosted Vaultwarden or Bitwarden server endpoint. Leave blank for official cloud.")}
            </span>
          </label>
        {:else if selectedType === "kdbx_file" || selectedType === "keepassxc"}
          <label class="form-field">
            <span class="field-label">{tr("KeePass database path (.kdbx)")}</span>
            <input
              type="text"
              class="field-input"
              placeholder="~/Vault/passwords.kdbx"
              bind:value={kdbxPath}
            />
            <span class="field-hint">{tr("Absolute path to your local KDBX database file.")}</span>
          </label>
        {:else if selectedType === "pass"}
          <label class="form-field">
            <span class="field-label">{tr("Password store directory")}</span>
            <input
              type="text"
              class="field-input"
              placeholder="~/.password-store"
              bind:value={passStoreDir}
            />
            <span class="field-hint">{tr("Leave blank to use the default ~/.password-store location.")}</span>
          </label>
        {:else if selectedType === "portable_encrypted_file"}
          <label class="form-field">
            <span class="field-label">{tr("Portable vault file path (.enc)")}</span>
            <input
              type="text"
              class="field-input"
              placeholder="~/Sync/nook-vault.enc"
              bind:value={portableFilePath}
            />
            <span class="field-hint">
              {tr("Path to your encrypted vault file (e.g. inside a synced folder). Leave blank to create an isolated vault in the config directory.")}
            </span>
          </label>
        {:else if selectedType === "passbolt"}
          <div class="info-box">
            {tr("Nook uses the configuration of the Passbolt CLI. That program takes a password only on its command line, so while Nook saves one, other programs on this computer can read it.")}
          </div>
        {:else}
          <div class="info-box">
            {tr("This provider uses its standard local configuration and does not require an extra endpoint or file path.")}
          </div>
        {/if}
      {:else}
        <p class="body-sub">
          {tr("Review your profile settings and optionally unlock it for the current session.")}
        </p>

        <div class="summary-card">
          <div class="summary-row">
            <span class="summary-lbl">{tr("Provider")}</span>
            <strong>{activeProvider.name}</strong>
          </div>
          <div class="summary-row">
            <span class="summary-lbl">{tr("Profile name")}</span>
            <strong>{profileName.trim()}</strong>
          </div>
          {#if selectedType === "bitwarden"}
            <div class="summary-row">
              <span class="summary-lbl">{tr("Server URL")}</span>
              <strong class="mono">{bitwardenServerUrl.trim() || tr("bitwarden.com (default)")}</strong>
            </div>
          {:else if selectedType === "kdbx_file" || selectedType === "keepassxc"}
            <div class="summary-row">
              <span class="summary-lbl">{tr("Database file")}</span>
              <strong class="mono">{kdbxPath.trim() || tr("Not specified")}</strong>
            </div>
          {:else if selectedType === "pass"}
            <div class="summary-row">
              <span class="summary-lbl">{tr("Store directory")}</span>
              <strong class="mono">{passStoreDir.trim() || "~/.password-store"}</strong>
            </div>
          {:else if selectedType === "portable_encrypted_file"}
            <div class="summary-row">
              <span class="summary-lbl">{tr("Vault file")}</span>
              <strong class="mono">{portableFilePath.trim() || tr("Config directory (auto)")}</strong>
            </div>
          {/if}
        </div>

        {#if activeProvider.needsUnlock}
          <label class="form-field">
            <span class="field-label">
              {selectedType === "onepassword"
                ? tr("Service account token (optional)")
                : tr("Master password (optional)")}
            </span>
            <input
              type="password"
              class="field-input"
              placeholder={selectedType === "onepassword"
                ? tr("Enter token to unlock now…")
                : tr("Enter master password to unlock now…")}
              bind:value={unlockPassword}
              onkeydown={(e) => {
                if (e.key === "Enter") {
                  e.preventDefault();
                  void saveAndConnect();
                }
              }}
            />
            <span class="field-hint">
              {tr("Kept strictly in memory for this session. You can skip this and unlock later from Settings.")}
            </span>
          </label>
        {/if}
      {/if}

      {#if errorMsg}
        <div class="error-banner">{errorMsg}</div>
      {/if}
    </div>

    <div class="wizard-footer">
      <button type="button" class="btn-secondary" onclick={onclose}>{tr("Cancel")}</button>
      <div class="footer-right">
        {#if step > 1 && !(profile && step === 2)}
          <button type="button" class="btn-secondary" disabled={busy} onclick={goBack}>
            {tr("← Back")}
          </button>
        {/if}
        <button
          type="button"
          class="btn-primary"
          disabled={!canAdvance}
          onclick={goNext}
        >
          {#if busy}
            {tr("Saving…")}
          {:else if step === 3}
            {profile ? tr("Save Changes") : tr("Save Backend")}
          {:else}
            {tr("Next →")}
          {/if}
        </button>
      </div>
    </div>
  </div>
</div>

<style>
  .modal-backdrop {
    position: fixed;
    inset: 0;
    z-index: 140;
    background: rgba(0, 0, 0, 0.62);
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 20px;
  }

  .wizard-modal {
    width: 100%;
    max-width: 720px;
    border-radius: 12px;
    background: var(--bg-surface);
    border: 1px solid var(--border-strong);
    box-shadow:
      0 24px 64px rgba(0, 0, 0, 0.45),
      0 4px 16px rgba(0, 0, 0, 0.25);
    display: flex;
    flex-direction: column;
    overflow: hidden;
  }

  .wizard-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 18px 22px 14px;
    border-bottom: 1px solid var(--border-subtle);
  }

  .wizard-header h2 {
    margin: 0;
    font-size: 16px;
    font-weight: 600;
    color: var(--text-primary);
  }

  .close-btn {
    width: 28px;
    height: 28px;
    border-radius: 6px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: var(--text-muted);
  }

  .close-btn:hover {
    background: var(--bg-elevated);
    color: var(--text-primary);
  }

  .stepper {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    padding: 12px 22px;
    border-bottom: 1px solid var(--border-subtle);
    background: var(--bg-chrome);
  }

  .step-item {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    font-size: 12.5px;
    font-weight: 500;
    color: var(--text-muted);
    white-space: nowrap;
  }

  .step-item.active {
    color: var(--accent-blue);
  }

  .step-item.done {
    color: var(--text-secondary);
  }

  .step-dot {
    width: 15px;
    height: 15px;
    border-radius: 999px;
    border: 1.4px solid var(--text-muted);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    font-size: 9px;
    flex-shrink: 0;
  }

  .step-item.active .step-dot {
    border-color: var(--accent-blue);
    background: var(--accent-blue);
    color: #ffffff;
  }

  .step-item.done .step-dot {
    border-color: var(--accent-blue);
    background: color-mix(in srgb, var(--accent-blue) 18%, transparent);
    color: var(--accent-blue);
  }

  .step-arrow {
    color: var(--text-muted);
    font-size: 12px;
    opacity: 0.6;
  }

  .wizard-body {
    padding: 18px 22px 20px;
    display: flex;
    flex-direction: column;
    gap: 14px;
    max-height: 62vh;
    overflow-y: auto;
  }

  .body-sub {
    margin: 0;
    font-size: 13px;
    color: var(--text-secondary);
  }

  .provider-search {
    display: flex;
    align-items: center;
    gap: 9px;
    height: 36px;
    padding: 0 12px;
    border-radius: 7px;
    background: var(--bg-app);
    border: 1px solid var(--border-subtle);
    color: var(--text-muted);
  }

  .provider-search:focus-within {
    border-color: var(--accent-blue);
  }

  .provider-search input {
    flex: 1;
    min-width: 0;
    background: transparent;
    border: none;
    outline: none;
    color: var(--text-primary);
    font-size: 13px;
  }

  .provider-grid {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: 10px;
  }

  @media (max-width: 680px) {
    .provider-grid {
      grid-template-columns: repeat(2, minmax(0, 1fr));
    }
  }

  .provider-card {
    display: flex;
    align-items: flex-start;
    gap: 11px;
    padding: 13px;
    border-radius: 8px;
    background: var(--bg-card);
    border: 1px solid var(--border-subtle);
    text-align: left;
  }

  .provider-card:hover {
    border-color: var(--border-strong);
    background: var(--bg-hover);
  }

  .provider-card.selected {
    background: color-mix(in srgb, var(--accent-blue) 12%, var(--bg-card));
    border-color: var(--accent-blue);
    box-shadow: inset 0 0 0 1px color-mix(in srgb, var(--accent-blue) 45%, transparent);
  }

  .provider-icon {
    width: 26px;
    height: 26px;
    border-radius: 6px;
    background: var(--bg-elevated);
    color: var(--ico-color, var(--text-primary));
    display: inline-flex;
    align-items: center;
    justify-content: center;
    font-size: 14px;
    flex-shrink: 0;
    margin-top: 1px;
  }

  .provider-text {
    display: flex;
    flex-direction: column;
    gap: 3px;
    min-width: 0;
  }

  .provider-text strong {
    font-size: 12.8px;
    font-weight: 600;
    color: var(--text-primary);
    line-height: 1.25;
  }

  .provider-text span {
    font-size: 11.3px;
    color: var(--text-muted);
    line-height: 1.35;
  }

  .selected-banner {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 12px 14px;
    border-radius: 8px;
    background: var(--bg-card);
    border: 1px solid var(--border-subtle);
  }

  .banner-icon {
    width: 34px;
    height: 34px;
    border-radius: 8px;
    background: var(--bg-elevated);
    color: var(--ico-color);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    font-size: 16px;
    flex-shrink: 0;
  }

  .selected-banner strong {
    display: block;
    font-size: 13.5px;
    color: var(--text-primary);
  }

  .selected-banner span {
    display: block;
    font-size: 12px;
    color: var(--text-muted);
    margin-top: 1px;
  }

  .form-field {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .field-label {
    font-size: 12px;
    font-weight: 600;
    color: var(--text-secondary);
  }

  .field-input {
    height: 36px;
    padding: 0 11px;
    border-radius: 7px;
    background: var(--bg-app);
    border: 1px solid var(--border-strong);
    color: var(--text-primary);
    font-size: 13px;
    outline: none;
  }

  .field-input:focus {
    border-color: var(--accent-blue);
  }

  .field-hint {
    font-size: 11.5px;
    color: var(--text-muted);
  }

  .info-box {
    padding: 12px 14px;
    border-radius: 8px;
    background: var(--bg-app);
    border: 1px solid var(--border-subtle);
    font-size: 12.5px;
    color: var(--text-secondary);
  }

  .summary-card {
    border-radius: 8px;
    background: var(--bg-card);
    border: 1px solid var(--border-subtle);
    overflow: hidden;
  }

  .summary-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 11px 14px;
    border-top: 1px solid var(--border-subtle);
    font-size: 12.8px;
  }

  .summary-row:first-child {
    border-top: none;
  }

  .summary-lbl {
    color: var(--text-muted);
  }

  .summary-row strong {
    color: var(--text-primary);
    font-weight: 500;
  }

  .summary-row .mono {
    font-family: var(--font-mono);
    font-size: 12px;
  }

  .error-banner {
    padding: 10px 12px;
    border-radius: 7px;
    background: color-mix(in srgb, var(--status-red) 14%, transparent);
    border: 1px solid color-mix(in srgb, var(--status-red) 40%, transparent);
    color: var(--status-red);
    font-size: 12.5px;
  }

  .wizard-footer {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 14px 22px;
    border-top: 1px solid var(--border-subtle);
    background: var(--bg-chrome);
  }

  .footer-right {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .btn-secondary {
    height: 32px;
    padding: 0 14px;
    border-radius: 6px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-strong);
    color: var(--text-primary);
    font-size: 12.5px;
    font-weight: 500;
  }

  .btn-secondary:hover:not(:disabled) {
    background: var(--bg-active-row);
  }

  .btn-secondary:disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }

  .btn-primary {
    height: 32px;
    padding: 0 16px;
    border-radius: 6px;
    background: var(--accent-blue);
    color: #ffffff;
    font-size: 12.5px;
    font-weight: 600;
  }

  .btn-primary:hover:not(:disabled) {
    background: var(--accent-blue-hover);
  }

  .btn-primary:disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }
</style>
