<script lang="ts">
  import {
    checkConnectionSecret,
    createEmptyCluster,
    createEmptyConnectionDetail,
    getCluster,
    getConnectionDetail,
    revealConnectionSecret,
    testHostPort,
  } from "../lib/api";
  import { store } from "../lib/stores.svelte";
  import { resolveFaClass } from "../lib/iconCatalog";
  import type { ClusterDto, ClusterProbeDto, ConnectionDetailDto } from "../lib/types";
  import ConnAdvancedSection, { EMPTY_RULE, withRule } from "./connection/ConnAdvancedSection.svelte";
  import ConnAutomationSection from "./connection/ConnAutomationSection.svelte";
  import ClusterSection from "./connection/ClusterSection.svelte";
  import IconPicker from "./connection/IconPicker.svelte";
  import NumberStepper from "./settings/NumberStepper.svelte";
  import ToggleSwitch from "./settings/ToggleSwitch.svelte";

  type SectionId = "basic" | "protocol" | "variables" | "logging" | "automation" | "advanced";

  const PROTOCOLS = [
    { id: "ssh", label: "SSH", port: 22, hint: "SSH, Well-Known" },
    { id: "sftp", label: "SFTP", port: 22, hint: "SFTP over SSH" },
    { id: "mosh", label: "MOSH", port: 22, hint: "MOSH handshake" },
    { id: "rdp", label: "RDP", port: 3389, hint: "RDP, Well-Known" },
    { id: "vnc", label: "VNC", port: 5900, hint: "RFB / VNC" },
    { id: "telnet", label: "Telnet", port: 23, hint: "Telnet, Unencrypted" },
    { id: "winrm", label: "WinRM", port: 5985, hint: "WinRM HTTP" },
    { id: "serial", label: "Serial", port: 0, hint: "Console Port" },
    { id: "custom", label: "Custom Command", port: 22, hint: "CLI Tool" },
    { id: "kubernetes", label: "Kubernetes", port: 6443, hint: "Kube API" },
    { id: "zerotrust", label: "Zero Trust", port: 443, hint: "Cloud Access" },
    { id: "web", label: "Web", port: 443, hint: "HTTPS" },
  ] as const;

  /** Windows keyboard layout ids. */
  const RDP_KEYBOARDS = [
    [0x0409, "English (US)"],
    [0x0809, "English (UK)"],
    [0x0406, "Danish"],
    [0x0413, "Dutch"],
    [0x080c, "French (Belgium)"],
    [0x0c0c, "French (Canada)"],
    [0x040c, "French (France)"],
    [0x0407, "German (Germany)"],
    [0x0807, "German (Switzerland)"],
    [0x0410, "Italian"],
    [0x0411, "Japanese"],
    [0x0414, "Norwegian"],
    [0x0415, "Polish"],
    [0x0416, "Portuguese (Brazil)"],
    [0x0816, "Portuguese (Portugal)"],
    [0x0419, "Russian"],
    [0x040a, "Spanish"],
    [0x041d, "Swedish"],
    [0x041f, "Turkish"],
    [0x0422, "Ukrainian"],
  ] as const;

  let activeSection = $state<SectionId>("basic");
  let draft = $state<ConnectionDetailDto>(createEmptyConnectionDetail());
  let tagInput = $state("");
  let vaultPassword = $state("");
  let vaultPasswordDirty = $state(false);
  let showVaultPassword = $state(false);
  let hasStoredSecret = $state(false);
  /** "Clear" was pressed: the stored password goes when the form is saved. */
  let clearStoredOnSave = $state(false);
  let vaultNeedsUnlock = $state(false);
  let secretBackendId = $state("");
  let secretBackendLabel = $state("");
  let secretProfileId = $state<string | null>(null);
  let secretAccountHint = $state<string | null>(null);
  let initialSecretBackend = $state<string | null>(null);
  let secretBackendDirty = $state(false);
  let revealingSecret = $state(false);
  let unlockPromptOpen = $state(false);
  let unlockMasterSecret = $state("");
  let unlockError = $state<string | null>(null);
  let loadingDetail = $state(false);
  let busy = $state(false);
  let showIconPicker = $state(false);
  let nameInputEl = $state<HTMLInputElement | null>(null);

  $effect(() => {
    if (store.connectionModalOpen && !loadingDetail && activeSection === "basic") {
      requestAnimationFrame(() => nameInputEl?.focus());
    }
  });

  // Test Connection state
  let testing = $state(false);
  let testResult = $state<{ ok: boolean; status: string; detail: string } | null>(null);

  // Inline Variable / Property editors
  let addingVar = $state(false);
  let newVarName = $state("");
  let newVarVal = $state("");
  let newVarSecret = $state(false);

  let addingProp = $state(false);
  let newPropName = $state("");
  let newPropVal = $state("");
  let newPropType = $state<"text" | "url" | "protected">("text");

  // A Kubernetes cluster: a wizard of two steps in the Basic section. The other sections are the
  // settings of the sessions in its pods.
  let cluster = $state<ClusterDto | null>(null);
  let step = $state<1 | 2>(1);
  let clusterPassword = $state("");
  let clusterProbe = $state<ClusterProbeDto | null>(null);
  let probeCount = 0;

  const formTitle = $derived(
    cluster
      ? `${cluster.id ? "Edit Cluster" : "New Connection"} — Step ${step} of 2`
      : store.editingConnection?.id
        ? "Edit Connection"
        : store.editingConnection
          ? "Duplicate Connection"
          : "New Connection",
  );

  let pendingRule = $state({ ...EMPTY_RULE });

  const currentProtoInfo = $derived(
    PROTOCOLS.find((p) => p.id === draft.protocol.toLowerCase()) ?? PROTOCOLS[0],
  );
  const isSerial = $derived(draft.protocol.toLowerCase() === "serial");
  const HOST_FIELDS: Record<string, [label: string, placeholder: string]> = {
    serial: ["Device", "/dev/ttyUSB0 or COM3"],
    kubernetes: ["Pod", "pod name"],
    custom: ["Command", "command to run"],
    zerotrust: ["Command or target", "command to run"],
    web: ["Host", "https://host.local"],
  };
  const hostField = $derived(HOST_FIELDS[draft.protocol.toLowerCase()] ?? ["Host", "hostname or IP"]);
  // A Kubernetes connection that starts a temporary pod has none to name.
  const hostMissing = $derived(
    cluster
      ? cluster.remote && !cluster.host.trim()
      : draft.protocol !== "kubernetes" && !draft.host.trim(),
  );
  const isSshLike = $derived(["ssh", "sftp"].includes(draft.protocol.toLowerCase()));
  const jumpHostCandidates = $derived(
    store.connections.filter(
      (c) => c.protocol.toLowerCase() === "ssh" && c.id !== draft.id,
    ),
  );

  const nativeKeyringLabel = $derived(
    store.platform === "macos"
      ? "macOS Keychain"
      : store.platform === "windows"
        ? "Encrypted File (Local)"
        : "System Keyring (libsecret)",
  );
  const nativeKeyringType = $derived(
    store.platform === "macos"
      ? "macos_keychain"
      : store.platform === "windows"
        ? "encrypted_file"
        : "libsecret",
  );
  const backendProfiles = $derived(store.vaultStatus?.backend_profiles ?? []);

  interface VaultBackendOption {
    value: string;
    spec: string;
    backendType: string;
    label: string;
    displayLabel: string;
  }

  const vaultBackendOptions = $derived.by((): VaultBackendOption[] => {
    const opts: VaultBackendOption[] = [];
    const seenValues = new Set<string>();
    const coveredTypes = new Set<string>();

    const pushOpt = (opt: VaultBackendOption) => {
      if (seenValues.has(opt.value)) return;
      seenValues.add(opt.value);
      coveredTypes.add(opt.backendType);
      opts.push(opt);
    };

    // 1. Native system keyring is ALWAYS available (macOS Keychain / libsecret)
    const existingNative = backendProfiles.find((p) => p.backend_type === nativeKeyringType);
    if (existingNative) {
      const displayLabel =
        existingNative.name === existingNative.backend_label
          ? existingNative.name
          : `${existingNative.backend_label} · ${existingNative.name}`;
      pushOpt({
        value: `vault:${existingNative.id}`,
        spec: existingNative.id,
        backendType: existingNative.backend_type,
        label: `Vault (${displayLabel})`,
        displayLabel,
      });
    } else {
      pushOpt({
        value: "vault:__system_keyring__",
        spec: "__system_keyring__",
        backendType: nativeKeyringType,
        label: `Vault (${nativeKeyringLabel})`,
        displayLabel: nativeKeyringLabel,
      });
    }

    // 2. Every named profile configured in Settings / config.toml (Bitwarden, KeePass, etc.)
    for (const prof of backendProfiles) {
      const displayLabel =
        prof.name === prof.backend_label
          ? prof.name
          : `${prof.backend_label} · ${prof.name}`;
      pushOpt({
        value: `vault:${prof.id}`,
        spec: prof.id,
        backendType: prof.backend_type,
        label: `Vault (${displayLabel})`,
        displayLabel,
      });
    }

    // 3. Globally configured backends not already represented by a named profile
    const vs = store.vaultStatus;
    if (vs) {
      if (vs.preferred_backend && !coveredTypes.has(vs.preferred_backend)) {
        const lbl = vs.preferred_backend_label || vs.preferred_backend;
        pushOpt({
          value: `vault:__backend__:${vs.preferred_backend}`,
          spec: `__backend__:${vs.preferred_backend}`,
          backendType: vs.preferred_backend,
          label: `Vault (${lbl})`,
          displayLabel: lbl,
        });
      }
      if ((vs.bitwarden_server_url || vs.bitwarden_unlocked) && !coveredTypes.has("bitwarden")) {
        pushOpt({
          value: "vault:__backend__:bitwarden",
          spec: "__backend__:bitwarden",
          backendType: "bitwarden",
          label: "Vault (Bitwarden)",
          displayLabel: "Bitwarden",
        });
      }
      if (
        vs.kdbx_enabled &&
        vs.kdbx_path &&
        !coveredTypes.has("kdbx_file") &&
        !coveredTypes.has("keepassxc")
      ) {
        pushOpt({
          value: "vault:__backend__:kdbx_file",
          spec: "__backend__:kdbx_file",
          backendType: "kdbx_file",
          label: "Vault (KeePass KDBX)",
          displayLabel: "KeePass KDBX",
        });
      }
      if (vs.pass_store_dir && !coveredTypes.has("pass")) {
        pushOpt({
          value: "vault:__backend__:pass",
          spec: "__backend__:pass",
          backendType: "pass",
          label: "Vault (pass)",
          displayLabel: "pass",
        });
      }
      if (vs.onepassword_unlocked && !coveredTypes.has("onepassword")) {
        pushOpt({
          value: "vault:__backend__:onepassword",
          spec: "__backend__:onepassword",
          backendType: "onepassword",
          label: "Vault (1Password)",
          displayLabel: "1Password",
        });
      }
      if (vs.passbolt_unlocked && !coveredTypes.has("passbolt")) {
        pushOpt({
          value: "vault:__backend__:passbolt",
          spec: "__backend__:passbolt",
          backendType: "passbolt",
          label: "Vault (Passbolt)",
          displayLabel: "Passbolt",
        });
      }
      if (vs.portable_unlocked && !coveredTypes.has("portable_encrypted_file")) {
        pushOpt({
          value: "vault:__backend__:portable_encrypted_file",
          spec: "__backend__:portable_encrypted_file",
          backendType: "portable_encrypted_file",
          label: "Vault (Portable Encrypted File)",
          displayLabel: "Portable Encrypted File",
        });
      }
    }

    // 4. Fallback for the currently resolved connection backend (e.g. while vaultStatus loads)
    if (secretProfileId && !seenValues.has(`vault:${secretProfileId}`) && secretBackendLabel) {
      pushOpt({
        value: `vault:${secretProfileId}`,
        spec: secretProfileId,
        backendType: secretBackendId || "vault",
        label: `Vault (${secretBackendLabel})`,
        displayLabel: secretBackendLabel,
      });
    } else if (secretBackendId && !coveredTypes.has(secretBackendId) && secretBackendLabel) {
      pushOpt({
        value: `vault:__backend__:${secretBackendId}`,
        spec: `__backend__:${secretBackendId}`,
        backendType: secretBackendId,
        label: `Vault (${secretBackendLabel})`,
        displayLabel: secretBackendLabel,
      });
    }

    return opts;
  });

  const passwordSourceSelectValue = $derived.by(() => {
    const src = draft.password_source || "prompt";
    if (src !== "vault") return src;

    if (draft.secret_backend && !draft.secret_backend_off) {
      const exact = `vault:${draft.secret_backend}`;
      if (vaultBackendOptions.some((o) => o.value === exact)) return exact;
    }

    if (secretProfileId) {
      const inheritedProf = `vault:${secretProfileId}`;
      if (vaultBackendOptions.some((o) => o.value === inheritedProf)) return inheritedProf;
    }

    if (secretBackendId) {
      const byType = vaultBackendOptions.find((o) => o.backendType === secretBackendId);
      if (byType) return byType.value;
    }

    const pref = store.vaultStatus?.preferred_backend;
    if (pref) {
      const byPref = vaultBackendOptions.find((o) => o.backendType === pref);
      if (byPref) return byPref.value;
    }

    return vaultBackendOptions[0]?.value ?? "vault:__system_keyring__";
  });

  const selectedBackendDisplayLabel = $derived.by(() => {
    const matched = vaultBackendOptions.find((o) => o.value === passwordSourceSelectValue);
    return matched?.displayLabel ?? secretBackendLabel ?? nativeKeyringLabel;
  });

  const secretBackendChanged = $derived(
    secretBackendDirty &&
      (draft.secret_backend ?? null) !== (initialSecretBackend ?? null) &&
      (draft.secret_backend ?? null) !== (secretProfileId ?? null),
  );

  function onPasswordSourceChange(raw: string): void {
    unlockPromptOpen = false;
    unlockError = null;
    showVaultPassword = false;
    if (raw.startsWith("vault:")) {
      const spec = raw.slice("vault:".length);
      draft.password_source = "vault";
      draft.secret_backend = spec || null;
      draft.secret_backend_off = false;
      secretBackendDirty = true;
      if (spec !== (initialSecretBackend ?? "") && spec !== (secretProfileId ?? "")) {
        vaultNeedsUnlock = false;
        if (!vaultPasswordDirty) {
          vaultPassword = "";
          hasStoredSecret = false;
        }
      }
    } else {
      draft.password_source = raw;
      // The field is gone, and with it what was typed or revealed in it.
      vaultPassword = "";
      vaultPasswordDirty = false;
      if (raw === "inherit") {
        draft.secret_backend = null;
        draft.secret_backend_off = false;
        secretBackendDirty = false;
      }
    }
  }

  const iconPreview = $derived.by(() => {
    const raw = draft.icon?.trim() ?? "";
    if (!raw) return null;
    if (/[^\x20-\x7E]/.test(raw)) return { emoji: raw };
    const faClass = resolveFaClass(raw);
    if (faClass) return { faClass };
    return null;
  });

  function commitTagInput(): void {
    const parts = tagInput
      .split(",")
      .map((t) => t.trim())
      .filter(Boolean);
    if (parts.length > 0) {
      const merged = [...draft.tags];
      for (const p of parts) {
        if (!merged.includes(p)) merged.push(p);
      }
      draft = { ...draft, tags: merged };
    }
    tagInput = "";
  }

  function removeTag(tag: string): void {
    draft = { ...draft, tags: draft.tags.filter((t) => t !== tag) };
  }

  function handleTagKeydown(e: KeyboardEvent): void {
    if (e.key === "Enter" || e.key === ",") {
      e.preventDefault();
      commitTagInput();
    } else if (e.key === "Backspace" && !tagInput && draft.tags.length > 0) {
      draft = { ...draft, tags: draft.tags.slice(0, -1) };
    }
  }

  $effect(() => {
    if (store.connectionModalOpen && !store.vaultStatus) {
      void store.loadVaultStatus();
    }
  });

  $effect(() => {
    if (!store.connectionModalOpen) return;
    activeSection = "basic";
    tagInput = "";
    vaultPassword = "";
    vaultPasswordDirty = false;
    showVaultPassword = false;
    hasStoredSecret = false;
    clearStoredOnSave = false;
    vaultNeedsUnlock = false;
    secretBackendId = "";
    secretBackendLabel = "";
    secretProfileId = null;
    secretAccountHint = null;
    initialSecretBackend = null;
    secretBackendDirty = false;
    revealingSecret = false;
    unlockPromptOpen = false;
    unlockMasterSecret = "";
    unlockError = null;
    testResult = null;
    showIconPicker = false;
    addingVar = false;
    newVarName = "";
    newVarVal = "";
    newVarSecret = false;
    addingProp = false;
    newPropName = "";
    newPropVal = "";
    newPropType = "text";
    pendingRule = { ...EMPTY_RULE };
    cluster = null;
    step = 1;
    clusterPassword = "";
    clusterProbe = null;
    probeCount += 1;
    testing = false;

    const editing = store.editingConnection;
    const clusterId = store.editingClusterId;
    if (clusterId) {
      loadingDetail = true;
      cluster = { ...createEmptyCluster(), id: clusterId };
      draft = createEmptyConnectionDetail("kubernetes", 0);
      void getCluster(clusterId)
        .then((loaded) => {
          if (store.editingClusterId !== clusterId) return;
          cluster = loaded;
          draft = {
            ...loaded.session,
            id: null,
            name: loaded.name,
            icon: loaded.icon,
            group_id: loaded.parent_id,
          };
        })
        .catch((err: unknown) => {
          if (store.editingClusterId !== clusterId) return;
          store.showToast(err instanceof Error ? err.message : String(err), "error");
          close();
        })
        .finally(() => {
          loadingDetail = false;
        });
    } else if (editing && editing.id) {
      loadingDetail = true;
      void getConnectionDetail(editing.id)
        .then((detail) => {
          draft = detail;
          initialSecretBackend =
            detail.secret_backend && !detail.secret_backend_off ? detail.secret_backend : null;
        })
        .catch((err: unknown) => {
          // Saving a partly filled form would erase the settings it could not load.
          store.showToast(
            `Could not open "${editing.name}": ${err instanceof Error ? err.message : String(err)}`,
            "error",
          );
          close();
        })
        .finally(() => {
          loadingDetail = false;
        });

      void checkConnectionSecret(editing.id)
        .then((info) => {
          hasStoredSecret = info.has_password;
          vaultNeedsUnlock = info.needs_unlock;
          secretBackendId = info.backend_id;
          secretBackendLabel = info.backend_label;
          secretProfileId = info.profile_id ?? null;
          secretAccountHint = info.account_hint ?? null;
        })
        .catch(() => {});
    } else if (editing) {
      // Duplicate via Wizard: it cannot be saved before the settings of the original are here.
      const sourceId = store.duplicateSourceId;
      draft = createEmptyConnectionDetail(editing.protocol, editing.port);
      loadingDetail = true;
      void getConnectionDetail(sourceId ?? "")
        .then((detail) => {
          if (store.editingConnection !== editing) return;
          draft = { ...detail, id: null, name: editing.name };
        })
        .catch((err) => {
          if (store.editingConnection !== editing) return;
          store.showToast(err instanceof Error ? err.message : String(err), "error");
          close();
        })
        .finally(() => {
          loadingDetail = false;
        });
    } else {
      const init = store.newConnectionInitialProtocol;
      draft = {
        ...createEmptyConnectionDetail(init?.id ?? "ssh", init?.port ?? 22),
        group_id: store.newConnectionInitialGroupId,
      };
      if (init?.id === "kubernetes") cluster = createEmptyCluster();
    }
  });

  /** The cluster as the form says it now. */
  function clusterInput(): ClusterDto | null {
    if (!cluster) return null;
    const session = $state.snapshot(draft);
    session.local_variables = session.local_variables.filter((v) => v.name.trim() || v.value);
    return {
      ...$state.snapshot(cluster),
      name: draft.name.trim(),
      icon: draft.icon,
      parent_id: draft.group_id,
      host: cluster.host.trim(),
      session,
    };
  }

  /** Runs kubectl with what the form says. Silent about what `quiet` could not find out. */
  async function probeCluster(contextsOnly: boolean, quiet = true): Promise<void> {
    const input = clusterInput();
    if (!input) return;
    if (hostMissing) {
      testResult = { ok: false, status: "Missing host", detail: "Enter a host or IP first" };
      return;
    }
    probeCount += 1;
    const mine = probeCount;
    testing = true;
    if (!quiet) testResult = null;
    try {
      const found = await store.probeCluster(input, clusterPassword || null, contextsOnly);
      if (mine !== probeCount) return;
      if (!found) return;
      clusterProbe = found;
      if (!quiet) {
        testResult = found.error
          ? { ok: false, status: "Failed", detail: found.error }
          : {
              ok: true,
              status: "Connection successful",
              detail: `${found.namespaces.length} namespace${found.namespaces.length === 1 ? "" : "s"}`,
            };
      }
    } catch (err) {
      if (mine !== probeCount) return;
      const error = err instanceof Error ? err.message : String(err);
      clusterProbe = { contexts: [], current_context: null, namespaces: [], error };
      if (!quiet) testResult = { ok: false, status: "Failed", detail: error };
    } finally {
      if (mine === probeCount) testing = false;
    }
  }

  async function submitCluster(): Promise<void> {
    if (step === 1) {
      step = 2;
      activeSection = "basic";
      return;
    }
    commitTagInput();
    const missing = addPendingRows();
    const input = clusterInput();
    if (missing || !input) {
      store.showToast(`${missing}, or clear it, before saving`, "error");
      return;
    }
    busy = true;
    const password = input.remote && input.auth === "password" ? clusterPassword : "";
    if (await store.persistCluster(input, password || null)) clusterPassword = "";
    busy = false;
  }

  function onProtocolChange(nextProto: string): void {
    const prevDefault = currentProtoInfo.port;
    const nextInfo = PROTOCOLS.find((p) => p.id === nextProto);
    draft.protocol = nextProto;
    if (!store.editingConnection) {
      cluster = nextProto === "kubernetes" ? createEmptyCluster() : null;
      testResult = null;
    }
    if (nextInfo && (!draft.id || draft.port === prevDefault)) {
      draft.port = nextInfo.port;
    }
  }

  function swapProxyFields(): void {
    const tmp = draft.ssh_proxy_jump;
    draft.ssh_proxy_jump = draft.ssh_proxy_command;
    draft.ssh_proxy_command = tmp;
  }

  function addLocalVar(): void {
    if (!newVarName.trim()) return;
    draft = {
      ...draft,
      local_variables: [
        ...draft.local_variables,
        {
          name: newVarName.trim(),
          value: newVarVal,
          is_secret: newVarSecret,
          description: null,
        },
      ],
    };
    newVarName = "";
    newVarVal = "";
    newVarSecret = false;
    addingVar = false;
  }

  function addCustomProp(): void {
    if (!newPropName.trim()) return;
    draft = {
      ...draft,
      custom_properties: [
        ...draft.custom_properties,
        {
          name: newPropName.trim(),
          value: newPropVal,
          property_type: newPropType,
        },
      ],
    };
    newPropName = "";
    newPropVal = "";
    newPropType = "text";
    addingProp = false;
  }

  function onEnterIn(add: () => void): (e: KeyboardEvent) => void {
    return (e) => {
      if (e.key !== "Enter" || !(e.target instanceof HTMLInputElement)) return;
      e.preventDefault();
      add();
    };
  }

  /** Adds the rows that were typed but not added; returns what one of them still needs. */
  function addPendingRows(): string | null {
    if (addingVar && !newVarName.trim() && newVarVal) return "Give the new variable a name";
    if (addingProp && !newPropName.trim() && newPropVal) return "Give the new property a name";
    const hasName = Boolean(pendingRule.name.trim());
    if (hasName !== Boolean(pendingRule.pattern.trim())) {
      return `Give the new highlight rule a ${hasName ? "pattern" : "name"}`;
    }
    if (addingVar) addLocalVar();
    if (addingProp) addCustomProp();
    if (hasName) {
      draft = withRule(draft, pendingRule);
      pendingRule = { ...EMPTY_RULE };
    }
    return null;
  }

  /** Drops what was typed; with nothing typed, marks the stored password for removal. */
  function clearPassword(): void {
    if (!vaultPasswordDirty && hasStoredSecret) {
      clearStoredOnSave = true;
    }
    vaultPassword = "";
    vaultPasswordDirty = false;
    showVaultPassword = false;
  }

  async function handleToggleRevealPassword(): Promise<void> {
    if (revealingSecret) return;

    // Hide currently visible password
    if (showVaultPassword) {
      showVaultPassword = false;
      if (!vaultPasswordDirty) {
        vaultPassword = "";
      }
      return;
    }

    // User typed a new password locally — just reveal it without hitting the vault
    if (vaultPasswordDirty && vaultPassword.length > 0) {
      showVaultPassword = true;
      return;
    }

    // Unsaved connection has no stored vault entry yet
    if (!draft.id) {
      showVaultPassword = true;
      return;
    }

    if (secretBackendChanged) {
      store.showToast(
        `Save changes first to view the password stored in ${selectedBackendDisplayLabel}`,
      );
      return;
    }

    revealingSecret = true;
    unlockError = null;
    try {
      const res = await revealConnectionSecret(draft.id);
      secretBackendLabel = res.backend_label || secretBackendLabel;
      secretAccountHint = res.account_hint ?? secretAccountHint;
      if (res.needs_unlock) {
        vaultNeedsUnlock = true;
        unlockPromptOpen = true;
        return;
      }
      vaultNeedsUnlock = false;
      unlockPromptOpen = false;
      if (res.found && res.password !== null) {
        vaultPassword = res.password;
        vaultPasswordDirty = false;
        hasStoredSecret = true;
        clearStoredOnSave = false;
        showVaultPassword = true;
      } else {
        hasStoredSecret = false;
        store.showToast(`No password stored in ${res.backend_label || "Vault"} for this connection`);
      }
    } catch (err) {
      store.showToast(err instanceof Error ? err.message : String(err), "error");
    } finally {
      revealingSecret = false;
    }
  }

  async function submitUnlockAndReveal(): Promise<void> {
    if (!draft.id || !unlockMasterSecret.trim() || revealingSecret) return;
    revealingSecret = true;
    unlockError = null;
    try {
      const res = await revealConnectionSecret(draft.id, unlockMasterSecret);
      unlockMasterSecret = "";
      secretBackendLabel = res.backend_label || secretBackendLabel;
      vaultNeedsUnlock = res.needs_unlock;
      if (!res.needs_unlock) {
        unlockPromptOpen = false;
        void store.loadVaultStatus();
        if (res.found && res.password !== null) {
          vaultPassword = res.password;
          vaultPasswordDirty = false;
          hasStoredSecret = true;
          clearStoredOnSave = false;
          showVaultPassword = true;
        } else {
          hasStoredSecret = false;
          store.showToast(
            `${res.backend_label || "Vault"} unlocked — no password stored for this connection`,
          );
        }
      }
    } catch (err) {
      unlockError = err instanceof Error ? err.message : String(err);
    } finally {
      revealingSecret = false;
    }
  }

  async function handleTestConnection(): Promise<void> {
    if (testing) return;
    if (cluster) {
      await probeCluster(false, false);
      return;
    }
    const host = draft.host.trim();
    const port = Number(draft.port) || 22;
    if (!host) {
      testResult = { ok: false, status: "Missing host", detail: "Enter a host or IP first" };
      return;
    }
    testing = true;
    testResult = null;
    try {
      const res = await testHostPort(host, port);
      if (res.online) {
        const latency = res.latency_ms !== null && res.latency_ms !== undefined ? ` (${res.latency_ms} ms)` : "";
        testResult = { ok: true, status: "Reachable", detail: `${host}:${port}${latency}` };
      } else {
        testResult = { ok: false, status: "Unreachable", detail: res.message || `${host}:${port}` };
      }
    } catch (err) {
      testResult = {
        ok: false,
        status: "Unreachable",
        detail: err instanceof Error ? err.message : String(err),
      };
    } finally {
      testing = false;
    }
  }

  async function submit(e: Event): Promise<void> {
    e.preventDefault();
    if (!draft.name.trim() || hostMissing || busy) return;
    if (cluster) {
      await submitCluster();
      return;
    }
    commitTagInput();
    const missing = addPendingRows();
    if (missing) {
      store.showToast(`${missing}, or clear it, before saving`, "error");
      return;
    }
    busy = true;
    const newSecret =
      draft.password_source === "vault" && vaultPasswordDirty && vaultPassword.length > 0
        ? vaultPassword
        : undefined;
    const clearSecret = clearStoredOnSave && !newSecret && !secretBackendChanged;
    const payload: ConnectionDetailDto = {
      ...draft,
      name: draft.name.trim(),
      host: draft.host.trim(),
      port: Number(draft.port) || 0,
      tags: [...draft.tags],
    };
    const ok = await store.persistConnectionDetail(
      payload,
      newSecret,
      clearSecret,
      store.editingConnection && !payload.id ? store.duplicateSourceId : null,
    );
    if (
      ok &&
      (payload.secret_backend === "__system_keyring__" ||
        payload.secret_backend?.startsWith("__backend__:"))
    ) {
      void store.loadVaultStatus();
    }
    if (ok) {
      vaultPassword = "";
      vaultPasswordDirty = false;
      showVaultPassword = false;
    }
    busy = false;
  }

  function close(): void {
    store.closeConnectionForm();
  }

  function handleKeydown(e: KeyboardEvent): void {
    if (!store.connectionModalOpen || !store.escapesForm(e)) return;
    e.preventDefault();
    if (showIconPicker) showIconPicker = false;
    else close();
  }
</script>

<svelte:window onkeydown={handleKeydown} />

{#if store.connectionModalOpen}
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <div
    class="cm-backdrop"
    role="dialog"
    aria-modal="true"
    aria-label={formTitle}
  >
    <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
    <form
      class="cm-modal"
      onsubmit={submit}
      onclick={() => {
        if (showIconPicker) showIconPicker = false;
      }}
    >
      <header class="cm-header">
        <div>
          <h2>{formTitle}</h2>
          <p>
            {store.editingConnection && !store.editingConnection.id && draft.password_source === "vault"
              ? "The password stored for the original is not copied. Enter it again to store it for the copy."
              : cluster && step === 2
                ? "Configure authentication, environment variables, and advanced options"
                : "Configure detailed settings, endpoints, and automation for this host"}
          </p>
        </div>
        <button type="button" class="cm-x" aria-label="Close" onclick={close}>×</button>
      </header>

      <div class="cm-split">
        <aside class="cm-sidebar">
          <button
            type="button"
            class={["cm-nav", activeSection === "basic" && "active"]}
            onclick={() => (activeSection = "basic")}
          >
            <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35">
              <path d="M10.4 3.1a3.2 3.2 0 0 0-3.9 4.4l-3.6 3.6a1.2 1.2 0 0 0 1.7 1.7l3.6-3.6a3.2 3.2 0 0 0 4.4-3.9l-1.6 1.6-1.5-.3-.3-1.5 1.2-2Z" />
            </svg>
            <span>Basic</span>
          </button>

          <button
            type="button"
            class={["cm-nav", activeSection === "protocol" && "active"]}
            onclick={() => (activeSection = "protocol")}
          >
            <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35">
              <path d="M3 5.5h10M10.5 3 13 5.5 10.5 8M13 10.5H3M5.5 8 3 10.5 5.5 13" stroke-linecap="round" stroke-linejoin="round" />
            </svg>
            <span>Protocol ({currentProtoInfo.label})</span>
          </button>

          <button
            type="button"
            class={["cm-nav", activeSection === "variables" && "active"]}
            onclick={() => (activeSection = "variables")}
          >
            <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35">
              <path d="M5.5 4.2 2.2 8l3.3 3.8M10.5 4.2 13.8 8l-3.3 3.8M8.8 3.2 7.2 12.8" stroke-linecap="round" stroke-linejoin="round" />
            </svg>
            <span>Variables &amp; Data</span>
          </button>

          <button
            type="button"
            class={["cm-nav", activeSection === "logging" && "active"]}
            onclick={() => (activeSection = "logging")}
          >
            <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35">
              <path d="M3.5 2.5h6l3 3v8h-9v-11Z" stroke-linejoin="round" />
              <path d="M5.7 7.5h4.6M5.7 10h3.2" stroke-linecap="round" />
            </svg>
            <span>Logging</span>
          </button>

          <button
            type="button"
            class={["cm-nav", activeSection === "automation" && "active"]}
            onclick={() => (activeSection = "automation")}
          >
            <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35">
              <path d="M8.8 2 3.5 9h4.2L7.2 14l5.3-7H8.3L8.8 2Z" stroke-linejoin="round" />
            </svg>
            <span>Automation</span>
          </button>

          <button
            type="button"
            class={["cm-nav", activeSection === "advanced" && "active"]}
            onclick={() => (activeSection = "advanced")}
          >
            <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35" stroke-linecap="round">
              <path d="M2.5 4.2h11M2.5 8h11M2.5 11.8h11" />
              <circle cx="5.5" cy="4.2" r="1.4" fill="var(--bg-sidebar)" />
              <circle cx="10.5" cy="8" r="1.4" fill="var(--bg-sidebar)" />
              <circle cx="6.5" cy="11.8" r="1.4" fill="var(--bg-sidebar)" />
            </svg>
            <span>Advanced</span>
          </button>
        </aside>

        <div class="cm-content">
          {#if loadingDetail}
            <div class="cm-empty-well">Loading connection details…</div>
          {:else if cluster && ((activeSection === "basic" && step === 2) || activeSection === "protocol")}
            <ClusterSection
              part={activeSection === "protocol" ? "protocol" : "options"}
              bind:cluster
              bind:draft
              bind:password={clusterPassword}
              probe={clusterProbe}
              probing={testing}
              onprobe={(contextsOnly) => void probeCluster(contextsOnly)}
            />
          {:else if activeSection === "basic"}
            <div class="cm-card identity-card">
              <div class="cm-card-title">Identity</div>

              <div class="cm-row">
                <div class="cm-meta"><strong>Name</strong></div>
                <input
                  bind:this={nameInputEl}
                  type="text"
                  class="cm-input lg"
                  aria-label="Connection name"
                  placeholder="Connection name"
                  bind:value={draft.name}
                  required
                />
              </div>

              <div class="cm-row">
                <div class="cm-meta"><strong>Icon</strong></div>
                <div class="icon-field-anchor">
                  <div class={["icon-input-wrap", showIconPicker && "focused"]}>
                    <span class="icon-preview-slot" aria-hidden="true">
                      {#if iconPreview?.emoji}
                        <span class="ip-mini-emo">{iconPreview.emoji}</span>
                      {:else if iconPreview?.faClass}
                        <i class={[iconPreview.faClass, "ip-mini-fa"]}></i>
                      {:else}
                        <i class={["fa-solid", cluster ? "fa-dharmachakra" : "fa-server", "ip-mini-fa"]}></i>
                      {/if}
                    </span>
                    <input
                      type="text"
                      class="icon-bare-input"
                      placeholder="Emoji or icon name"
                      value={draft.icon ?? ""}
                      oninput={(e) => (draft.icon = e.currentTarget.value)}
                    />
                    {#if draft.icon}
                      <button
                        type="button"
                        class="icon-clear-btn"
                        title="Clear icon"
                        aria-label="Clear icon"
                        onclick={() => (draft.icon = null)}
                      >
                        ×
                      </button>
                    {/if}
                  </div>
                  <button
                    type="button"
                    class={["cm-ico-btn", showIconPicker && "active"]}
                    title="Choose icon"
                    aria-label="Choose icon"
                    onclick={(e) => {
                      e.stopPropagation();
                      showIconPicker = !showIconPicker;
                    }}
                  >
                    <svg viewBox="0 0 16 16" width="13" height="13" fill="none" stroke="currentColor" stroke-width="1.4">
                      <rect x="2.5" y="2.5" width="4.4" height="4.4" rx="0.9" />
                      <rect x="9.1" y="2.5" width="4.4" height="4.4" rx="0.9" />
                      <rect x="2.5" y="9.1" width="4.4" height="4.4" rx="0.9" />
                      <rect x="9.1" y="9.1" width="4.4" height="4.4" rx="0.9" />
                    </svg>
                  </button>

                  {#if showIconPicker}
                    <IconPicker
                      selected={draft.icon ?? ""}
                      onselect={(val) => (draft.icon = val)}
                      onclose={() => (showIconPicker = false)}
                    />
                  {/if}
                </div>
              </div>

              <div class="cm-row">
                <div class="cm-meta"><strong>Protocol</strong></div>
                <select
                  class="cm-select lg"
                  value={draft.protocol}
                  disabled={Boolean(cluster?.id)}
                  onchange={(e) => onProtocolChange(e.currentTarget.value)}
                >
                  {#each PROTOCOLS as p (p.id)}
                    <option value={p.id}>{p.label}</option>
                  {/each}
                </select>
              </div>
            </div>

            {#if cluster}
              <ClusterSection
                part="server"
                bind:cluster
                bind:draft
                bind:password={clusterPassword}
                probe={clusterProbe}
                probing={testing}
                onprobe={(contextsOnly) => void probeCluster(contextsOnly)}
              />
            {:else}
            <div class="cm-card">
              <div class="cm-card-title">Connection</div>

              <div class="cm-row">
                <div class="cm-meta"><strong>{hostField[0]}</strong></div>
                <input
                  type="text"
                  class="cm-input lg"
                  placeholder={hostField[1]}
                  bind:value={draft.host}
                  required={draft.protocol !== "kubernetes"}
                />
              </div>

              {#if !isSerial}
                <div class="cm-row">
                  <div class="cm-meta"><strong>Port</strong></div>
                  <div class="port-row">
                    <NumberStepper bind:value={draft.port} min={0} max={65535} />
                    <span class="port-hint">
                      {currentProtoInfo.port > 0 && Number(draft.port) !== currentProtoInfo.port
                        ? "Custom Port"
                        : currentProtoInfo.hint}
                    </span>
                  </div>
                </div>

                <div class="cm-row">
                  <div class="cm-meta">
                    <strong>Network Mode</strong>
                    <span>Direct ignores a jump host inherited from a group or globally</span>
                  </div>
                  <select class="cm-select" bind:value={draft.network_mode}>
                    <option value="inherit">Inherit</option>
                    <option value="direct">Direct</option>
                  </select>
                </div>
              {/if}

              {#if isSshLike}
                <div class="cm-row">
                  <div class="cm-meta">
                    <strong>Offer as Jump Host</strong>
                    <span>List this connection when choosing a jump host for other connections</span>
                  </div>
                  <div class="toggle-wrap">
                    <span class="toggle-state">{draft.offer_as_jump_host ? "ON" : "OFF"}</span>
                    <ToggleSwitch bind:checked={draft.offer_as_jump_host} ariaLabel="Offer as Jump Host" />
                  </div>
                </div>
              {/if}
            </div>

            {#if !isSerial}
              <div class="cm-card">
                <div class="cm-card-title">Authentication</div>

                <div class="cm-row">
                  <div class="cm-meta"><strong>Username</strong></div>
                  <input
                    type="text"
                    class="cm-input lg"
                    placeholder="(system default)"
                    value={draft.username ?? ""}
                    oninput={(e) => (draft.username = e.currentTarget.value)}
                  />
                </div>

                {#if draft.protocol === "rdp" || draft.protocol === "winrm"}
                  <div class="cm-row">
                    <div class="cm-meta"><strong>Domain</strong></div>
                    <input
                      type="text"
                      class="cm-input lg"
                      placeholder="CORP (optional)"
                      value={draft.domain ?? ""}
                      oninput={(e) => (draft.domain = e.currentTarget.value)}
                    />
                  </div>
                {/if}

                <div class="cm-row">
                  <div class="cm-meta"><strong>Password Source</strong></div>
                  <select
                    class="cm-select lg"
                    aria-label="Password Source"
                    value={passwordSourceSelectValue}
                    onchange={(e) => onPasswordSourceChange(e.currentTarget.value)}
                  >
                    <option value="prompt">Prompt</option>
                    {#each vaultBackendOptions as opt (opt.value)}
                      <option value={opt.value}>{opt.label}</option>
                    {/each}
                    <option value="inherit">Inherit (from group)</option>
                    <option value="none">None (SSH key / agent)</option>
                  </select>
                </div>

                {#if draft.password_source === "vault"}
                  <div class="cm-row">
                    <div class="cm-meta">
                      <strong>Vault Password</strong>
                      <span>
                        {#if vaultNeedsUnlock && !secretBackendChanged}
                          {selectedBackendDisplayLabel} is locked · Click eye to unlock &amp; reveal
                        {:else if clearStoredOnSave && !vaultPassword && !secretBackendChanged}
                          Will be removed from {selectedBackendDisplayLabel} when you save
                        {:else if hasStoredSecret && !secretBackendChanged}
                          Stored securely in {selectedBackendDisplayLabel} · Click eye to reveal or type to replace
                        {:else}
                          Will be stored securely in {selectedBackendDisplayLabel} · Enter password to save
                        {/if}
                      </span>
                    </div>
                    <div class="vault-pw-wrap">
                      <div class="pw-joined">
                        <input
                          type={showVaultPassword ? "text" : "password"}
                          class="pw-bare-input"
                          placeholder={((hasStoredSecret && !clearStoredOnSave) || vaultNeedsUnlock) &&
                          !secretBackendChanged
                            ? "••••••••••••"
                            : "Enter password…"}
                          value={vaultPassword}
                          oninput={(e) => {
                            vaultPassword = e.currentTarget.value;
                            vaultPasswordDirty = true;
                          }}
                        />
                        <button
                          type="button"
                          class={["pw-eye-btn", showVaultPassword && "active"]}
                          disabled={revealingSecret}
                          title={revealingSecret
                            ? "Loading from Vault…"
                            : showVaultPassword
                              ? "Hide password"
                              : vaultNeedsUnlock && !secretBackendChanged
                                ? `Unlock ${selectedBackendDisplayLabel} & show password`
                                : "Show password from Vault"}
                          aria-label={showVaultPassword ? "Hide password" : "Show password"}
                          onclick={() => void handleToggleRevealPassword()}
                        >
                          {#if revealingSecret}
                            <span class="mini-spin" aria-hidden="true"></span>
                          {:else if showVaultPassword}
                            <svg viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.35" stroke-linecap="round">
                              <path d="M2.2 8s2.2-3.8 5.8-3.8S13.8 8 13.8 8s-2.2 3.8-5.8 3.8S2.2 8 2.2 8Z" />
                              <path d="M2.5 2.5 13.5 13.5" />
                            </svg>
                          {:else}
                            <svg viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.35">
                              <path d="M2.2 8s2.2-3.8 5.8-3.8S13.8 8 13.8 8s-2.2 3.8-5.8 3.8S2.2 8 2.2 8Z" />
                              <circle cx="8" cy="8" r="1.7" />
                            </svg>
                          {/if}
                        </button>
                      </div>
                      {#if clearStoredOnSave && !vaultPassword && !secretBackendChanged}
                        <button
                          type="button"
                          class="cm-btn-sec"
                          onclick={() => (clearStoredOnSave = false)}
                        >
                          Keep
                        </button>
                      {:else if (hasStoredSecret && !secretBackendChanged) || vaultPassword}
                        <button
                          type="button"
                          class="cm-btn-sec"
                          onclick={clearPassword}
                        >
                          Clear
                        </button>
                      {/if}
                    </div>
                  </div>

                  {#if unlockPromptOpen}
                    <div class="vault-unlock-bar">
                      <div class="unlock-head">
                        <svg viewBox="0 0 16 16" width="13" height="13" fill="none" stroke="currentColor" stroke-width="1.35">
                          <rect x="3.5" y="7.2" width="9" height="6.4" rx="1.4" />
                          <path d="M5.5 7.2V5.3a2.5 2.5 0 0 1 5 0v1.9" />
                        </svg>
                        <span>
                          Unlock {selectedBackendDisplayLabel}
                          {#if secretAccountHint}
                            <span class="unlock-acct">({secretAccountHint})</span>
                          {/if}
                          to view this password
                        </span>
                      </div>
                      <div class="unlock-controls">
                        <input
                          type="password"
                          class="cm-input flex-1"
                          placeholder={`Enter ${selectedBackendDisplayLabel} master password…`}
                          bind:value={unlockMasterSecret}
                          onkeydown={(e) => {
                            if (e.key === "Enter") {
                              e.preventDefault();
                              e.stopPropagation();
                              void submitUnlockAndReveal();
                            } else if (e.key === "Escape") {
                              e.stopPropagation();
                              unlockPromptOpen = false;
                              unlockMasterSecret = "";
                              unlockError = null;
                            }
                          }}
                        />
                        <button
                          type="button"
                          class="cm-btn-blue"
                          disabled={revealingSecret || !unlockMasterSecret.trim()}
                          onclick={() => void submitUnlockAndReveal()}
                        >
                          {revealingSecret ? "Unlocking…" : "Unlock & Reveal"}
                        </button>
                        <button
                          type="button"
                          class="cm-btn-sec"
                          onclick={() => {
                            unlockPromptOpen = false;
                            unlockMasterSecret = "";
                            unlockError = null;
                          }}
                        >
                          Cancel
                        </button>
                      </div>
                      {#if unlockError}
                        <div class="unlock-err">{unlockError}</div>
                      {/if}
                    </div>
                  {/if}
                {/if}
              </div>
            {/if}

            <div class="cm-card">
              <div class="cm-card-title">Organization</div>

              <div class="cm-row">
                <div class="cm-meta"><strong>Tags</strong></div>
                <div class="tag-chip-box">
                  {#each draft.tags as tag (tag)}
                    <span class="tag-chip">
                      <span>{tag}</span>
                      <button
                        type="button"
                        class="tag-x"
                        aria-label={`Remove tag ${tag}`}
                        onclick={() => removeTag(tag)}
                      >
                        ×
                      </button>
                    </span>
                  {/each}
                  <input
                    type="text"
                    class="tag-bare-input"
                    placeholder={draft.tags.length === 0 ? "Add tags…" : ""}
                    bind:value={tagInput}
                    onkeydown={handleTagKeydown}
                    onblur={commitTagInput}
                  />
                </div>
              </div>

              <div class="cm-row">
                <div class="cm-meta"><strong>Group</strong></div>
                <select
                  class="cm-select lg"
                  value={draft.group_id ?? ""}
                  onchange={(e) => (draft.group_id = e.currentTarget.value || null)}
                >
                  <option value="">(Root)</option>
                  {#each store.groups as g (g.id)}
                    <option value={g.id}>{g.name}</option>
                  {/each}
                </select>
              </div>
            </div>
            {/if}
          {:else if activeSection === "protocol"}
            {#if isSshLike}
              <div class="cm-card">
                <div class="cm-card-title">Authentication</div>

                <div class="cm-row">
                  <div class="cm-meta">
                    <strong>Method</strong>
                    <span>How to authenticate with the server</span>
                  </div>
                  <select class="cm-select" bind:value={draft.ssh_auth_method}>
                    <option value="password">Password</option>
                    <option value="public_key">Public Key</option>
                    <option value="agent">SSH Agent</option>
                    <option value="keyboard_interactive">Interactive</option>
                    <option value="security_key">Security Key (FIDO2)</option>
                  </select>
                </div>

                {#if draft.ssh_auth_method === "public_key" || draft.ssh_key_path}
                  <div class="cm-row">
                    <div class="cm-meta">
                      <strong>Identity File</strong>
                      <span>Private key path (-i)</span>
                    </div>
                    <input
                      type="text"
                      class="cm-input"
                      placeholder="~/.ssh/id_ed25519"
                      value={draft.ssh_key_path ?? ""}
                      oninput={(e) => (draft.ssh_key_path = e.currentTarget.value)}
                    />
                  </div>
                {/if}

                <button
                  type="button"
                  class="cm-row-link"
                  disabled={!draft.id}
                  onclick={() => {
                    const existing = store.connections.find((c) => c.id === draft.id);
                    if (existing) {
                      close();
                      store.openConnectionActionModal("setup_key_auth", existing);
                    }
                  }}
                >
                  <div class="cm-meta">
                    <strong>Set Up Key Authentication…</strong>
                    <span>
                      {draft.id
                        ? "Install your SSH public key on this host with ssh-copy-id"
                        : "Available after the connection is saved"}
                    </span>
                  </div>
                  <span class="chev">›</span>
                </button>
              </div>

              <div class="cm-card">
                <div class="cm-card-title">Connection &amp; Routing</div>

                <div class="cm-row">
                  <div class="cm-meta">
                    <strong>Jump Host</strong>
                    <span>Connect via another SSH connection</span>
                  </div>
                  <select
                    class="cm-select"
                    value={draft.ssh_jump_host_id ?? ""}
                    onchange={(e) => (draft.ssh_jump_host_id = e.currentTarget.value || null)}
                  >
                    <option value="">(None)</option>
                    {#each jumpHostCandidates as jh (jh.id)}
                      <option value={jh.id}>{jh.name} ({jh.host})</option>
                    {/each}
                  </select>
                </div>

                <div class="cm-row">
                  <div class="cm-meta">
                    <strong>ProxyJump</strong>
                    <span>Jump host for tunneling (-J)</span>
                  </div>
                  <input
                    type="text"
                    class="cm-input"
                    placeholder="user@jumphost"
                    value={draft.ssh_proxy_jump ?? ""}
                    oninput={(e) => (draft.ssh_proxy_jump = e.currentTarget.value)}
                  />
                </div>

                <div class="cm-row">
                  <div class="cm-meta">
                    <strong>ProxyCommand</strong>
                    <span>Custom proxy command (e.g., for .onion hosts)</span>
                  </div>
                  <div class="input-with-btn">
                    <input
                      type="text"
                      class="cm-input"
                      placeholder="ncat --proxy …"
                      value={draft.ssh_proxy_command ?? ""}
                      oninput={(e) => (draft.ssh_proxy_command = e.currentTarget.value)}
                    />
                    <button
                      type="button"
                      class="cm-ico-btn"
                      title="Swap ProxyJump and ProxyCommand"
                      onclick={swapProxyFields}
                    >
                      ⇄
                    </button>
                  </div>
                </div>

                <label class="cm-row check-row">
                  <div class="cm-meta">
                    <strong>Use Only Specified Key</strong>
                    <span>Prevents trying other keys (IdentitiesOnly)</span>
                  </div>
                  <input type="checkbox" class="cm-check" bind:checked={draft.ssh_identities_only} />
                </label>

                <label class="cm-row check-row">
                  <div class="cm-meta">
                    <strong>Connection Multiplexing</strong>
                    <span>Reuse connections (ControlMaster)</span>
                  </div>
                  <input type="checkbox" class="cm-check" bind:checked={draft.ssh_use_control_master} />
                </label>

                <div class="cm-row">
                  <div class="cm-meta">
                    <strong>Keep-Alive Interval</strong>
                    <span>Seconds between keep-alive packets (0 = disabled)</span>
                  </div>
                  <NumberStepper bind:value={draft.ssh_keep_alive_interval} min={0} max={300} step={5} />
                </div>

                <div class="cm-row">
                  <div class="cm-meta">
                    <strong>Keep-Alive Count</strong>
                    <span>Disconnect after this many unanswered packets</span>
                  </div>
                  <NumberStepper bind:value={draft.ssh_keep_alive_count_max} min={1} max={30} />
                </div>

                <div class="cm-row">
                  <div class="cm-meta">
                    <strong>Startup Command</strong>
                    <span>Optional command executed after connecting</span>
                  </div>
                  <input
                    type="text"
                    class="cm-input"
                    placeholder="tmux attach || tmux"
                    value={draft.ssh_startup_command ?? ""}
                    oninput={(e) => (draft.ssh_startup_command = e.currentTarget.value)}
                  />
                </div>
              </div>

              <div class="cm-card">
                <div class="cm-card-title">Session Forwarding</div>

                <label class="cm-row check-row">
                  <div class="cm-meta">
                    <strong>Agent Forwarding</strong>
                    <span>Forward SSH agent to remote host (-A)</span>
                  </div>
                  <input type="checkbox" class="cm-check" bind:checked={draft.ssh_agent_forwarding} />
                </label>

                <label class="cm-row check-row">
                  <div class="cm-meta">
                    <strong>X11 Forwarding</strong>
                    <span>Forward X11 display to local host (-X)</span>
                  </div>
                  <input type="checkbox" class="cm-check" bind:checked={draft.ssh_x11_forwarding} />
                </label>

                <label class="cm-row check-row">
                  <div class="cm-meta">
                    <strong>Compression</strong>
                    <span>Enable compression for slow connections (-C)</span>
                  </div>
                  <input type="checkbox" class="cm-check" bind:checked={draft.ssh_compression} />
                </label>

                <label class="cm-row check-row">
                  <div class="cm-meta">
                    <strong>Verbose</strong>
                    <span>Show SSH debug output for troubleshooting (-v)</span>
                  </div>
                  <input type="checkbox" class="cm-check" bind:checked={draft.ssh_verbose} />
                </label>

                <label class="cm-row check-row">
                  <div class="cm-meta">
                    <strong>Multipath TCP</strong>
                    <span>Use multiple network paths</span>
                  </div>
                  <input type="checkbox" class="cm-check" bind:checked={draft.ssh_mptcp} />
                </label>
              </div>
            {:else if draft.protocol === "rdp" || draft.protocol === "vnc"}
              <div class="cm-card">
                <div class="cm-card-title">{currentProtoInfo.label} Options</div>

                {#if draft.protocol === "rdp"}
                  <div class="cm-row">
                    <div class="cm-meta">
                      <strong>Ignore TLS Certificate</strong>
                      <span>Accept self-signed RDP server certificates</span>
                    </div>
                    <ToggleSwitch bind:checked={draft.rdp_ignore_cert} />
                  </div>
                  <div class="cm-row">
                    <div class="cm-meta">
                      <strong>Disable NLA / CredSSP</strong>
                      <span>Use legacy TLS security instead of Network Level Auth</span>
                    </div>
                    <ToggleSwitch bind:checked={draft.rdp_disable_nla} />
                  </div>
                  <div class="cm-row">
                    <div class="cm-meta">
                      <strong>Keyboard Layout</strong>
                      <span>Choose the layout of your keyboard, as set on the remote computer</span>
                    </div>
                    <select
                      class="cm-select"
                      aria-label="Keyboard Layout"
                      value={draft.rdp_keyboard_layout ?? ""}
                      onchange={(e) =>
                        (draft.rdp_keyboard_layout = Number(e.currentTarget.value) || null)}
                    >
                      <option value="">Default (English US)</option>
                      {#each RDP_KEYBOARDS as [id, label] (id)}
                        <option value={id}>{label}</option>
                      {/each}
                      {#if draft.rdp_keyboard_layout && !RDP_KEYBOARDS.some(([id]) => id === draft.rdp_keyboard_layout)}
                        <option value={draft.rdp_keyboard_layout}>
                          Other (0x{draft.rdp_keyboard_layout.toString(16).padStart(4, "0")})
                        </option>
                      {/if}
                    </select>
                  </div>
                {/if}

                {#if draft.protocol === "vnc"}
                  <div class="cm-row">
                    <div class="cm-meta">
                      <strong>Scale to Fit</strong>
                      <span>Fit remote framebuffer to window size</span>
                    </div>
                    <ToggleSwitch bind:checked={draft.vnc_scaling} />
                  </div>
                {/if}

                <div class="cm-row">
                  <div class="cm-meta">
                    <strong>View Only</strong>
                    <span>Disable mouse and keyboard input to remote desktop</span>
                  </div>
                  <ToggleSwitch bind:checked={draft.view_only} />
                </div>
              </div>
            {:else}
              <div class="cm-card">
                <div class="cm-card-title">{currentProtoInfo.label} Options</div>
                <div class="cm-empty-well">
                  Standard {currentProtoInfo.label} defaults will be used. Customize host, port, and credentials in Basic.
                </div>
              </div>
            {/if}
          {:else if activeSection === "variables"}
            <div class="cm-sec-head">
              <h4>Variables &amp; Data</h4>
              <p>Local variables and custom metadata for this connection</p>
            </div>

            <div class="cm-card">
              <div class="cm-card-title">Local Variables</div>
              <p class="cm-card-sub">Use ${"{variable_name}"} syntax in connection fields</p>

              {#if draft.local_variables.length === 0}
                <div class="cm-empty-well">No variables defined</div>
              {:else}
                {#each draft.local_variables as v, idx (v.name + idx)}
                  <div class="cm-row">
                    <div class="cm-meta">
                      <strong class="mono">${"{" + v.name + "}"}</strong>
                      <span>{v.is_secret ? "•••••••• (secret)" : v.value}</span>
                    </div>
                    <button
                      type="button"
                      class="cm-icon-x"
                      onclick={() =>
                        (draft = {
                          ...draft,
                          local_variables: draft.local_variables.filter((_, i) => i !== idx),
                        })}
                    >
                      ×
                    </button>
                  </div>
                {/each}
              {/if}

              {#if addingVar}
                <!-- svelte-ignore a11y_no_static_element_interactions -->
                <div class="inline-editor" onkeydown={onEnterIn(addLocalVar)}>
                  <input type="text" class="cm-input" placeholder="variable_name" bind:value={newVarName} />
                  <input
                    type={newVarSecret ? "password" : "text"}
                    class="cm-input flex-1"
                    placeholder="Value"
                    bind:value={newVarVal}
                  />
                  <label class="secret-lbl">
                    <input type="checkbox" bind:checked={newVarSecret} />
                    Secret
                  </label>
                  <button type="button" class="cm-btn-blue" onclick={addLocalVar}>Add</button>
                </div>
              {/if}

              <div class="card-foot-bar">
                <button type="button" class="cm-btn-sec" onclick={() => (addingVar = !addingVar)}>
                  + Add Variable
                </button>
              </div>
            </div>

            <div class="cm-card">
              <div class="cm-card-title">Custom Properties</div>
              <p class="cm-card-sub">Text, URL (clickable), or Protected (masked) metadata</p>

              {#if draft.custom_properties.length === 0}
                <div class="cm-empty-well">No custom properties defined</div>
              {:else}
                {#each draft.custom_properties as p, idx (p.name + idx)}
                  <div class="cm-row">
                    <div class="cm-meta">
                      <strong>{p.name} <span class="prop-badge">{p.property_type}</span></strong>
                      <span>{p.property_type === "protected" ? "••••••••" : p.value}</span>
                    </div>
                    <button
                      type="button"
                      class="cm-icon-x"
                      onclick={() =>
                        (draft = {
                          ...draft,
                          custom_properties: draft.custom_properties.filter((_, i) => i !== idx),
                        })}
                    >
                      ×
                    </button>
                  </div>
                {/each}
              {/if}

              {#if addingProp}
                <!-- svelte-ignore a11y_no_static_element_interactions -->
                <div class="inline-editor" onkeydown={onEnterIn(addCustomProp)}>
                  <input type="text" class="cm-input" placeholder="Property name" bind:value={newPropName} />
                  <select class="cm-select sm-sel" bind:value={newPropType}>
                    <option value="text">Text</option>
                    <option value="url">URL</option>
                    <option value="protected">Protected</option>
                  </select>
                  <input
                    type={newPropType === "protected" ? "password" : "text"}
                    class="cm-input flex-1"
                    placeholder="Value"
                    bind:value={newPropVal}
                  />
                  <button type="button" class="cm-btn-blue" onclick={addCustomProp}>Add</button>
                </div>
              {/if}

              <div class="card-foot-bar">
                <button type="button" class="cm-btn-sec" onclick={() => (addingProp = !addingProp)}>
                  + Add Property
                </button>
              </div>
            </div>
          {:else if activeSection === "logging"}
            <div class="cm-sec-head">
              <h4>Session Logging</h4>
              <p>Record terminal output and activity events to files</p>
            </div>

            <div class="cm-card">
              <div class="cm-card-title">General</div>
              <div class="cm-row">
                <div class="cm-meta">
                  <strong>Enable Logging</strong>
                  <span>Record session output to log files</span>
                </div>
                <ToggleSwitch bind:checked={draft.log_enabled} ariaLabel="Enable Logging" />
              </div>
            </div>

            <div class="cm-card">
              <div class="cm-card-title">Log Settings</div>

              <div class="cm-row">
                <div class="cm-meta">
                  <strong>Log Path</strong>
                  <span>A relative path is kept in the log directory from Settings</span>
                </div>
                <input type="text" class="cm-input lg" bind:value={draft.log_path_template} />
              </div>

              <div class="cm-row">
                <div class="cm-meta">
                  <strong>Timestamp Format</strong>
                  <span>Format for timestamps in log entries</span>
                </div>
                <select class="cm-select" bind:value={draft.log_timestamp_format}>
                  <option value="%Y-%m-%d %H:%M:%S">%Y-%m-%d %H:%M:%S</option>
                  <option value="%Y-%m-%dT%H:%M:%SZ">ISO 8601 (%Y-%m-%dT%H:%M:%SZ)</option>
                  <option value="%H:%M:%S">%H:%M:%S</option>
                </select>
              </div>

              <div class="cm-row">
                <div class="cm-meta">
                  <strong>Max Size (MB)</strong>
                  <span>A longer session continues in another file (0 = no limit)</span>
                </div>
                <NumberStepper bind:value={draft.log_max_size_mb} min={0} max={1000} />
              </div>

              <div class="cm-row">
                <div class="cm-meta">
                  <strong>Retention (days)</strong>
                  <span>Days to keep old log files (0 = keep forever)</span>
                </div>
                <NumberStepper bind:value={draft.log_retention_days} min={0} max={3650} />
              </div>

              <div class="cm-row">
                <div class="cm-meta">
                  <strong>Max Files</strong>
                  <span>Newest log files to keep per connection (0 = keep all)</span>
                </div>
                <NumberStepper bind:value={draft.log_max_files} min={0} max={500} />
              </div>
            </div>

            <div class="cm-card">
              <div class="cm-card-title">Content Options</div>
              <p class="cm-card-sub">What to include in log files</p>

              <div class="cm-row">
                <div class="cm-meta">
                  <strong>Log Output</strong>
                  <span>When off, this connection writes no log</span>
                </div>
                <ToggleSwitch bind:checked={draft.log_output} ariaLabel="Log Output" />
              </div>

              <div class="cm-row">
                <div class="cm-meta">
                  <strong>Add Timestamps</strong>
                  <span>Prepend timestamp to each log line</span>
                </div>
                <ToggleSwitch bind:checked={draft.log_timestamps} ariaLabel="Add Timestamps" />
              </div>
            </div>
          {:else if activeSection === "automation"}
            <ConnAutomationSection bind:draft />
          {:else}
            <ConnAdvancedSection bind:draft bind:pending={pendingRule} />
          {/if}
        </div>
      </div>

      <footer class="cm-footer">
        <div class="foot-left">
          <button
            type="button"
            class="cm-test-btn"
            disabled={testing || (cluster ? hostMissing : !draft.host.trim())}
            onclick={() => void handleTestConnection()}
          >
            <svg viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.35">
              <circle cx="8" cy="8" r="1.4" fill="currentColor" stroke="none" />
              <path d="M5.4 5.4a3.7 3.7 0 0 0 0 5.2M10.6 5.4a3.7 3.7 0 0 1 0 5.2M3.4 3.4a6.5 6.5 0 0 0 0 9.2M12.6 3.4a6.5 6.5 0 0 1 0 9.2" stroke-linecap="round" />
            </svg>
            {testing ? "Testing…" : "Test Connection"}
          </button>

          {#if testResult}
            <div class="test-inline" role="status">
              <span class={["test-dot", testResult.ok ? "ok" : "err"]}></span>
              <span class={["test-status", testResult.ok ? "ok" : "err"]}>{testResult.status}</span>
              <span class="test-sep">·</span>
              <span class="test-detail" title={testResult.detail}>{testResult.detail}</span>
            </div>
          {/if}
        </div>

        <div class="foot-right">
          <button type="button" class="cm-btn-sec" onclick={close}>Cancel</button>
          {#if cluster && step === 2}
            <button type="button" class="cm-btn-sec" onclick={() => { step = 1; activeSection = "basic"; }}>
              ‹ Back
            </button>
          {/if}
          <button
            type="submit"
            class="cm-btn-blue save-btn"
            disabled={busy || !draft.name.trim() || hostMissing}
          >
            {busy ? "Saving…" : !cluster ? "Save" : step === 1 ? "Next ›" : "Finish"}
          </button>
        </div>
      </footer>
    </form>
  </div>
{/if}

<style>
  .cm-backdrop {
    position: fixed;
    inset: 0;
    z-index: 115;
    background: rgba(0, 0, 0, 0.62);
    backdrop-filter: blur(4px);
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 20px;
  }

  .cm-modal {
    width: 100%;
    max-width: 880px;
    height: min(86vh, 690px);
    border-radius: 13px;
    background: var(--bg-app);
    border: 1px solid var(--border-strong);
    box-shadow:
      0 26px 70px rgba(0, 0, 0, 0.72),
      0 2px 10px rgba(0, 0, 0, 0.4);
    display: flex;
    flex-direction: column;
    overflow: hidden;
  }

  .cm-header {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    padding: 16px 20px 13px;
    background: var(--bg-chrome);
    border-bottom: 1px solid var(--border-subtle);
    flex-shrink: 0;
  }

  .cm-header h2 {
    margin: 0;
    font-size: 16.5px;
    font-weight: 600;
    letter-spacing: -0.015em;
    color: var(--text-primary);
  }

  .cm-header p {
    margin: 3px 0 0;
    font-size: 12px;
    color: var(--text-muted);
  }

  .cm-x {
    width: 26px;
    height: 26px;
    border-radius: 6px;
    color: var(--text-muted);
    font-size: 18px;
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .cm-x:hover {
    background: var(--bg-hover);
    color: var(--text-primary);
  }

  .cm-split {
    flex: 1;
    display: flex;
    min-height: 0;
  }

  .cm-sidebar {
    width: 196px;
    flex-shrink: 0;
    background: var(--bg-sidebar);
    border-right: 1px solid var(--border-subtle);
    padding: 12px 10px;
    display: flex;
    flex-direction: column;
    gap: 3px;
    overflow-y: auto;
  }

  .cm-nav {
    position: relative;
    height: 34px;
    padding: 0 11px;
    border-radius: 7px;
    display: flex;
    align-items: center;
    gap: 9px;
    color: var(--text-secondary);
    font-size: 12.8px;
    font-weight: 500;
    text-align: left;
    transition: background-color 110ms ease, color 110ms ease;
  }

  .cm-nav svg {
    width: 15px;
    height: 15px;
    flex-shrink: 0;
  }

  .cm-nav span {
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .cm-nav:hover {
    background: var(--bg-hover);
    color: var(--text-primary);
  }

  .cm-nav.active {
    background: var(--bg-active-row);
    color: var(--text-primary);
  }

  .cm-nav.active::before {
    content: "";
    position: absolute;
    left: 0;
    top: 6px;
    bottom: 6px;
    width: 3px;
    border-radius: 0 2px 2px 0;
    background: var(--accent-blue);
  }

  .cm-nav.active svg {
    color: var(--accent-blue);
  }

  .cm-content {
    flex: 1;
    overflow-y: auto;
    padding: 18px 22px 24px;
    min-width: 0;
  }

  /* Shared section/card tokens scoped to .cm-modal */
  .cm-modal :global(.cm-sec-head) {
    margin-bottom: 14px;
  }

  .cm-modal :global(.cm-sec-head h4) {
    margin: 0;
    font-size: 16px;
    font-weight: 600;
    color: var(--text-primary);
  }

  .cm-modal :global(.cm-sec-head p) {
    margin: 3px 0 0;
    font-size: 12px;
    color: var(--text-muted);
  }

  .cm-modal :global(.cm-card) {
    background: var(--bg-card);
    border: 1px solid var(--border-subtle);
    border-radius: 10px;
    margin-bottom: 14px;
    overflow: hidden;
  }

  .cm-modal :global(.cm-card-title) {
    font-size: 13px;
    font-weight: 600;
    color: var(--text-primary);
    padding: 12px 16px 4px;
  }

  .cm-modal :global(.cm-card-sub) {
    margin: 0;
    padding: 0 16px 8px;
    font-size: 11.5px;
    color: var(--text-muted);
  }

  .cm-modal :global(.cm-row),
  .cm-modal :global(.cm-row-link) {
    width: 100%;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
    padding: 11px 16px;
    border-top: 1px solid color-mix(in srgb, var(--text-primary) 5%, transparent);
    text-align: left;
  }

  .cm-modal :global(.cm-row:first-of-type) {
    border-top: none;
  }

  .cm-modal :global(.cm-row-link:hover:not(:disabled)) {
    background: var(--bg-hover);
  }

  .cm-modal :global(.cm-row-link:disabled) {
    opacity: 0.5;
    cursor: default;
  }

  .cm-modal :global(.cm-meta) {
    flex: 1;
    min-width: 0;
  }

  .cm-modal :global(.cm-meta strong) {
    display: block;
    font-size: 12.8px;
    font-weight: 500;
    color: var(--text-primary);
  }

  .cm-modal :global(.cm-meta span) {
    display: block;
    font-size: 11.5px;
    color: var(--text-muted);
    margin-top: 2px;
    line-height: 1.35;
  }

  .cm-modal :global(.cm-input),
  .cm-modal :global(.cm-select) {
    height: 30px;
    padding: 0 10px;
    border-radius: 6px;
    background: var(--bg-app);
    border: 1px solid var(--border-strong);
    color: var(--text-primary);
    font-size: 12.5px;
    outline: none;
    flex-shrink: 0;
  }

  .cm-modal :global(.cm-input) {
    width: 210px;
  }

  .cm-modal :global(.cm-input.lg),
  .cm-modal :global(.cm-select.lg) {
    width: 320px;
  }

  .cm-modal :global(.cm-select) {
    min-width: 150px;
    cursor: pointer;
  }

  .cm-modal :global(.cm-input:focus),
  .cm-modal :global(.cm-select:focus) {
    border-color: var(--accent-blue);
  }

  .cm-modal :global(.cm-empty-well) {
    margin: 6px 16px 12px;
    padding: 11px 14px;
    border-radius: 7px;
    background: var(--bg-app);
    border: 1px solid var(--border-subtle);
    color: var(--text-muted);
    font-size: 12px;
    text-align: center;
  }

  .cm-modal :global(.cm-btn-blue) {
    height: 30px;
    padding: 0 13px;
    border-radius: 6px;
    background: var(--accent-blue);
    color: #ffffff;
    font-size: 12.5px;
    font-weight: 500;
    white-space: nowrap;
  }

  .cm-modal :global(.cm-btn-blue:hover:not(:disabled)) {
    background: var(--accent-blue-hover);
  }

  .cm-modal :global(.cm-btn-blue:disabled) {
    opacity: 0.45;
    cursor: not-allowed;
  }

  .cm-modal :global(.cm-btn-sec) {
    height: 30px;
    padding: 0 12px;
    border-radius: 6px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-strong);
    color: var(--text-primary);
    font-size: 12.5px;
    font-weight: 500;
    white-space: nowrap;
  }

  .cm-modal :global(.cm-btn-sec:hover) {
    background: var(--bg-active-row);
  }

  .cm-modal :global(.cm-icon-x) {
    width: 24px;
    height: 24px;
    border-radius: 5px;
    color: var(--text-muted);
    font-size: 15px;
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .cm-modal :global(.cm-icon-x:hover) {
    background: var(--bg-hover);
    color: var(--status-red);
  }

  .cm-modal :global(.identity-card) {
    overflow: visible;
  }

  .icon-field-anchor {
    position: relative;
    display: flex;
    align-items: center;
    gap: 6px;
    width: 320px;
    flex-shrink: 0;
  }

  .icon-input-wrap {
    flex: 1;
    min-width: 0;
    height: 30px;
    padding: 0 8px;
    border-radius: 6px;
    background: var(--bg-app);
    border: 1px solid var(--border-strong);
    display: flex;
    align-items: center;
    gap: 7px;
  }

  .icon-input-wrap:focus-within,
  .icon-input-wrap.focused {
    border-color: var(--accent-blue);
  }

  .icon-preview-slot {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: var(--text-secondary);
    flex-shrink: 0;
    width: 16px;
  }

  .ip-mini-emo,
  .ip-mini-fa {
    font-size: 13px;
    line-height: 1;
  }

  .icon-bare-input {
    flex: 1;
    min-width: 0;
    background: transparent;
    border: none;
    outline: none;
    color: var(--text-primary);
    font-size: 12.5px;
  }

  .icon-clear-btn {
    width: 16px;
    height: 16px;
    border-radius: 50%;
    background: color-mix(in srgb, var(--text-primary) 14%, transparent);
    color: var(--bg-app);
    font-size: 12px;
    font-weight: 700;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }

  .icon-clear-btn:hover {
    background: color-mix(in srgb, var(--text-primary) 28%, transparent);
  }

  .cm-ico-btn {
    width: 30px;
    height: 30px;
    border-radius: 6px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-strong);
    color: var(--text-secondary);
    display: flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }

  .cm-ico-btn:hover,
  .cm-ico-btn.active {
    color: var(--text-primary);
    background: var(--bg-active-row);
    border-color: var(--accent-blue);
  }

  .vault-pw-wrap {
    width: 320px;
    display: flex;
    align-items: center;
    gap: 6px;
    flex-shrink: 0;
  }

  .pw-joined {
    flex: 1;
    min-width: 0;
    height: 30px;
    border-radius: 6px;
    background: var(--bg-app);
    border: 1px solid var(--border-strong);
    display: flex;
    align-items: center;
    overflow: hidden;
  }

  .pw-joined:focus-within {
    border-color: var(--accent-blue);
  }

  .pw-bare-input {
    flex: 1;
    min-width: 0;
    height: 100%;
    padding: 0 10px;
    background: transparent;
    border: none;
    outline: none;
    color: var(--text-primary);
    font-size: 12.5px;
  }

  .pw-eye-btn {
    width: 32px;
    height: 100%;
    border-left: 1px solid var(--border-subtle);
    color: var(--text-secondary);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }

  .pw-eye-btn:hover,
  .pw-eye-btn.active {
    background: var(--bg-hover);
    color: var(--text-primary);
  }

  .mini-spin {
    width: 12px;
    height: 12px;
    border-radius: 50%;
    border: 1.6px solid color-mix(in srgb, var(--text-primary) 20%, transparent);
    border-top-color: var(--accent-blue);
    animation: vault-spin 0.7s linear infinite;
  }

  @keyframes vault-spin {
    to {
      transform: rotate(360deg);
    }
  }

  .vault-unlock-bar {
    padding: 10px 16px 12px;
    border-top: 1px solid var(--border-subtle);
    background: rgba(47, 109, 246, 0.06);
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .unlock-head {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: 12px;
    font-weight: 500;
    color: var(--text-primary);
  }

  .unlock-acct {
    color: var(--text-secondary);
    font-weight: 400;
  }

  .unlock-controls {
    display: flex;
    align-items: center;
    gap: 7px;
  }

  .unlock-err {
    font-size: 11.5px;
    color: var(--status-red);
  }

  .tag-chip-box {
    width: 320px;
    min-height: 32px;
    padding: 4px 7px;
    border-radius: 6px;
    background: var(--bg-app);
    border: 1px solid var(--border-strong);
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 5px;
    flex-shrink: 0;
  }

  .tag-chip-box:focus-within {
    border-color: var(--accent-blue);
  }

  .tag-chip {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    height: 21px;
    padding: 0 6px;
    border-radius: 4px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-subtle);
    color: var(--text-primary);
    font-size: 11.5px;
  }

  .tag-x {
    color: var(--text-muted);
    font-size: 12px;
    line-height: 1;
    padding: 0 1px;
  }

  .tag-x:hover {
    color: var(--text-primary);
  }

  .tag-bare-input {
    flex: 1;
    min-width: 54px;
    height: 22px;
    background: transparent;
    border: none;
    outline: none;
    color: var(--text-primary);
    font-size: 12px;
  }

  .port-row {
    display: flex;
    align-items: center;
    gap: 10px;
    width: 320px;
    flex-shrink: 0;
  }

  .port-hint {
    font-size: 11.5px;
    color: var(--text-muted);
  }

  .toggle-wrap {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .toggle-state {
    font-size: 11px;
    font-weight: 600;
    color: var(--text-secondary);
  }

  .check-row {
    cursor: pointer;
  }

  .cm-check {
    width: 16px;
    height: 16px;
    accent-color: var(--accent-blue);
    cursor: pointer;
    flex-shrink: 0;
  }

  .chev {
    color: var(--text-muted);
    font-size: 16px;
  }

  .card-foot-bar {
    display: flex;
    justify-content: flex-end;
    padding: 4px 16px 12px;
  }

  .inline-editor {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 10px 16px;
    border-top: 1px solid var(--border-subtle);
    background: var(--bg-app);
  }

  .flex-1 {
    flex: 1;
    width: auto !important;
  }

  .sm-sel {
    min-width: 105px !important;
  }

  .secret-lbl {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-size: 12px;
    color: var(--text-secondary);
    white-space: nowrap;
  }

  .mono {
    font-family: var(--font-mono);
  }

  .prop-badge {
    display: inline-block !important;
    margin-left: 6px;
    padding: 1px 6px;
    border-radius: 4px;
    background: var(--bg-elevated);
    font-size: 10px !important;
    text-transform: uppercase;
  }

  .cm-footer {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 12px 20px;
    background: var(--bg-chrome);
    border-top: 1px solid var(--border-subtle);
    flex-shrink: 0;
  }

  .foot-left,
  .foot-right {
    display: flex;
    align-items: center;
    gap: 10px;
    min-width: 0;
  }

  .foot-right {
    flex-shrink: 0;
  }

  .cm-test-btn {
    height: 31px;
    padding: 0 12px;
    border-radius: 7px;
    background: var(--bg-surface);
    border: 1px solid var(--border-strong);
    color: var(--text-primary);
    font-size: 12.5px;
    font-weight: 500;
    display: inline-flex;
    align-items: center;
    gap: 7px;
    flex-shrink: 0;
  }

  .cm-test-btn:hover:not(:disabled) {
    background: var(--bg-elevated);
  }

  .cm-test-btn:disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }

  .test-inline {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: 12.2px;
    min-width: 0;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .test-dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    flex-shrink: 0;
  }

  .test-dot.ok {
    background: var(--status-green);
    box-shadow: 0 0 6px rgba(56, 211, 153, 0.45);
  }

  .test-dot.err {
    background: var(--status-red);
  }

  .test-status.ok {
    color: var(--status-green);
    font-weight: 500;
  }

  .test-status.err {
    color: var(--status-red);
    font-weight: 500;
  }

  .test-sep,
  .test-detail {
    color: var(--text-secondary);
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .save-btn {
    min-width: 68px;
  }
</style>
