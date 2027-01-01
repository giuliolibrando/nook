<script lang="ts">
  import { NOT_ON_WINDOWS } from "../lib/protocols";
  import { focusFirstField } from "../lib/modalFocus";
  import EnvironmentField from "./EnvironmentField.svelte";
  import ManagedNote from "./ManagedNote.svelte";
  import { untrack } from "svelte";
  import { tr, trBackend, trn } from "../lib/i18n.svelte";
  import {
    checkConnectionSecret,
    createEmptyCluster,
    createEmptyConnectionDetail,
    getCluster,
    getConnectionDetail,
    revealConnectionSecret,
    testHostPort,
  } from "../lib/api";
  import { groupPaths } from "../lib/groupPaths";
  import { isCloudProtocol } from "../lib/protocol";
  import { typedAddress } from "../lib/typedAddress";
  import { store } from "../lib/stores.svelte";
  import type { ClusterDto, ClusterProbeDto, ConnectionDetailDto, GroupLoginDto } from "../lib/types";
  import { FormGuard } from "../lib/unsaved";
  import ConnAdvancedSection from "./connection/ConnAdvancedSection.svelte";
  import ConnAutomationSection from "./connection/ConnAutomationSection.svelte";
  import ConnLoggingSection from "./connection/ConnLoggingSection.svelte";
  import ConnVariablesSection from "./connection/ConnVariablesSection.svelte";
  import CloudSection from "./connection/CloudSection.svelte";
  import ClusterSection from "./connection/ClusterSection.svelte";
  import IconField from "./connection/IconField.svelte";
  import { emptyRows, withPendingRows } from "./connection/pendingRows";
  import PortForwards from "./connection/PortForwards.svelte";
  import SerialLine from "./connection/SerialLine.svelte";
  import SharedFolders from "./connection/SharedFolders.svelte";
  import PortKnock from "./connection/PortKnock.svelte";
  import SpiceOptions from "./connection/SpiceOptions.svelte";
  import WizardShell, { type TestResult } from "./connection/WizardShell.svelte";
  import NumberStepper from "./settings/NumberStepper.svelte";
  import ToggleSwitch from "./settings/ToggleSwitch.svelte";

  const PROTOCOLS = [
    { id: "ssh", label: "SSH", port: 22, get hint() { return tr("SSH, Well-Known"); } },
    { id: "sftp", label: "SFTP", port: 22, get hint() { return tr("SFTP over SSH"); } },
    { id: "mosh", label: "MOSH", port: 22, get hint() { return tr("MOSH handshake"); } },
    { id: "rdp", label: "RDP", port: 3389, get hint() { return tr("RDP, Well-Known"); } },
    { id: "vnc", label: "VNC", port: 5900, hint: "RFB / VNC" },
    { id: "spice", label: "SPICE", port: 5900, hint: "SPICE" },
    { id: "telnet", label: "Telnet", port: 23, get hint() { return tr("Telnet, Unencrypted"); } },
    { id: "winrm", label: "WinRM", port: 5985, hint: "WinRM" },
    { id: "serial", get label() { return tr("Serial"); }, port: 0, get hint() { return tr("Console Port"); } },
    // The id under which the backend stores a custom command.
    { id: "zerotrust", get label() { return tr("Custom Command"); }, port: 22, get hint() { return tr("CLI Tool"); } },
    { id: "kubernetes", label: "Kubernetes", port: 6443, get hint() { return tr("Kube API"); } },
    { id: "aws_ssm", label: "AWS Session Manager", port: 0, hint: "SSM" },
    { id: "azure_bastion", label: "Azure Bastion", port: 0, hint: "Azure" },
    { id: "gcp_iap", label: "Google Cloud IAP", port: 0, hint: "IAP" },
    { id: "web", get label() { return tr("Web"); }, port: 443, hint: "HTTPS" },
  ] as const;

  /** Windows keyboard layout ids. */
  const RDP_KEYBOARDS = [
    [0x0409, tr("English (US)")],
    [0x0809, tr("English (UK)")],
    [0x0406, tr("Danish")],
    [0x0413, tr("Dutch")],
    [0x080c, tr("French (Belgium)")],
    [0x0c0c, tr("French (Canada)")],
    [0x040c, tr("French (France)")],
    [0x0407, tr("German (Germany)")],
    [0x0807, tr("German (Switzerland)")],
    [0x0410, tr("Italian")],
    [0x0411, tr("Japanese")],
    [0x0414, tr("Norwegian")],
    [0x0415, tr("Polish")],
    [0x0416, tr("Portuguese (Brazil)")],
    [0x0816, tr("Portuguese (Portugal)")],
    [0x0419, tr("Russian")],
    [0x040a, tr("Spanish")],
    [0x041d, tr("Swedish")],
    [0x041f, tr("Turkish")],
    [0x0422, tr("Ukrainian")],
  ] as const;

  let activeSection = $state("basic");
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
      focusFirstField(() => nameInputEl);
    }
  });

  // Test Connection state
  let testing = $state(false);
  /** The last test, with the settings it was made with. */
  let outcome = $state<{ of: string; result: TestResult } | null>(null);

  // A Kubernetes cluster: a wizard of two steps in the Basic section. The other sections are the
  // settings of the sessions in its pods.
  let cluster = $state<ClusterDto | null>(null);
  let step = $state<1 | 2>(1);
  let clusterPassword = $state("");
  let clusterProbe = $state<ClusterProbeDto | null>(null);
  let probeCount = 0;

  const formTitle = $derived(
    cluster
      ? tr("{title} — Step {step} of 2", { title: cluster.id ? tr("Edit Cluster") : tr("New Connection"), step })
      : store.editingConnection?.id
        ? tr("Edit Connection")
        : store.editingConnection
          ? tr("Duplicate Connection")
          : tr("New Connection"),
  );

  /** What is typed in the rows of a section and not added yet. */
  let pending = $state(emptyRows());

  const currentProtoInfo = $derived(
    PROTOCOLS.find((p) => p.id === draft.protocol.toLowerCase()) ?? PROTOCOLS[0],
  );
  const usualPort = $derived(
    draft.protocol === "winrm" && draft.winrm_use_ssl ? 5986 : currentProtoInfo.port,
  );
  // Nothing on Windows opens a serial line yet; a connection from another computer stays as it is.
  const offered = $derived(
    PROTOCOLS.filter((p) => store.platform !== "windows" || !NOT_ON_WINDOWS.includes(p.id) || draft.protocol === p.id),
  );
  const isSerial = $derived(draft.protocol.toLowerCase() === "serial");
  const HOST_FIELDS = $derived<Record<string, [label: string, placeholder: string]>>({
    serial: [tr("Device"), store.platform === "macos" ? "/dev/cu.usbserial-0001" : "/dev/ttyUSB0"],
    kubernetes: [tr("Pod"), tr("pod name")],
    zerotrust: [tr("Command"), tr("command to run")],
    web: [tr("Host"), "https://host.local"],
  });
  const hostField = $derived(HOST_FIELDS[draft.protocol.toLowerCase()] ?? [tr("Host"), tr("hostname or IP")]);
  // A Kubernetes connection that starts a temporary pod has none to name.
  const hostMissing = $derived(
    cluster
      ? cluster.remote && !cluster.host.trim()
      : draft.protocol !== "kubernetes" && !draft.host.trim(),
  );
  /** Whether there is a server to reach: not for a device, a command or a pod. */
  const isCloud = $derived(isCloudProtocol(draft.protocol));
  /** The first field of a cloud machine that is still empty, by its label. */
  const cloudMissing = $derived.by((): string | null => {
    if (!isCloud) return null;
    if (!draft.host.trim()) return draft.protocol === "azure_bastion" ? tr("Resource ID") : tr("Instance");
    const { zone, bastion_name, resource_group, auth, ssh_key } = draft.cloud;
    if (draft.protocol === "gcp_iap") return zone.trim() ? null : tr("Zone");
    if (draft.protocol !== "azure_bastion") return null;
    if (!bastion_name.trim()) return tr("Bastion");
    if (!resource_group.trim()) return tr("Resource Group");
    return auth === "ssh_key" && !ssh_key.trim() ? tr("SSH key file") : null;
  });
  /** The name it is saved with: that of the server when none was typed. */
  const finalName = $derived(
    draft.name.trim() || (cluster ? cluster.host : draft.host).trim().replace(/^\w+:\/\/|\/+$/g, ""),
  );
  const missing = $derived.by((): string | null => {
    if (loadingDetail) return null;
    if (cloudMissing) return cloudMissing;
    if (hostMissing) return cluster ? tr("Host") : hostField[0];
    return finalName ? null : tr("Name");
  });
  const hasAddress = $derived(!isCloud && !["serial", "zerotrust", "kubernetes"].includes(draft.protocol.toLowerCase()));
  const isSshLike = $derived(["ssh", "sftp"].includes(draft.protocol.toLowerCase()));
  const usesKnock = $derived(isSshLike || draft.protocol === "mosh");
  const sortedGroups = $derived([...groupPaths(store.groups)].sort((a, b) => a[1].localeCompare(b[1])));
  const inherited = $derived(store.inheritedLogin(draft.group_id));
  const jumps = $derived(
    Boolean(
      draft.ssh_jump_host_id ||
        draft.ssh_proxy_jump?.trim() ||
        (draft.network_mode !== "direct" && inherited.ssh_jump_host_id),
    ),
  );

  function fromGroup(value: string | null, otherwise: string): string {
    return value ? tr("{value} (from the group)", { value }) : otherwise;
  }

  /** Whether a login is by key, and with no password to try. */
  const isByKey = (login: GroupLoginDto): boolean => Boolean(login.ssh_key_path) && !login.has_password;

  /** A new connection logs in as its group does, unless the user chose another way. */
  function setGroup(groupId: string | null): void {
    const had = inherited.has_password;
    const wasByKey = isByKey(inherited);
    draft.group_id = groupId;
    if (draft.id) return;
    const login = store.inheritedLogin(groupId);
    const has = login.has_password;
    if (isByKey(login) && draft.ssh_auth_method === "password") draft.ssh_auth_method = "public_key";
    else if (wasByKey && !isByKey(login) && !draft.ssh_key_path && draft.ssh_auth_method === "public_key") {
      draft.ssh_auth_method = "password";
    }
    if (has && draft.password_source === "prompt") draft.password_source = "inherit";
    else if (had && !has && draft.password_source === "inherit") draft.password_source = "prompt";
  }

  const jumpHostCandidates = $derived(
    store.connections.filter(
      (c) => c.protocol.toLowerCase() === "ssh" && c.id !== draft.id,
    ),
  );

  const nativeKeyringLabel = $derived(
    store.platform === "macos"
      ? "macOS Keychain"
      : store.platform === "windows"
        ? tr("Encrypted File (Local)")
        : tr("System Keyring (libsecret)"),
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
        label: tr("Vault ({displayLabel})", { displayLabel }),
        displayLabel,
      });
    } else {
      pushOpt({
        value: "vault:__system_keyring__",
        spec: "__system_keyring__",
        backendType: nativeKeyringType,
        label: tr("Vault ({nativeKeyringLabel})", { nativeKeyringLabel }),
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
        label: tr("Vault ({displayLabel})", { displayLabel }),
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
          label: tr("Vault ({lbl})", { lbl }),
          displayLabel: lbl,
        });
      }
      if ((vs.bitwarden_server_url || vs.bitwarden_unlocked) && !coveredTypes.has("bitwarden")) {
        pushOpt({
          value: "vault:__backend__:bitwarden",
          spec: "__backend__:bitwarden",
          backendType: "bitwarden",
          label: tr("Vault (Bitwarden)"),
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
          label: tr("Vault (KeePass KDBX)"),
          displayLabel: "KeePass KDBX",
        });
      }
      if (vs.pass_store_dir && !coveredTypes.has("pass")) {
        pushOpt({
          value: "vault:__backend__:pass",
          spec: "__backend__:pass",
          backendType: "pass",
          label: tr("Vault (pass)"),
          displayLabel: "pass",
        });
      }
      if (vs.onepassword_unlocked && !coveredTypes.has("onepassword")) {
        pushOpt({
          value: "vault:__backend__:onepassword",
          spec: "__backend__:onepassword",
          backendType: "onepassword",
          label: tr("Vault (1Password)"),
          displayLabel: "1Password",
        });
      }
      if (vs.passbolt_unlocked && !coveredTypes.has("passbolt")) {
        pushOpt({
          value: "vault:__backend__:passbolt",
          spec: "__backend__:passbolt",
          backendType: "passbolt",
          label: tr("Vault (Passbolt)"),
          displayLabel: "Passbolt",
        });
      }
      if (vs.portable_unlocked && !coveredTypes.has("portable_encrypted_file")) {
        pushOpt({
          value: "vault:__backend__:portable_encrypted_file",
          spec: "__backend__:portable_encrypted_file",
          backendType: "portable_encrypted_file",
          label: tr("Vault (Portable Encrypted File)"),
          displayLabel: tr("Portable Encrypted File"),
        });
      }
    }

    // 4. Fallback for the currently resolved connection backend (e.g. while vaultStatus loads)
    if (secretProfileId && !seenValues.has(`vault:${secretProfileId}`) && secretBackendLabel) {
      pushOpt({
        value: `vault:${secretProfileId}`,
        spec: secretProfileId,
        backendType: secretBackendId || "vault",
        label: tr("Vault ({secretBackendLabel})", { secretBackendLabel }),
        displayLabel: secretBackendLabel,
      });
    } else if (secretBackendId && !coveredTypes.has(secretBackendId) && secretBackendLabel) {
      pushOpt({
        value: `vault:__backend__:${secretBackendId}`,
        spec: `__backend__:${secretBackendId}`,
        backendType: secretBackendId,
        label: tr("Vault ({secretBackendLabel})", { secretBackendLabel }),
        displayLabel: secretBackendLabel,
      });
    }

    return opts;
  });

  const passwordSourceSelectValue = $derived.by(() => {
    const src = draft.password_source || "prompt";
    return src === "vault" ? vaultOption : src;
  });

  /** The vault of this connection, or the one a password typed now would go to. */
  const vaultOption = $derived.by(() => {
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

  const asksPassword = $derived((draft.password_source || "prompt") === "prompt");
  const vaultOptionLabel = $derived(
    vaultBackendOptions.find((o) => o.value === vaultOption)?.displayLabel ?? nativeKeyringLabel,
  );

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

  const guard = new FormGuard(() => [
    draft,
    cluster,
    pending,
    tagInput,
    // Showing the stored password does not change it.
    vaultPasswordDirty && vaultPassword,
    clusterPassword,
    clearStoredOnSave,
    secretBackendDirty,
  ]);

  /** What a test depends on: its result is no longer shown once any of it changes. */
  const tested = $derived(
    JSON.stringify([{ ...draft, name: "", icon: null, tags: [], description: null }, vaultPassword, cluster, clusterPassword]),
  );
  const testResult = $derived(outcome?.of === tested ? outcome.result : null);

  /** Changes when the form opens or closes, so that an answer for an earlier one is dropped. */
  let formId = 0;

  /** Tells later whether the form that is open now is still the one on screen. */
  function thisForm(): () => boolean {
    const mine = formId;
    return () => mine === formId;
  }

  $effect(() => {
    formId += 1;
    guard.stop();
    if (!store.connectionModalOpen) return;
    const isCurrent = thisForm();
    // A form that was closed while it saved must not leave this one waiting.
    busy = false;
    loadingDetail = false;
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
    outcome = null;
    showIconPicker = false;
    pending = emptyRows();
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
          if (!isCurrent()) return;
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
          if (!isCurrent()) return;
          store.showToast(err instanceof Error ? err.message : String(err), "error");
          close();
        })
        .finally(() => {
          if (!isCurrent()) return;
          loadingDetail = false;
          guard.start();
        });
    } else if (editing && editing.id) {
      loadingDetail = true;
      void getConnectionDetail(editing.id)
        .then((detail) => {
          if (!isCurrent()) return;
          draft = detail;
          initialSecretBackend =
            detail.secret_backend && !detail.secret_backend_off ? detail.secret_backend : null;
        })
        .catch((err: unknown) => {
          if (!isCurrent()) return;
          // Saving a partly filled form would erase the settings it could not load.
          store.showToast(
            tr("Could not open \"{name}\": {error}", { name: editing.name, error: err instanceof Error ? err.message : String(err) }),
            "error",
          );
          close();
        })
        .finally(() => {
          if (!isCurrent()) return;
          loadingDetail = false;
          guard.start();
        });

      void checkConnectionSecret(editing.id)
        .then((info) => {
          if (!isCurrent()) return;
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
          if (!isCurrent()) return;
          draft = { ...detail, id: null, name: editing.name };
        })
        .catch((err) => {
          if (!isCurrent()) return;
          store.showToast(err instanceof Error ? err.message : String(err), "error");
          close();
        })
        .finally(() => {
          if (!isCurrent()) return;
          loadingDetail = false;
          guard.start();
        });
    } else {
      const init = store.newConnectionInitialProtocol;
      const inGroup = store.newConnectionInitialGroupId;
      // The form must not start again when the groups change while it is open.
      const groupLogin = untrack(() => store.inheritedLogin(inGroup));
      draft = {
        ...createEmptyConnectionDetail(init?.id ?? "ssh", init?.port ?? 22),
        group_id: inGroup,
        password_source: groupLogin.has_password ? "inherit" : "prompt",
        ...(isByKey(groupLogin) ? { ssh_auth_method: "public_key" } : {}),
      };
      if (init?.id === "kubernetes") cluster = createEmptyCluster();
      guard.start();
    }
  });

  /** The cluster as the form says it now. */
  function clusterInput(): ClusterDto | null {
    if (!cluster) return null;
    const session = $state.snapshot(draft);
    session.local_variables = session.local_variables.filter((v) => v.name.trim() || v.value);
    return {
      ...$state.snapshot(cluster),
      name: finalName,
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
    const of = tested;
    if (hostMissing) {
      outcome = { of, result: { ok: false, status: tr("Missing host"), detail: tr("Enter a host or IP first") } };
      return;
    }
    probeCount += 1;
    const mine = probeCount;
    testing = true;
    if (!quiet) outcome = null;
    try {
      const found = await store.probeCluster(input, clusterPassword || null, contextsOnly);
      if (mine !== probeCount) return;
      if (!found) return;
      clusterProbe = found;
      if (!quiet) {
        const result = found.error
          ? { ok: false, status: tr("Failed"), detail: trBackend(found.error) }
          : {
              ok: true,
              status: tr("Connection successful"),
              detail: trn(found.namespaces.length, "{n} namespace", "{n} namespaces"),
            };
        outcome = { of, result };
      }
    } catch (err) {
      if (mine !== probeCount) return;
      const error = err instanceof Error ? err.message : String(err);
      clusterProbe = { contexts: [], current_context: null, namespaces: [], error };
      if (!quiet) outcome = { of, result: { ok: false, status: tr("Failed"), detail: error } };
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
    const unfinished = addPendingRows();
    const input = clusterInput();
    if (unfinished || !input) {
      store.showToast(tr("{missing}, or clear it, before saving", { missing: unfinished ?? "" }), "error");
      return;
    }
    busy = true;
    const password = input.remote && input.auth === "password" ? clusterPassword : "";
    const isCurrent = thisForm();
    const saved = await store.persistCluster(input, password || null);
    if (!isCurrent()) return;
    if (saved) {
      clusterPassword = "";
      close();
    }
    // It was saved without its password: saving again must not make another one.
    else if (cluster && input.id) cluster.id = input.id;
    busy = false;
  }

  function onProtocolChange(nextProto: string): void {
    const prevDefault = usualPort;
    const nextInfo = PROTOCOLS.find((p) => p.id === nextProto);
    draft.protocol = nextProto;
    if (!store.editingConnection) {
      cluster = nextProto === "kubernetes" ? createEmptyCluster() : null;
      outcome = null;
    }
    if (nextInfo && (!draft.id || draft.port === prevDefault)) {
      draft.port = nextInfo.port;
    }
  }

  /** An address that says more than the host goes into the fields it is about. */
  function spreadAddress(): void {
    const typed = hasAddress && draft.protocol !== "web" ? typedAddress(draft.host) : null;
    if (!typed) return;
    if (typed.protocol && typed.protocol !== draft.protocol) {
      // `ssh` is also how the server of SFTP and Mosh is written.
      const isSame = typed.protocol === "ssh" && ["sftp", "mosh"].includes(draft.protocol);
      if (draft.id && !isSame) return;
      if (!isSame) onProtocolChange(typed.protocol);
    }
    draft.host = typed.host;
    if (typed.port) draft.port = typed.port;
    if (typed.user) draft.username = typed.user;
  }

  /** Goes over to the usual port of HTTPS or HTTP, unless the port is one of the user's own. */
  function setWinrmSsl(on: boolean): void {
    draft.winrm_use_ssl = on;
    if (Number(draft.port) === (on ? 5985 : 5986)) draft.port = on ? 5986 : 5985;
  }

  function swapProxyFields(): void {
    const tmp = draft.ssh_proxy_jump;
    draft.ssh_proxy_jump = draft.ssh_proxy_command;
    draft.ssh_proxy_command = tmp;
  }

  /** Adds the rows that were typed but not added; returns what one of them still needs. */
  function addPendingRows(): string | null {
    const added = withPendingRows(draft, pending);
    if (typeof added === "string") return added;
    [draft, pending] = added;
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
        tr("Save changes first to view the password stored in {selectedBackendDisplayLabel}", { selectedBackendDisplayLabel }),
      );
      return;
    }

    const isCurrent = thisForm();
    revealingSecret = true;
    unlockError = null;
    try {
      const res = await revealConnectionSecret(draft.id);
      if (!isCurrent()) return;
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
        store.showToast(tr("No password stored in {backend_label} for this connection", { backend_label: res.backend_label || tr("Vault") }));
      }
    } catch (err) {
      if (isCurrent()) store.showToast(err instanceof Error ? err.message : String(err), "error");
    } finally {
      if (isCurrent()) revealingSecret = false;
    }
  }

  async function submitUnlockAndReveal(): Promise<void> {
    if (!draft.id || !unlockMasterSecret.trim() || revealingSecret) return;
    const isCurrent = thisForm();
    revealingSecret = true;
    unlockError = null;
    try {
      const res = await revealConnectionSecret(draft.id, unlockMasterSecret);
      if (!isCurrent()) return;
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
            tr("{backend_label} unlocked — no password stored for this connection", { backend_label: res.backend_label || tr("Vault") }),
          );
        }
      }
    } catch (err) {
      if (isCurrent()) unlockError = err instanceof Error ? err.message : String(err);
    } finally {
      if (isCurrent()) revealingSecret = false;
    }
  }

  async function handleTestConnection(): Promise<void> {
    if (testing) return;
    if (cluster) {
      await probeCluster(false, false);
      return;
    }
    const of = tested;
    const host = draft.host.trim();
    const port = Number(draft.port) || 22;
    if (!host) {
      outcome = { of, result: { ok: false, status: tr("Missing host"), detail: tr("Enter a host or IP first") } };
      return;
    }
    const isCurrent = thisForm();
    testing = true;
    outcome = null;
    try {
      const sequence = usesKnock ? (draft.port_knock_sequence?.trim() ?? "") : "";
      const res = await testHostPort(
        host,
        port,
        sequence
          ? { sequence, delay_ms: draft.port_knock_delay_ms, settle_ms: draft.port_knock_settle_ms }
          : null,
      );
      if (!isCurrent()) return;
      if (res.online) {
        const latency = res.latency_ms !== null && res.latency_ms !== undefined ? tr(" ({latency_ms} ms)", { latency_ms: res.latency_ms }) : "";
        const address = `${res.host}:${res.port}${latency}`;
        const result =
          draft.protocol === "web"
            ? { ok: true, status: tr("Reachable"), detail: address }
            : {
                ok: true,
                partial: true,
                status: tr("The port answers"),
                detail: `${address} · ${tr("User name and password have not been tried.")}`,
              };
        outcome = { of, result };
      } else {
        outcome = { of, result: { ok: false, status: tr("Unreachable"), detail: trBackend(res.message) || `${host}:${port}` } };
      }
    } catch (err) {
      if (!isCurrent()) return;
      const detail = err instanceof Error ? err.message : String(err);
      outcome = { of, result: { ok: false, status: tr("Unreachable"), detail } };
    } finally {
      if (isCurrent()) testing = false;
    }
  }

  async function submit(e: Event): Promise<void> {
    e.preventDefault();
    if (missing || busy) return;
    if (cluster) {
      await submitCluster();
      return;
    }
    commitTagInput();
    const unfinished = addPendingRows();
    if (unfinished) {
      store.showToast(tr("{missing}, or clear it, before saving", { missing: unfinished }), "error");
      return;
    }
    const isCurrent = thisForm();
    busy = true;
    const newSecret =
      draft.password_source === "vault" && vaultPasswordDirty && vaultPassword.length > 0
        ? vaultPassword
        : undefined;
    const clearSecret = clearStoredOnSave && !newSecret && !secretBackendChanged;
    const payload: ConnectionDetailDto = {
      ...draft,
      name: finalName,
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
    // Another form may be open by now, with what was typed in it.
    if (!isCurrent()) return;
    if (ok) {
      vaultPassword = "";
      vaultPasswordDirty = false;
      showVaultPassword = false;
      close();
    } else if (payload.id && !draft.id) {
      // It is saved without its password: trying again must not add it a second time.
      draft.id = payload.id;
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
    else if (busy) close();
    else void guard.leave(draft.name.trim() || formTitle, close);
  }
</script>

<svelte:window onkeydown={handleKeydown} />

{#if store.connectionModalOpen}
  <WizardShell
    title={formTitle}
    subtitle={store.editingConnection && !store.editingConnection.id && draft.password_source === "vault"
      ? tr("The password stored for the original is not copied. Enter it again to store it for the copy.")
      : cluster && step === 2
        ? tr("Configure authentication, environment variables, and advanced options")
        : tr("Configure detailed settings, endpoints, and automation for this host")}
    sections={[
      { id: "basic", label: tr("Basic") },
      { id: "protocol", label: tr("Protocol ({label})", { label: currentProtoInfo.label }) },
      { id: "variables", label: tr("Variables & Data") },
      { id: "logging", label: tr("Logging") },
      { id: "automation", label: tr("Automation") },
      { id: "advanced", label: tr("Advanced") },
    ]}
    bind:active={activeSection}
    {testing}
    testDisabled={cluster ? hostMissing : !draft.host.trim() || !hasAddress}
    {testResult}
    {missing}
    ontest={() => void handleTestConnection()}
    onsubmit={submit}
    onclose={close}
  >
      {#if loadingDetail}
        <div class="cm-empty-well">{tr("Loading connection details…")}</div>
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
          <div class="cm-card-title">{tr("Identity")}</div>

          <div class="cm-row">
            <div class="cm-meta">
              <strong>{tr("Name")}</strong>
              {#if !draft.name.trim() && finalName}
                <span>{tr("Left empty, it is called {name}", { name: finalName })}</span>
              {/if}
            </div>
            <input
              bind:this={nameInputEl}
              type="text"
              class="cm-input lg"
              aria-label={tr("Connection name")}
              placeholder={finalName || tr("Connection name")}
              bind:value={draft.name}
            />
          </div>

          <div class="cm-row">
            <div class="cm-meta"><strong>{tr("Icon")}</strong></div>
            <IconField
                bind:value={draft.icon}
                bind:pickerOpen={showIconPicker}
                fallback={cluster ? "fa-solid fa-dharmachakra" : "fa-solid fa-server"}
              />
          </div>

          <div class="cm-row">
            <div class="cm-meta"><strong>{tr("Protocol")}</strong></div>
            <select
              aria-label={tr("Protocol")}
              class="cm-select lg"
              value={draft.protocol}
              disabled={Boolean(cluster?.id)}
              onchange={(e) => onProtocolChange(e.currentTarget.value)}
            >
              {#each offered as p (p.id)}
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
        {:else if isCloud}
          <CloudSection bind:draft />
        {:else}
        <div class="cm-card">
          <div class="cm-card-title">{tr("Connection")}</div>

          <div class="cm-row">
            <div class="cm-meta"><strong>{hostField[0]}</strong></div>
            <input
              type="text"
              class="cm-input lg"
              aria-label={hostField[0]}
              placeholder={hostField[1]}
              bind:value={draft.host}
              onchange={spreadAddress}
              onpaste={() => setTimeout(spreadAddress)}
              required={draft.protocol !== "kubernetes"}
            />
          </div>

          {#if !isSerial}
            <div class="cm-row">
              <div class="cm-meta"><strong>{tr("Port")}</strong></div>
              <div class="port-row">
                <NumberStepper bind:value={draft.port} min={0} max={65535} />
                <span class="port-hint">
                  {usualPort > 0 && Number(draft.port) !== usualPort
                    ? tr("Custom Port")
                    : currentProtoInfo.hint}
                </span>
              </div>
            </div>
          {/if}
        </div>

        {#if !isSerial && !isCloud}
          <div class="cm-card">
            <div class="cm-card-title">{tr("Authentication")}</div>

            <div class="cm-row">
              <div class="cm-meta"><strong>{tr("Username")}</strong></div>
              <input
                aria-label={tr("Username")}
                type="text"
                class="cm-input lg"
                placeholder={fromGroup(inherited.username, tr("(system default)"))}
                value={draft.username ?? ""}
                oninput={(e) => (draft.username = e.currentTarget.value)}
              />
            </div>

            {#if draft.protocol === "rdp" || draft.protocol === "winrm"}
              <div class="cm-row">
                <div class="cm-meta"><strong>{tr("Domain")}</strong></div>
                <input
                  aria-label={tr("Domain")}
                  type="text"
                  class="cm-input lg"
                  placeholder={fromGroup(inherited.domain, tr("CORP (optional)"))}
                  value={draft.domain ?? ""}
                  oninput={(e) => (draft.domain = e.currentTarget.value)}
                />
              </div>
            {/if}

            {#if draft.password_source === "vault" || (asksPassword && store.settings.policy.saving_passwords)}
              <div class="cm-row">
                <div class="cm-meta">
                  <strong>{asksPassword ? tr("Password") : tr("Vault Password")}</strong>
                  <span>
                    {#if asksPassword}
                      {tr("Asked for when you connect. Type it here to keep it in {vault}", { vault: vaultOptionLabel })}
                    {:else if vaultNeedsUnlock && !secretBackendChanged}
                      {tr("{selectedBackendDisplayLabel} is locked · Click eye to unlock & reveal", { selectedBackendDisplayLabel })}
                    {:else if clearStoredOnSave && !vaultPassword && !secretBackendChanged}
                      {tr("Will be removed from {selectedBackendDisplayLabel} when you save", { selectedBackendDisplayLabel })}
                    {:else if hasStoredSecret && !secretBackendChanged}
                      {tr("Stored securely in {selectedBackendDisplayLabel} · Click eye to reveal or type to replace", { selectedBackendDisplayLabel })}
                    {:else if !store.settings.policy.saving_passwords}
                      {tr("Your organization does not allow passwords to be saved.")}
                    {:else}
                      {tr("Will be stored securely in {selectedBackendDisplayLabel} · Enter password to save", { selectedBackendDisplayLabel })}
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
                        : tr("Enter password…")}
                      aria-label={asksPassword ? tr("Password") : tr("Vault Password")}
                      autocomplete="off"
                      disabled={!store.settings.policy.saving_passwords}
                      value={vaultPassword}
                      oninput={(e) => {
                        const typed = e.currentTarget.value;
                        if (asksPassword) onPasswordSourceChange(vaultOption);
                        vaultPassword = typed;
                        vaultPasswordDirty = true;
                      }}
                    />
                    {#if !asksPassword}
                    <button
                      type="button"
                      class={["pw-eye-btn", showVaultPassword && "active"]}
                      disabled={revealingSecret}
                      title={revealingSecret
                        ? tr("Loading from Vault…")
                        : showVaultPassword
                          ? tr("Hide password")
                          : vaultNeedsUnlock && !secretBackendChanged
                            ? tr("Unlock {selectedBackendDisplayLabel} & show password", { selectedBackendDisplayLabel })
                            : tr("Show password from Vault")}
                      aria-label={showVaultPassword ? tr("Hide password") : tr("Show password")}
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
                    {/if}
                  </div>
                  {#if clearStoredOnSave && !vaultPassword && !secretBackendChanged}
                    <button
                      type="button"
                      class="cm-btn-sec"
                      onclick={() => (clearStoredOnSave = false)}
                    >
                      {tr("Keep")}
                    </button>
                  {:else if (hasStoredSecret && !secretBackendChanged) || vaultPassword}
                    <button
                      type="button"
                      class="cm-btn-sec"
                      onclick={clearPassword}
                    >
                      {tr("Clear")}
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
                      {tr("Unlock {selectedBackendDisplayLabel}", { selectedBackendDisplayLabel })}
                      {#if secretAccountHint}
                        <span class="unlock-acct">({secretAccountHint})</span>
                      {/if}
                      {tr("to view this password")}
                    </span>
                  </div>
                  <div class="unlock-controls">
                    <input
                      type="password"
                      class="cm-input flex-1"
                      placeholder={tr("Enter {selectedBackendDisplayLabel} master password…", { selectedBackendDisplayLabel })}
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
                      {revealingSecret ? tr("Unlocking…") : tr("Unlock & Reveal")}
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
                      {tr("Cancel")}
                    </button>
                  </div>
                  {#if unlockError}
                    <div class="unlock-err">{unlockError}</div>
                  {/if}
                </div>
              {/if}
            {/if}

            <div class="cm-row">
              <div class="cm-meta"><strong>{tr("Password Source")}</strong></div>
              <select
                class="cm-select lg"
                aria-label={tr("Password Source")}
                value={passwordSourceSelectValue}
                onchange={(e) => onPasswordSourceChange(e.currentTarget.value)}
              >
                <option value="prompt">{tr("Prompt")}</option>
                {#each vaultBackendOptions as opt (opt.value)}
                  <option value={opt.value}>{opt.label}</option>
                {/each}
                <option value="inherit">{tr("Inherit (from group)")}</option>
                <option value="none">{tr("None (SSH key / agent)")}</option>
              </select>
            </div>
          </div>
        {/if}

        {/if}

        {#if !cluster}
        <div class="cm-card">
          <div class="cm-card-title">{tr("Organization")}</div>

          <div class="cm-row">
            <div class="cm-meta"><strong>{tr("Tags")}</strong></div>
            <div class="tag-chip-box">
              {#each draft.tags as tag (tag)}
                <span class="tag-chip">
                  <span>{tag}</span>
                  <button
                    type="button"
                    class="tag-x"
                    aria-label={tr("Remove tag {tag}", { tag })}
                    onclick={() => removeTag(tag)}
                  >
                    ×
                  </button>
                </span>
              {/each}
              <input
                aria-label={tr("Tags")}
                type="text"
                class="tag-bare-input"
                placeholder={draft.tags.length === 0 ? tr("Add tags…") : ""}
                bind:value={tagInput}
                onkeydown={handleTagKeydown}
                onblur={commitTagInput}
              />
            </div>
          </div>

          <div class="cm-row">
            <div class="cm-meta"><strong>{tr("Group")}</strong></div>
            <select
              aria-label={tr("Group")}
              class="cm-select lg"
              value={draft.group_id ?? ""}
              onchange={(e) => setGroup(e.currentTarget.value || null)}
            >
              <option value="">{tr("(Root)")}</option>
              {#each sortedGroups as [id, path] (id)}
                <option value={id}>{path}</option>
              {/each}
            </select>
          </div>

          <div class="cm-row">
            <div class="cm-meta">
              <strong>{tr("Environment")}</strong>
              <span>{tr("In protected environments Nook asks before it pastes several lines, runs scripts or broadcasts")}</span>
            </div>
            <EnvironmentField bind:value={draft.environment} groupId={draft.group_id} />
          </div>
        </div>
        {/if}
      {:else if activeSection === "protocol"}
        {#if isSshLike}
          <div class="cm-card">
            <div class="cm-card-title">{tr("Authentication")}</div>

            <div class="cm-row">
              <div class="cm-meta">
                <strong>{tr("Method")}</strong>
                <span>{tr("How to authenticate with the server")}</span>
              </div>
              <select aria-label={tr("Method")} class="cm-select" bind:value={draft.ssh_auth_method}>
                <option value="password">{tr("Password")}</option>
                <option value="public_key">{tr("Public Key")}</option>
                <option value="agent">{tr("SSH Agent")}</option>
                <option value="keyboard_interactive">{tr("Interactive")}</option>
                <option value="security_key">{tr("Security Key (FIDO2)")}</option>
              </select>
            </div>

            {#if draft.ssh_auth_method === "public_key" || draft.ssh_key_path}
              <div class="cm-row">
                <div class="cm-meta">
                  <strong>{tr("Identity File")}</strong>
                  <span>{tr("Private key path (-i)")}</span>
                </div>
                <input
                  aria-label={tr("Identity File")}
                  type="text"
                  class="cm-input"
                  placeholder={fromGroup(inherited.ssh_key_path, "~/.ssh/id_ed25519")}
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
                <strong>{tr("Set Up Key Authentication…")}</strong>
                <span>
                  {draft.id
                    ? tr("Install your SSH public key on this host with ssh-copy-id")
                    : tr("Available after the connection is saved")}
                </span>
              </div>
              <span class="chev">›</span>
            </button>
          </div>

          <div class="cm-card">
            <div class="cm-card-title">{tr("Connection & Routing")}</div>

            <div class="cm-row">
              <div class="cm-meta">
                <strong>{tr("Jump Host")}</strong>
                <span>{tr("Connect via another SSH connection")}</span>
              </div>
              <select
                aria-label={tr("Jump Host")}
                class="cm-select"
                value={draft.ssh_jump_host_id ?? ""}
                onchange={(e) => (draft.ssh_jump_host_id = e.currentTarget.value || null)}
              >
                <option value="">
                  {fromGroup(
                    draft.network_mode === "direct"
                      ? null
                      : (store.connections.find((c) => c.id === inherited.ssh_jump_host_id)?.name ?? null),
                    tr("(None)"),
                  )}
                </option>
                {#each jumpHostCandidates as jh (jh.id)}
                  <option value={jh.id}>{jh.name} ({jh.host})</option>
                {/each}
              </select>
            </div>

            <div class="cm-row">
              <div class="cm-meta">
                <strong>{tr("ProxyJump")}</strong>
                <span>{tr("Jump host for tunneling (-J)")}</span>
              </div>
              <input
                aria-label={tr("ProxyJump")}
                type="text"
                class="cm-input"
                placeholder="user@jumphost"
                value={draft.ssh_proxy_jump ?? ""}
                oninput={(e) => (draft.ssh_proxy_jump = e.currentTarget.value)}
              />
            </div>

            <div class="cm-row">
              <div class="cm-meta">
                <strong>{tr("ProxyCommand")}</strong>
                <span>{tr("Custom proxy command (e.g., for .onion hosts)")}</span>
              </div>
              <div class="input-with-btn">
                <input
                  aria-label={tr("ProxyCommand")}
                  type="text"
                  class="cm-input"
                  placeholder={tr("ncat --proxy …")}
                  value={draft.ssh_proxy_command ?? ""}
                  oninput={(e) => (draft.ssh_proxy_command = e.currentTarget.value)}
                />
                <button
                  type="button"
                  class="cm-ico-btn"
                  title={tr("Swap ProxyJump and ProxyCommand")}
                  onclick={swapProxyFields}
                >
                  ⇄
                </button>
              </div>
            </div>
            <PortKnock bind:draft {jumps} />

            <label class="cm-row check-row">
              <div class="cm-meta">
                <strong>{tr("Use Only Specified Key")}</strong>
                <span>{tr("Prevents trying other keys (IdentitiesOnly)")}</span>
              </div>
              <input type="checkbox" class="cm-check" bind:checked={draft.ssh_identities_only} />
            </label>

            <label class="cm-row check-row">
              <div class="cm-meta">
                <strong>{tr("Connection Multiplexing")}</strong>
                <span>{tr("Reuse connections (ControlMaster)")}</span>
              </div>
              <input type="checkbox" class="cm-check" bind:checked={draft.ssh_use_control_master} />
            </label>

            <div class="cm-row">
              <div class="cm-meta">
                <strong>{tr("Keep-Alive Interval")}</strong>
                <span>{tr("Seconds between keep-alive packets (0 = disabled)")}</span>
              </div>
              <NumberStepper bind:value={draft.ssh_keep_alive_interval} min={0} max={300} step={5} />
            </div>

            <div class="cm-row">
              <div class="cm-meta">
                <strong>{tr("Keep-Alive Count")}</strong>
                <span>{tr("Disconnect after this many unanswered packets")}</span>
              </div>
              <NumberStepper bind:value={draft.ssh_keep_alive_count_max} min={1} max={30} />
            </div>

            <div class="cm-row">
              <div class="cm-meta">
                <strong>{tr("Startup Command")}</strong>
                <span>{tr("Optional command executed after connecting")}</span>
              </div>
              <input
                aria-label={tr("Startup Command")}
                type="text"
                class="cm-input"
                placeholder={tr("tmux attach || tmux")}
                value={draft.ssh_startup_command ?? ""}
                oninput={(e) => (draft.ssh_startup_command = e.currentTarget.value)}
              />
            </div>
          </div>

          <div class="cm-card">
            <div class="cm-card-title">{tr("Session Forwarding")}</div>

            <label class="cm-row check-row">
              <div class="cm-meta">
                <strong>{tr("Agent Forwarding")}</strong>
                <span>{tr("Forward SSH agent to remote host (-A)")}</span>
              </div>
              <input type="checkbox" class="cm-check" bind:checked={draft.ssh_agent_forwarding} />
            </label>

            <label class="cm-row check-row">
              <div class="cm-meta">
                <strong>{tr("X11 Forwarding")}</strong>
                <span>{tr("Forward X11 display to local host (-X)")}</span>
              </div>
              <input type="checkbox" class="cm-check" bind:checked={draft.ssh_x11_forwarding} />
            </label>

            <label class="cm-row check-row">
              <div class="cm-meta">
                <strong>{tr("Compression")}</strong>
                <span>{tr("Enable compression for slow connections (-C)")}</span>
              </div>
              <input type="checkbox" class="cm-check" bind:checked={draft.ssh_compression} />
            </label>

            <label class="cm-row check-row">
              <div class="cm-meta">
                <strong>{tr("Verbose")}</strong>
                <span>{tr("Show SSH debug output for troubleshooting (-v)")}</span>
              </div>
              <input type="checkbox" class="cm-check" bind:checked={draft.ssh_verbose} />
            </label>

            <label class="cm-row check-row">
              <div class="cm-meta">
                <strong>{tr("Multipath TCP")}</strong>
                <span>{tr("Use multiple network paths")}</span>
              </div>
              <input type="checkbox" class="cm-check" bind:checked={draft.ssh_mptcp} />
            </label>
          </div>

          {#if draft.protocol === "ssh"}
            <PortForwards bind:draft />
          {/if}
        {:else if draft.protocol === "rdp" || draft.protocol === "vnc"}
          <div class="cm-card">
            <div class="cm-card-title">{tr("{label} Options", { label: currentProtoInfo.label })}</div>

            {#if draft.protocol === "rdp"}
              <div class="cm-row">
                <div class="cm-meta">
                  <strong>{tr("Ignore TLS Certificate")}</strong>
                  <span>{tr("Accept self-signed RDP server certificates")}</span>
                  <ManagedNote when={!store.settings.policy.ignoring_certificates} />
                </div>
                <ToggleSwitch bind:checked={draft.rdp_ignore_cert} disabled={!store.settings.policy.ignoring_certificates} />
              </div>
              <div class="cm-row">
                <div class="cm-meta">
                  <strong>{tr("Disable NLA / CredSSP")}</strong>
                  <span>{tr("Use legacy TLS security instead of Network Level Auth")}</span>
                </div>
                <ToggleSwitch bind:checked={draft.rdp_disable_nla} />
              </div>
              <div class="cm-row">
                <div class="cm-meta">
                  <strong>{tr("Keyboard Layout")}</strong>
                  <span>{tr("Choose the layout of your keyboard, as set on the remote computer")}</span>
                </div>
                <select
                  class="cm-select"
                  aria-label={tr("Keyboard Layout")}
                  value={draft.rdp_keyboard_layout ?? ""}
                  onchange={(e) =>
                    (draft.rdp_keyboard_layout = Number(e.currentTarget.value) || null)}
                >
                  <option value="">{tr("Default (English US)")}</option>
                  {#each RDP_KEYBOARDS as [id, label] (id)}
                    <option value={id}>{label}</option>
                  {/each}
                  {#if draft.rdp_keyboard_layout && !RDP_KEYBOARDS.some(([id]) => id === draft.rdp_keyboard_layout)}
                    <option value={draft.rdp_keyboard_layout}>
                      {tr("Other (0x{value})", { value: draft.rdp_keyboard_layout.toString(16).padStart(4, "0") })}
                    </option>
                  {/if}
                </select>
              </div>
            {/if}

            {#if draft.protocol === "vnc"}
              <div class="cm-empty-well">
                {tr("VNC does not prove which computer answers, and many servers do not encrypt the session. On a network you do not trust, forward its port with an SSH connection and connect to 127.0.0.1.")}
              </div>
              <div class="cm-row">
                <div class="cm-meta">
                  <strong>{tr("Scale to Fit")}</strong>
                  <span>{tr("Fit remote framebuffer to window size")}</span>
                </div>
                <ToggleSwitch bind:checked={draft.vnc_scaling} />
              </div>
            {/if}

            <div class="cm-row">
              <div class="cm-meta">
                <strong>{tr("View Only")}</strong>
                <span>{tr("Disable mouse and keyboard input to remote desktop")}</span>
              </div>
              <ToggleSwitch bind:checked={draft.view_only} />
            </div>

            {#if draft.protocol === "rdp"}
              <div class="cm-row">
                <div class="cm-meta">
                  <strong>{tr("Picture Quality")}</strong>
                  <span>{tr("Choose Speed on a slow network")}</span>
                </div>
                <select class="cm-select" aria-label={tr("Picture Quality")} bind:value={draft.rdp_performance}>
                  <option value="quality">{tr("Quality")}</option>
                  <option value="balanced">{tr("Balanced")}</option>
                  <option value="speed">{tr("Speed")}</option>
                </select>
              </div>
              <div class="cm-row">
                <div class="cm-meta">
                  <strong>{tr("Clipboard")}</strong>
                  <span>{tr("Which way copied text and files can go")}</span>
                </div>
                <select class="cm-select" aria-label={tr("Clipboard")} bind:value={draft.rdp_clipboard}>
                  <option value="both">{tr("Both ways")}</option>
                  <option value="remote_to_local">{tr("Only from the remote computer")}</option>
                  <option value="local_to_remote">{tr("Only to the remote computer")}</option>
                  <option value="off">{tr("Off")}</option>
                </select>
              </div>
              <div class="cm-row">
                <div class="cm-meta">
                  <strong>{tr("Admin Session")}</strong>
                  <span>{tr("Manage a Remote Desktop server without using one of its licenses, like mstsc /admin")}</span>
                </div>
                <ToggleSwitch bind:checked={draft.rdp_admin_session} ariaLabel={tr("Admin Session")} />
              </div>
              <div class="cm-row">
                <div class="cm-meta">
                  <strong>{tr("Play Sound")}</strong>
                  <span>{tr("Hear the remote computer on this one")}</span>
                </div>
                <ToggleSwitch bind:checked={draft.rdp_audio} ariaLabel={tr("Play Sound")} />
              </div>
            {/if}
          </div>

          {#if draft.protocol === "rdp"}
            <SharedFolders bind:draft />
          {/if}
        {:else if draft.protocol === "spice"}
          <SpiceOptions bind:draft />
        {:else if isSerial}
          <SerialLine bind:draft />
        {:else if isCloud}
          <CloudSection bind:draft />
        {:else if draft.protocol === "winrm"}
          <div class="cm-card">
            <div class="cm-card-title">{tr("{label} Options", { label: currentProtoInfo.label })}</div>
            <div class="cm-row">
              <div class="cm-meta">
                <strong>{tr("Use HTTPS")}</strong>
                <span>
                  {store.platform === "windows"
                    ? tr("Encrypts the connection, usually on port 5986. Windows checks the certificate of the server.")
                    : tr("Encrypts the connection, usually on port 5986. The certificate of the server is not checked: on a network you do not trust, forward its port with an SSH connection and connect to 127.0.0.1.")}
                </span>
              </div>
              <ToggleSwitch
                checked={draft.winrm_use_ssl}
                onchange={setWinrmSsl}
                ariaLabel={tr("Use HTTPS")}
              />
            </div>
            <!-- The client of the other systems never checks it. -->
            {#if store.platform === "windows" && draft.winrm_use_ssl}
              <div class="cm-row">
                <div class="cm-meta">
                  <strong>{tr("Ignore TLS Certificate")}</strong>
                  <span>{tr("Accept a self-signed certificate, or one for another name. Somebody in between could then pass for the server: use it only on a network you trust.")}</span>
                  <ManagedNote when={!store.settings.policy.ignoring_certificates} />
                </div>
                <ToggleSwitch
                  bind:checked={draft.winrm_ignore_cert}
                  disabled={!store.settings.policy.ignoring_certificates}
                  ariaLabel={tr("Ignore TLS Certificate")}
                />
              </div>
            {/if}
          </div>
        {:else if draft.protocol === "mosh"}
          <div class="cm-card">
            <div class="cm-card-title">{tr("{label} Options", { label: currentProtoInfo.label })}</div>
            <PortKnock bind:draft />
          </div>
        {:else}
          <div class="cm-card">
            <div class="cm-card-title">{tr("{label} Options", { label: currentProtoInfo.label })}</div>
            <div class="cm-empty-well">
              {tr("Standard {label} defaults will be used. Customize host, port, and credentials in Basic.", { label: currentProtoInfo.label })}
            </div>
          </div>
        {/if}
      {:else if activeSection === "variables"}
        <ConnVariablesSection bind:draft bind:pending />
      {:else if activeSection === "logging"}
        <ConnLoggingSection bind:draft />
      {:else if activeSection === "automation"}
        <ConnAutomationSection bind:draft />
      {:else}
        <ConnAdvancedSection bind:draft bind:pending={pending.rule} />
        {#if !cluster && !isCloud && !isSerial}
          <div class="cm-card">
            <div class="cm-card-title">{tr("Connection & Routing")}</div>
            <div class="cm-row">
              <div class="cm-meta">
                <strong>{tr("Network Mode")}</strong>
                <span>{tr("Direct ignores a jump host inherited from a group or globally")}</span>
              </div>
              <select aria-label={tr("Network Mode")} class="cm-select" bind:value={draft.network_mode}>
                <option value="inherit">{tr("Inherit")}</option>
                <option value="direct">{tr("Direct")}</option>
              </select>
            </div>
          {#if isSshLike}
            <div class="cm-row">
              <div class="cm-meta">
                <strong>{tr("Offer as Jump Host")}</strong>
                <span>{tr("List this connection when choosing a jump host for other connections")}</span>
              </div>
              <div class="toggle-wrap">
                <span class="toggle-state">{draft.offer_as_jump_host ? "ON" : "OFF"}</span>
                <ToggleSwitch bind:checked={draft.offer_as_jump_host} ariaLabel={tr("Offer as Jump Host")} />
              </div>
            </div>
          {/if}
          </div>
        {/if}
      {/if}

    {#snippet actions()}
      {#if cluster && step === 2}
        <button type="button" class="cm-btn-sec" onclick={() => { step = 1; activeSection = "basic"; }}>
          {tr("‹ Back")}
        </button>
      {/if}
      <button
        type="submit"
        class="cm-btn-blue save-btn"
        disabled={busy || missing !== null}
      >
        {busy ? tr("Saving…") : !cluster ? tr("Save") : step === 1 ? tr("Next ›") : tr("Finish")}
      </button>
    {/snippet}
  </WizardShell>
{/if}

<style>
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

  .flex-1 {
    flex: 1;
    width: auto !important;
  }

  .save-btn {
    min-width: 68px;
  }
</style>
