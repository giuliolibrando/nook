import { appLock } from "./appLock.svelte";
import { searchable } from "./searchText";
import type { SectionId } from "./settingsSearch";
import {
  DEFAULT_SETTINGS,
  acceptSshHostKey,
  applySshConfigImport,
  cancelLaunch,
  checkAppUpdate,
  checkConnectionOnline,
  containerAction,
  wakeConnection,
  checkConnectionSecret,
  checkGroupVault,
  checkConnectionHostKeys,
  checkQuickConnectHostKey,
  clearHistory,
  closeDesktopSession,
  closePty,
  copyConnectionPasswordNative,
  copyTextNative,
  createGroup,
  deleteConnections,
  deleteGroup,
  deleteScript,
  deleteSnippet,
  deleteVaultProfile,
  duplicateConnection,
  duplicateConnectionRange,
  exportTextFile,
  getConnectionCommandPreview,
  getHistory,
  getInventory,
  getScripts,
  getSettings,
  getSnippets,
  getStartupProblem,
  getVaultStatus,
  getWorkspacesJson,
  isTauriRuntime,
  listKeybindings,
  jumpHostConnectionIds,
  lockVaultBackend,
  lockVaultProfile,
  changeConnections,
  moveConnections,
  replaceEnvironment,
  openExternalUrl,
  refreshDynamicFolder,
  checkFolderHostKeys,
  createEmptyFolder,
  getFolder,
  probeFolder,
  saveFolder,
  renameConnection,
  resetAllSettings,
  runImportSource,
  saveConnection,
  saveConnectionDetail,
  saveScript,
  saveSettings,
  saveSnippet,
  saveVaultProfile,
  saveVaultSettings,
  saveWorkspacesJson,
  setDeviceLogin,
  setDeviceProtocol,
  setGroupExpanded,
  setSessionShare,
  mcpOpened,
  mcpWaits,
  setAiAllConnections,
  checkClusterHostKeys,
  listPodContainers,
  probeCluster,
  saveCluster,
  spawnConnection,
  spawnBitwardenLogin,
  spawnConnectionTool,
  spawnLocalShell,
  spawnQuickConnect,
  stopMonitoring,
  storeConnectionSecret,
  deleteConnectionSecret,
  testHostPort,
  addConnectionsToFavorites,
  toggleConnectionFavorite,
  unlockVaultBackend,
  unlockVaultProfile,
  updateGroup,
  startRecording,
  stopRecording,
  writePty,
  onSystemThemeChanged,
  setTitleBarTheme,
  systemTheme,
  translateMenu,
} from "./api";
import { BackendError, currentLanguage, menuTexts, setLanguage, tr, trBackend, trn } from "./i18n.svelte";
import type {
  ClusterDto,
  ClusterProbeDto,
  ContainerDto,
  AppTab,
  ConnectionChange,
  ConnectionDetailDto,
  ConnectionDto,
  ConnectionSecretInfoDto,
  EnvironmentEntry,
  ExpandedScript,
  LibraryDraft,
  ConnectionToolKind,
  ContainerAction,
  FolderDto,
  FolderProbeDto,
  CustomLayoutNode,
  DesktopProtocol,
  DesktopTabConfig,
  GroupDto,
  GroupInput,
  GroupLoginDto,
  TerminalColorsDto,
  GroupTreeNode,
  HistoryDto,
  ImportAppliedDto,
  ImportedCommands,
  ImportKey,
  InventorySnapshot,
  KeybindingGroupDto,
  VaultWarning,
  SessionLaunch,
  SpawnedSession,
  ProtocolFilter,
  RailSection,
  SaveConnectionInput,
  SaveScriptInput,
  SaveSnippetInput,
  SaveVaultProfileInput,
  SaveVaultSettingsInput,
  ScriptDto,
  SessionStatus,
  ShareMode,
  SettingsDto,
  SnippetDto,
  SortMode,
  SplitMode,
  SshHostKeyCheckDto,
  UpdateCheckDto,
  VaultStatusDto,
  WorkspaceDto,
  WorkspaceLayout,
  WorkspacePaneItem,
  SavedFolderDto,
} from "./types";

import { collectPaneIds, deletePaneNode, isValidCustomLayout } from "./customLayout";
import {
  focusWindow,
  isTabWindow,
  openTabWindow,
  returnTab,
  takeMovedTab,
  type MovedTab,
  type TabWindowState,
  type TerminalViewState,
} from "./tabWindows";
import { shellIntegration, type TerminalPlace } from "./recording";
import type { FileTransfer } from "./fileTransfers.svelte";
import { dialogs } from "./dialogs.svelte";
import { environmentFrom, groupEnvironments, isProtected } from "./environment";
import { isDesktopProtocol, isProxyTab } from "./protocol";
import { quickTarget } from "./quickTarget";
import {
  closeServerBrowser,
  focusServerBrowser,
  openServerBrowser,
  setServerBrowserTunnel,
} from "./serverBrowser";
import { remoteScriptCommand, windowsScriptCommand } from "./remoteScript";
import { pasted } from "./terminalInput";
import {
  DEFAULT_KEYBINDINGS,
  SELECTED_CONNECTION_ACTIONS,
  formatAccel,
  matchAction,
  neverForTerminal,
} from "./shortcuts";

/** Starts the error of an edit that can be repeated with `force` (`BLOCKED` in vault_move.rs). */
interface TerminalHandle {
  getOutput: () => string;
  getSelection: () => string;
  openFind?: () => void;
  /** Whether its program can tell a paste from typing, and so does not run each line of it. */
  marksPaste?: () => boolean;
  /** How the terminal looks, to show it again in another window. */
  getView?: () => TerminalViewState | undefined;
  /** What is on the screen now, as output that draws it. */
  getScreen?: () => string;
  getPlace?: () => TerminalPlace | undefined;
}

/** `web2` comes before `web10`. */
const byName = new Intl.Collator(undefined, { numeric: true });

/** The error of an encrypted export that is opened without its passphrase. */
const ENCRYPTED_EXPORT = "ENCRYPTED_EXPORT";
const VAULT_MOVE_BLOCKED = "vault-move-blocked: ";
const WORKSPACES_STORAGE_KEY = "nook.workspaces.v1";

/** A tab that the user closed, and where it was. */
interface ClosedTab {
  tab: AppTab;
  index: number;
}

const MAX_CLOSED_TABS = 25;

function parseStoredWorkspaces(raw: string | null): WorkspaceDto[] {
  if (!raw) return [];
  try {
    const parsed = JSON.parse(raw);
    if (!Array.isArray(parsed)) return [];
    return parsed
      .filter(
        (w): w is WorkspaceDto =>
          w &&
          typeof w.id === "string" &&
          typeof w.name === "string" &&
          typeof w.layout === "string" &&
          Array.isArray(w.connectionIds),
      )
      .map((w) => ({
        id: w.id,
        name: w.name,
        layout: ([
          "dual_horizontal",
          "triple_horizontal",
          "grid_2x2",
          "split_stack",
          "custom",
        ].includes(w.layout)
          ? w.layout
          : "dual_horizontal") as WorkspaceLayout,
        customLayout: isValidCustomLayout(w.customLayout) ? w.customLayout : undefined,
        connectionIds: w.connectionIds.filter((id): id is string => typeof id === "string"),
        favorite: Boolean(w.favorite),
      }));
  } catch {
    return [];
  }
}

function loadStoredWorkspaces(): WorkspaceDto[] {
  if (typeof window === "undefined") return [];
  try {
    return parseStoredWorkspaces(window.localStorage.getItem(WORKSPACES_STORAGE_KEY));
  } catch {
    return [];
  }
}

/** Whether a connection logs in with SSH, and so has host keys and jump hosts. */
function usesSsh(conn: ConnectionDto): boolean {
  return ["ssh", "sftp", "mosh"].includes(conn.protocol);
}

/** Whether a connection has the options of an SSH session, such as forwarding. */
export function hasSshOptions(conn: ConnectionDto): boolean {
  return conn.protocol === "ssh" || conn.protocol === "sftp";
}

/** What an assistant may read about an opening that failed. */
class ForAssistant extends Error {}

/** What a password is looked up for. */
type Login = Pick<ConnectionDto, "id" | "name" | "password_source">;

/** Whether the password may come from a vault, which can be locked. */
const usesVault = (login: Login): boolean => login.password_source !== "none" && login.password_source !== "prompt";

/** What the user chooses for an environment. */
type EnvironmentAnswer = Pick<EnvironmentEntry, "name" | "short" | "color" | "protected">;

class NookStore {
  configDir = $state("");
  platform = $state("macos");
  /** Whether the theme in use is a dark one. */
  isDark = $state(true);
  loading = $state(true);
  loadError = $state<string | null>(null);
  /** What went wrong before the window opened, such as a failed import from RustConn. */
  startupProblem = $state<string | null>(null);
  /** Set once a backup was restored: settings are not saved until the app starts again. */
  restartNotice = $state<string | null>(null);
  /** Why the settings files could not be read. Nothing is saved over them while this is set. */
  settingsError = $state<string | null>(null);
  /** Why `workspaces.json` could not be read. Nothing is saved over it while this is set. */
  workspacesError = $state<string | null>(null);
  toast = $state<{ message: string; kind: "info" | "error" } | null>(null);

  groups = $state<GroupDto[]>([]);
  connections = $state<ConnectionDto[]>([]);
  expandedGroups = $state<Record<string, boolean>>({});
  /** The connection whose diagnosis is on screen. */
  diagnosing = $state<ConnectionDto | null>(null);
  private readonly environmentsOfGroups = $derived(groupEnvironments(this.groups));
  private readonly environmentsOfConnections = $derived(
    new Map(this.connections.map((c) => [c.id, environmentFrom(c.environment) ?? this.environmentOfGroup(c.group_id)])),
  );
  /** The environments in the order of the user, and then those that only a connection or a group has. */
  readonly environments = $derived.by((): EnvironmentEntry[] => {
    const found = new Map(this.settings.ui_environments.map((entry) => [entry.name.toLowerCase(), entry]));
    for (const { environment } of [...this.groups, ...this.connections]) {
      const name = environmentFrom(environment);
      if (name && !found.has(name.toLowerCase())) {
        found.set(name.toLowerCase(), { name, protected: isProtected(name, []) });
      }
    }
    return [...found.values()];
  });
  refreshingGroups = $state<Record<string, boolean>>({});

  /** The environment that the dialog edits, or null for a new one, while it is open. */
  environmentPrompt = $state<{
    old: EnvironmentEntry | null;
    resolve: (answer: EnvironmentAnswer | null) => void;
  } | null>(null);

  snippets = $state<SnippetDto[]>([]);
  scripts = $state<ScriptDto[]>([]);
  history = $state<HistoryDto[]>([]);
  vaultStatus = $state<VaultStatusDto | null>(null);
  updateCheck = $state<UpdateCheckDto | null>(null);
  lastUpdateCheckAt = $state<number | null>(null);
  updateCheckError = $state<string | null>(null);
  checkingUpdate = $state(false);
  checkUpdatesOnStartup = $state<boolean>(
    typeof window !== "undefined" && typeof window.localStorage?.getItem === "function"
      ? window.localStorage.getItem("nook.checkUpdatesOnStartup") === "true"
      : false,
  );
  releaseChannel = $state<"stable" | "beta">(
    typeof window !== "undefined" &&
      typeof window.localStorage?.getItem === "function" &&
      window.localStorage.getItem("nook.releaseChannel") === "beta"
      ? "beta"
      : "stable",
  );
  vaultUnlockPrompt = $state<{
    connectionName: string;
    actionLabel: string;
    backendLabel: string;
    accountHint: string | null;
    backendId: string;
    profileId: string | null;
    keyringLabel: string;
    resolve: (unlocked: boolean) => void;
  } | null>(null);
  settings = $state<SettingsDto>({ ...DEFAULT_SETTINGS });
  keybindings = $state<KeybindingGroupDto[]>(DEFAULT_KEYBINDINGS);

  sidebarOpen = $state(true);
  sidebarWidth = $state(264);
  activeRail = $state<RailSection>("connections");
  searchQuery = $state("");
  sortMode = $state<SortMode>("order");
  protocolFilter = $state<ProtocolFilter>("all");
  filterTypes = $state<string[]>([]);
  filterFavorites = $state(false);
  filterTags = $state<string[]>([]);

  // Modals & full-workspace views
  settingsOpen = $state(false);
  quickConnectOpen = $state(false);
  commandPaletteOpen = $state(false);
  importModalOpen = $state(false);
  /** What the export window exports; everything when it is empty. */
  exportTarget = $state<{ groupId?: string; connectionIds?: string[] } | null>(null);
  groupModalOpen = $state(false);
  groupModalInitialParentId = $state<string | null>(null);
  editingGroup = $state<GroupDto | null>(null);
  workspaces = $state<WorkspaceDto[]>(loadStoredWorkspaces());
  workspaceModalOpen = $state(false);
  editingWorkspace = $state<WorkspaceDto | null>(null);
  newConnectionPickerOpen = $state(false);
  newConnectionInitialProtocol = $state<{ id: string; port: number } | null>(null);
  newConnectionInitialGroupId = $state<string | null>(null);
  connectionModalOpen = $state(false);
  editingConnection = $state<ConnectionDto | null>(null);
  /** The connection that "Duplicate via Wizard" copies; `editingConnection` then has no ID. */
  duplicateSourceId = $state<string | null>(null);

  // Context menus & action modals
  contextMenu = $state<{ x: number; y: number; connection: ConnectionDto } | null>(null);
  groupContextMenu = $state<{ x: number; y: number; group: GroupDto } | null>(null);
  tabContextMenu = $state<{ x: number; y: number; tab: AppTab } | null>(null);
  /** The menu of the tab bar, outside the tabs. */
  tabBarMenu = $state<{ x: number; y: number } | null>(null);
  draggingConnectionId = $state<string | null>(null);
  pointerDragConn = $state<{ conn: ConnectionDto; x: number; y: number } | null>(null);
  pointerOverSplit = $state(false);
  tabActionModal = $state<{
    kind: "rename_tab" | "set_group" | "share_ai" | "manage_access";
    tab: AppTab;
  } | null>(null);
  connectionActionModal = $state<{
    kind:
      | "rename"
      | "move"
      | "duplicate_range"
      | "edit_remote_file"
      | "setup_key_auth"
      | "execute_snippet"
      | "run_local_script"
      | "session_log"
      | "change_several"
      | "move_several";
    connection: ConnectionDto;
  } | null>(null);
  /** Which devices of a private network are online, by the folder that lists them. */
  private devicesOnline = $state<Record<string, Record<string, boolean | null>>>({});
  onlineCheckMap = $state<Record<string, "checking" | "online" | "offline">>({});

  private terminalHandles = new Map<
    string,
    TerminalHandle
  >();
  private ephemeralDesktopPasswords = new Map<string, string>();
  private launchCounter = 0;
  /** Sessions being started, by tab. */
  private pendingLaunches = new Map<string, string>();
  private connectionWaiters = new Map<string, (() => void)[]>();

  /** This window only has tabs moved out of the main one. */
  readonly tabWindow = isTabWindow();
  /** The windows with moved tabs, by label. */
  tabWindows = $state<Record<string, TabWindowState>>({});
  /** How the terminals that come from another window looked there, by tab. */
  private movedViews = new Map<string, TerminalViewState>();

  // Tabs & Split View
  tabs = $state<AppTab[]>(
    this.tabWindow
      ? []
      : [
          {
            id: "welcome",
            kind: "welcome",
            get title() { return tr("Welcome"); },
            status: "connected",
          },
        ],
  );
  activeTabId = $state("welcome");
  /** Bumped to ask a session view to grab keyboard focus (e.g. from Activities). */
  focusRequest = $state<{ tabId: string; nonce: number } | null>(null);
  splitMode = $state<SplitMode>("none");
  secondaryTabId = $state<string | null>(null);
  focusedPane = $state<"primary" | "secondary">("primary");

  private lastSelectedId = $state<string | null>(null);
  /** All the connections selected in the sidebar, the last one included. */
  selectedConnectionIds = $state<string[]>([]);
  /** The same ones, for the many rows that ask whether they are among them. */
  readonly selectedConnectionSet = $derived(new Set(this.selectedConnectionIds));
  activityEvents = $state<
    {
      id: string;
      kind: "info" | "warn" | "success" | "error";
      title: string;
      detail: string;
      timestamp: string;
    }[]
  >([]);
  backgroundTasks = $state<
    {
      id: string;
      title: string;
      subtitle: string;
      progress: number | null;
    }[]
  >([]);

  private toastTimer: ReturnType<typeof setTimeout> | null = null;
  private onlineCheckTimers = new Map<string, ReturnType<typeof setTimeout>>();
  private startupCompleted = false;
  private restoringSessions = false;

  private readonly SESSION_RESTORE_KEY = "nook.sessionRestore.v1";

  private persistSessionRestoreSnapshot(): void {
    if (this.tabWindow || this.restoringSessions || typeof localStorage === "undefined") return;
    try {
      const ids = Array.from(
        new Set(
          [...this.tabs, ...this.movedTabs()]
            .filter(
              (t) =>
                t.connectionId &&
                t.status !== "exited" &&
                (t.kind === "terminal" || t.kind === "desktop" || t.kind === "sftp"),
            )
            .map((t) => t.connectionId as string),
        ),
      );
      localStorage.setItem(this.SESSION_RESTORE_KEY, JSON.stringify(ids));
    } catch {
      // Ignore storage quota / private-mode errors.
    }
  }

  private loadSessionRestoreIds(): string[] {
    if (typeof localStorage === "undefined") return [];
    try {
      const raw = localStorage.getItem(this.SESSION_RESTORE_KEY);
      if (!raw) return [];
      const parsed = JSON.parse(raw);
      return Array.isArray(parsed)
        ? parsed.filter((id): id is string => typeof id === "string" && id.length > 0)
        : [];
    } catch {
      return [];
    }
  }

  private async applyStartupPreferences(): Promise<void> {
    let openedAny = false;

    if (this.settings.ui_session_restore_enabled) {
      const savedIds = this.loadSessionRestoreIds().slice(0, 10);
      const matchingConns = savedIds
        .map((id) => this.connections.find((c) => c.id === id))
        .filter((c): c is ConnectionDto => Boolean(c));
      const shouldRestore =
        matchingConns.length > 0 &&
        (!this.settings.ui_session_restore_prompt ||
          (await dialogs.confirm({
            title: tr("Restore previous sessions?"),
            message: trn(matchingConns.length, "Reopen {n} session from your previous Nook session.", "Reopen {n} sessions from your previous Nook session."),
            detail: matchingConns.map((c) => c.name).join("\n"),
            confirmLabel: tr("Restore"),
            cancelLabel: tr("Not Now"),
          })));
      if (shouldRestore) {
        this.restoringSessions = true;
        try {
          for (const conn of matchingConns) {
            await this.openConnection(conn);
            openedAny = true;
          }
        } finally {
          this.restoringSessions = false;
          this.persistSessionRestoreSnapshot();
        }
      }
    }

    if (!openedAny && this.settings.ui_startup_action === "local_shell") {
      await this.openLocalShell();
      openedAny = true;
    }

    if (openedAny && !this.settings.ui_show_welcome_on_startup) {
      const remaining = this.tabs.filter((t) => t.kind !== "welcome");
      if (remaining.length > 0) {
        this.tabs = remaining;
        if (this.activeTabId === "welcome") {
          this.activeTabId = remaining[0].id;
        }
      }
    }
  }

  pushActivityEvent(
    title: string,
    detail: string,
    kind: "info" | "warn" | "success" | "error" = "info",
  ): void {
    const entry = {
      id: `evt-${Date.now()}-${Math.random().toString(36).slice(2, 6)}`,
      kind,
      title,
      detail,
      timestamp: new Date().toISOString(),
    };
    this.activityEvents = [entry, ...this.activityEvents].slice(0, 30);
  }

  showToast(text: string, kind: "info" | "error" = "info"): void {
    const message = trBackend(text);
    this.toast = { message, kind };
    this.pushActivityEvent(
      message,
      kind === "error" ? tr("Error") : tr("Completed"),
      kind === "error" ? "error" : "success",
    );
    if (this.toastTimer) {
      clearTimeout(this.toastTimer);
    }
    this.toastTimer = setTimeout(() => {
      this.toast = null;
    }, 3800);
  }

  /** Toasts `done`, or an error with it when a stored password was left behind. */
  private showEdited(done: string, edited: VaultWarning): void {
    if (edited.vault_warning) {
      this.showToast(`${done}. ${edited.vault_warning}`, "error");
    } else {
      this.showToast(done);
    }
  }

  /**
   * Runs an edit that renames vault entries. When a stored password cannot follow, nothing was
   * changed yet and the user decides; `null` means they cancelled.
   */
  private async editWithPasswords<T>(run: (...force: [] | [true]) => Promise<T>): Promise<T | null> {
    try {
      return await run();
    } catch (err) {
      const message = err instanceof BackendError ? err.source : String(err);
      if (!message.startsWith(VAULT_MOVE_BLOCKED)) throw err;
      const ok = await dialogs.confirm({
        title: tr("Stored password cannot be moved"),
        message:
          tr("Vault entries are named after the connection and its groups. If you continue, the password stays under the old name and has to be entered again. To keep it, cancel, unlock the vault and repeat the change."),
        detail: trBackend(message.slice(VAULT_MOVE_BLOCKED.length)),
        confirmLabel: tr("Continue without password"),
        danger: true,
      });
      return ok ? run(true) : null;
    }
  }

  private applyInventory(snap: InventorySnapshot): void {
    this.configDir = snap.config_dir;
    this.platform = snap.platform;
    this.guardBroadcast(() => {
      this.groups = snap.groups;
      this.connections = snap.connections;
    });

    const expanded: Record<string, boolean> = { ...this.expandedGroups };
    for (const g of snap.groups) {
      if (!(g.id in expanded)) {
        expanded[g.id] = g.expanded;
      }
    }
    this.expandedGroups = expanded;
    for (const g of snap.groups) {
      this.scheduleClusterRefresh(g);
      if (g.mesh && this.expandedGroups[g.id]) this.readDevices(g, Infinity);
    }
    const hasDevices = snap.groups.some((g) => g.mesh);
    if (hasDevices && !this.devicesTimer) {
      this.devicesTimer = setInterval(() => this.readOpenDevices(), 60_000);
    } else if (!hasDevices) {
      clearInterval(this.devicesTimer);
      this.devicesTimer = undefined;
    }
  }

  /** Makes a change after which some terminals may be protected, and takes those out of the broadcast. */
  private guardBroadcast(change: () => void): void {
    const typesTo = this.sessionTabs().filter((t) => t.broadcast && !this.isProtected(t));
    change();
    this.stopBroadcastTo(typesTo.filter((t) => this.isProtected(t)));
  }

  /** Terminals that have become protected while they were part of a broadcast nobody confirmed. */
  private stopBroadcastTo(terminals: AppTab[]): void {
    if (terminals.length === 0) return;
    const ids = new Set(terminals.map((t) => t.id));
    const off = (t: AppTab): AppTab => (ids.has(t.id) ? { ...t, broadcast: false } : t);
    this.tabs = this.tabs.map((t) => {
      if (!t.workspacePanes) return off(t);
      const panes = t.workspacePanes.map((p) => ({ ...p, tab: off(p.tab) }));
      return { ...t, broadcast: panes.some((p) => p.tab.broadcast), workspacePanes: panes };
    });
    this.showToast(tr("Now protected, and no longer part of the broadcast: {names}", { names: terminals.map((t) => t.title).join(", ") }));
  }

  /** The cluster that a pod of the inventory, or a namespace, belongs to. */
  clusterOf(item: { group_id?: string | null; parent_id?: string | null }): GroupDto | null {
    let id = item.group_id ?? item.parent_id;
    // No deeper than there are groups, unless they form a loop.
    for (let i = 0; id && i <= this.groups.length; i += 1) {
      const group: GroupDto | undefined = this.groups.find((g) => g.id === id);
      if (group?.cluster) return group;
      id = group?.parent_id;
    }
    return null;
  }

  clusterOfPod(conn: ConnectionDto): GroupDto | null {
    return conn.is_dynamic && conn.protocol === "kubernetes" ? this.clusterOf(conn) : null;
  }

  /** The folder of a private network that a device is in. */
  meshOf(conn: ConnectionDto): GroupDto | null {
    return this.groups.find((g) => g.id === conn.group_id && g.mesh) ?? null;
  }

  /** Whether the network of a device says it is online; `null` when it connects to it once it is used. */
  deviceOnline(conn: ConnectionDto): boolean | null | undefined {
    return this.devicesOnline[conn.group_id ?? ""]?.[conn.id];
  }

  private deviceReads = new Map<string, number>();
  private devicesTimer: ReturnType<typeof setInterval> | undefined;

  /** Keeps what the open folders say of their devices true while somebody can see it. */
  private readOpenDevices(): void {
    if (document.hidden) return;
    for (const g of this.groups) {
      if (g.mesh && this.expandedGroups[g.id]) this.readDevices(g, 30_000);
    }
  }

  /** Asks a private network again for its devices when the last answer is older than `maxAge`. */
  private readDevices(folder: GroupDto, maxAge: number): void {
    const last = this.deviceReads.get(folder.id);
    if (last !== undefined && Date.now() - last <= maxAge) return;
    void this.refreshDynamicFolderById(folder.id, true);
  }

  /** Opens a device with another protocol from now on. */
  async setDeviceProtocol(conn: ConnectionDto, protocol: string): Promise<void> {
    try {
      this.applyInventory(await setDeviceProtocol(conn.id, protocol));
      this.showToast(tr("\"{name}\" now opens with {protocol}", { name: conn.name, protocol: protocol.toUpperCase() }));
    } catch (err) {
      this.showToast(err instanceof Error ? err.message : String(err), "error");
    }
  }

  /** Logs in to a device with the key or password of its folder from now on, or not any more. */
  async setDeviceLogin(conn: ConnectionDto, ofFolder: boolean): Promise<void> {
    try {
      this.applyInventory(await setDeviceLogin(conn.id, ofFolder));
      this.showToast(
        ofFolder
          ? tr("\"{name}\" now uses the folder login", { name: conn.name })
          : tr("\"{name}\" now asks for its own login", { name: conn.name }),
      );
    } catch (err) {
      this.showToast(err instanceof Error ? err.message : String(err), "error");
    }
  }

  /** When each cluster was read last, how often it has failed since and when it is read again. */
  private clusterReads = new Map<
    string,
    { at: number; failures: number; timer?: ReturnType<typeof setTimeout> }
  >();

  /** Plans the next automatic refresh of a cluster, unless there is one already. */
  private scheduleClusterRefresh(group: GroupDto): void {
    if (!group.cluster) return;
    const read = this.clusterReads.get(group.id) ?? { at: 0, failures: 0 };
    this.clusterReads.set(group.id, read);
    if (read.timer) return;
    const secs =
      read.failures > 0
        ? // A server that is asked for ever with a wrong login may lock the user out.
          read.failures <= 3 && group.cluster.retry_interval_secs
        : group.cluster.refresh_interval_secs;
    if (!secs) return;
    read.timer = setTimeout(() => {
      read.timer = undefined;
      const current = this.groups.find((g) => g.id === group.id);
      if (!current) {
        this.clusterReads.delete(group.id);
      } else if (this.expandedGroups[group.id]) {
        void this.refreshDynamicFolderById(group.id, true);
      } else if (read.failures === 0) {
        this.scheduleClusterRefresh(current);
      }
    }, secs * 1000);
  }

  private noteClusterRead(groupId: string, error: string | null): void {
    const read = this.clusterReads.get(groupId);
    if (!read) return;
    clearTimeout(read.timer);
    read.timer = undefined;
    read.at = Date.now();
    const isFinal = error !== null && /refused the SSH login|host key/i.test(error);
    read.failures = error === null ? 0 : isFinal ? Number.MAX_SAFE_INTEGER : read.failures + 1;
  }

  /** Whose passwords Nook needs to log in on the server of a dynamic folder; none if it does not log in. */
  private async loginsOfServer(folder: GroupDto): Promise<Login[]> {
    if (!(folder.cluster ? folder.cluster.is_remote : folder.is_proxmox || folder.is_docker)) return [];
    const usesVault = folder.cluster ? folder.cluster.uses_vault : folder.uses_vault;
    const login = { id: folder.id, name: folder.name, password_source: usesVault ? "inherit" : "prompt" };
    return [...(await this.jumpHostsOf(folder.id)), login];
  }

  /** The same for a connection. */
  private async loginsOf(conn: ConnectionDto): Promise<Login[]> {
    return [...(usesSsh(conn) ? await this.jumpHostsOf(conn.id) : []), conn];
  }

  private async jumpHostsOf(id: string): Promise<ConnectionDto[]> {
    return (await jumpHostConnectionIds(id)).flatMap((hop) => this.connections.find((c) => c.id === hop) ?? []);
  }

  /** Asks for what the server of a dynamic folder needs before Nook logs in there. */
  private async prepareServer(folder: GroupDto, actionLabel: string): Promise<boolean> {
    const logins = await this.loginsOfServer(folder);
    if (logins.length === 0) return true;
    for (const login of logins) {
      if (!(await this.ensureConnectionVaultUnlocked(login, actionLabel))) return false;
    }
    return this.ensureHostKeysTrusted(() => checkConnectionHostKeys(folder.id));
  }

  /** The same for a server that is not saved yet. */
  private async trustServer(
    jumpHostId: string | null,
    check: () => Promise<SshHostKeyCheckDto | null>,
    actionLabel: string,
  ): Promise<boolean> {
    const hop = this.connections.find((c) => c.id === jumpHostId);
    if (hop && !(await this.ensureConnectionVaultUnlocked(hop, actionLabel))) return false;
    return this.ensureHostKeysTrusted(async () => {
      const found = await check();
      if (!found) throw new Error(tr("Enter a host first"));
      return found;
    });
  }

  /** Tries a cluster in the wizard. Returns null when the user stopped it. */
  async probeCluster(
    input: ClusterDto,
    password: string | null,
    contextsOnly: boolean,
  ): Promise<ClusterProbeDto | null> {
    if (input.remote) {
      const check = () => checkClusterHostKeys(input);
      if (!(await this.trustServer(input.jump_host_id, check, tr("test the cluster")))) return null;
    }
    return probeCluster(input, password, contextsOnly);
  }

  /**
   * Saves a folder that has a login. When its password could not be stored, offers to unlock the
   * vault; otherwise returns `null` and leaves the id of the folder in `input`, to save it again.
   */
  private async saveWithPassword(
    input: { id: string | null; name: string },
    save: () => Promise<SavedFolderDto>,
  ): Promise<SavedFolderDto | null> {
    let saved = await save();
    if (!saved.password_refused) return saved;
    input.id = saved.group_id;
    this.applyInventory(saved.inventory);
    const { name } = input;
    const folder = { id: saved.group_id, name, password_source: "vault" };
    const wasLocked = await checkConnectionSecret(saved.group_id).then((i) => i.needs_unlock, () => false);
    if (wasLocked) {
      if (!(await this.ensureConnectionVaultUnlocked(folder, tr("save the password of \"{name}\"", { name })))) {
        this.showToast(tr("Saved \"{name}\", but not its password: the vault is locked", { name }), "error");
        return null;
      }
      saved = await save();
      if (!saved.password_refused) return saved;
      this.applyInventory(saved.inventory);
    }
    this.showToast(
      tr("Saved \"{name}\", but vault store failed: {error}", { name, error: trBackend(saved.password_refused) }),
      "error",
    );
    return null;
  }

  async persistCluster(input: ClusterDto, password: string | null): Promise<boolean> {
    const isNew = !input.id;
    try {
      const saved = await this.saveWithPassword(input, () => saveCluster(input, password));
      if (!saved) return false;
      this.clusterReads.delete(saved.group_id);
      this.applyInventory(saved.inventory);
      this.showEdited(!isNew ? tr("Updated \"{name}\"", { name: input.name }) : tr("Added \"{name}\"", { name: input.name }), saved);
      if (this.expandedGroups[saved.group_id]) {
        void this.refreshDynamicFolderById(saved.group_id);
      }
      return true;
    } catch (err) {
      this.showToast(err instanceof Error ? err.message : String(err), "error");
      return false;
    }
  }

  closeConnectionForm(): void {
    this.connectionModalOpen = false;
    this.editingConnection = null;
    this.editingClusterId = null;
  }

  editingClusterId = $state<string | null>(null);

  openEditClusterModal(groupId: string): void {
    this.newConnectionInitialProtocol = null;
    this.editingConnection = null;
    this.editingClusterId = groupId;
    this.connectionModalOpen = true;
  }

  /** The question which container of a pod to enter, or whose log to show. */
  containerPrompt = $state<{
    connectionId: string;
    logs: boolean;
    pod: string;
    namespace: string;
    environment: string | null;
    containers: ContainerDto[] | null;
    error: string | null;
  } | null>(null);
  private containerPromptResolve: ((container: string | null) => void) | null = null;

  resolveContainerPrompt(container: string | null): void {
    const resolve = this.containerPromptResolve;
    this.containerPromptResolve = null;
    this.containerPrompt = null;
    resolve?.(container);
  }

  /** Asks which container of a pod to use; with only one there is nothing to ask. One that has stopped still has a log. */
  private async chooseContainer(conn: ConnectionDto, cluster: GroupDto, logs = false): Promise<string | null> {
    this.resolveContainerPrompt(null);
    const answer = new Promise<string | null>((resolve) => {
      this.containerPromptResolve = resolve;
    });
    const mine = this.containerPromptResolve;
    const isCurrent = (): boolean => this.containerPromptResolve === mine;
    this.containerPrompt = {
      connectionId: conn.id,
      logs,
      pod: conn.name,
      namespace: this.groups.find((g) => g.id === conn.group_id)?.name ?? "",
      environment: cluster.cluster?.environment ?? null,
      containers: null,
      error: null,
    };
    try {
      if (!(await this.prepareServer(cluster, tr("connect to \"{name}\"", { name: conn.name })))) {
        if (isCurrent()) this.resolveContainerPrompt(null);
        return await answer;
      }
      const containers = isCurrent() ? await listPodContainers(conn.id) : [];
      if (isCurrent()) {
        if (containers.length === 1 && (logs || containers[0].running)) {
          this.resolveContainerPrompt(containers[0].name);
        } else if (this.containerPrompt) {
          this.containerPrompt.containers = containers;
        }
      }
    } catch (err) {
      if (isCurrent() && this.containerPrompt) {
        this.containerPrompt.error = err instanceof Error ? err.message : String(err);
      }
    }
    return answer;
  }

  /** Gives AI assistants access to all connections, after the warning, or ends it. */
  async setAiAccess(on: boolean): Promise<void> {
    try {
      const gaveAll = this.givesAllToAi;
      this.settings = await setAiAllConnections(on);
      this.followSharing(gaveAll);
      if (!on) this.showToast(tr("AI assistants no longer have access, and no terminal is shared with them"));
    } catch (err) {
      const why = err instanceof Error ? err.message : String(err);
      if (on) {
        this.showToast(why, "error");
        return;
      }
      // The backend has ended it all the same.
      this.settings = { ...this.settings, ai_all_connections: false };
      this.followSharing(true);
      this.showToast(tr("AI assistants no longer have access, but this could not be saved: they will have it again when Nook restarts. {why}", { why }), "error");
    }
  }

  /** Applies and saves a new workspace list; refuses while the file on disk is damaged. */
  private commitWorkspaces(list: WorkspaceDto[]): boolean {
    if (this.workspacesError) {
      this.showToast(this.workspacesError, "error");
      return false;
    }
    this.workspaces = list;
    const serialized = JSON.stringify(list);
    try {
      window.localStorage.setItem(WORKSPACES_STORAGE_KEY, serialized);
    } catch {
      // The local copy is only a cache of workspaces.json.
    }
    if (isTauriRuntime()) {
      void saveWorkspacesJson(serialized).catch((err) => {
        this.showToast(
          tr("Workspaces not saved: {error}", { error: err instanceof Error ? err.message : String(err) }),
          "error",
        );
      });
    }
    return true;
  }

  async loadWorkspacesFromDisk(): Promise<void> {
    this.workspacesError = null;
    try {
      const diskJson = await getWorkspacesJson();
      if (diskJson !== null) {
        const parsed = parseStoredWorkspaces(diskJson);
        this.workspaces = parsed;
        if (typeof window !== "undefined") {
          try {
            window.localStorage.setItem(WORKSPACES_STORAGE_KEY, JSON.stringify(parsed));
          } catch {
            // ignore
          }
        }
      } else if (this.workspaces.length > 0) {
        // Migrate legacy localStorage workspaces to workspaces.json on first run.
        void saveWorkspacesJson(JSON.stringify(this.workspaces)).catch(() => {});
      }
    } catch (err) {
      // Keep showing the cached list, read-only, until the file is repaired.
      this.workspacesError = err instanceof Error ? err.message : String(err);
    }
  }

  async bootstrap(): Promise<void> {
    await Promise.all([
      this.loadInventory(),
      this.loadSnippets(),
      this.loadScripts(),
      this.loadHistory(),
      this.loadSettings(),
      this.loadKeybindings(),
      this.loadWorkspacesFromDisk(),
    ]);
    void this.loadVaultStatus();
    if (this.tabWindow) {
      await this.showMovedTab();
      return;
    }
    void getStartupProblem()
      .then((problem) => (this.startupProblem = problem))
      .catch(() => {});
    if (this.checkUpdatesOnStartup && this.settings.policy.update_check) {
      void this.checkForUpdates(true);
    }
    if (!this.startupCompleted) {
      this.startupCompleted = true;
      await this.applyStartupPreferences();
    }
  }

  async loadInventory(quiet = false): Promise<void> {
    this.loading = !quiet;
    this.loadError = null;
    try {
      const snap = await getInventory();
      this.applyInventory(snap);
      if (snap.warnings.length > 0) {
        this.showToast(snap.warnings[0], "error");
        // "No saved connections" would be wrong: they could not be read.
        if (snap.connections.length === 0) this.loadError = snap.warnings.map(trBackend).join("\n");
      }
    } catch (err) {
      this.loadError = err instanceof Error ? err.message : String(err);
    } finally {
      this.loading = false;
    }
  }

  async loadSnippets(): Promise<void> {
    try {
      this.snippets = await getSnippets();
    } catch (err) {
      this.showToast(err instanceof Error ? err.message : String(err), "error");
    }
  }

  async loadScripts(): Promise<void> {
    try {
      this.scripts = await getScripts();
    } catch (err) {
      this.showToast(err instanceof Error ? err.message : String(err), "error");
    }
  }

  async persistScript(input: SaveScriptInput): Promise<boolean> {
    try {
      this.scripts = await saveScript(input);
      this.showToast(tr("Saved script \"{id}\"", { id: input.id }));
      return true;
    } catch (err) {
      this.showToast(err instanceof Error ? err.message : String(err), "error");
      return false;
    }
  }

  async removeScript(scriptId: string): Promise<void> {
    try {
      this.scripts = await deleteScript(scriptId);
      this.showToast(tr("Deleted script \"{scriptId}\"", { scriptId }));
    } catch (err) {
      this.showToast(err instanceof Error ? err.message : String(err), "error");
    }
  }

  async loadHistory(): Promise<void> {
    try {
      this.history = await getHistory();
    } catch {
      // History is optional.
    }
  }

  private menuLanguage = "en";

  private async applyLanguage(setting: string): Promise<void> {
    const titles = (): string[] => [tr("Welcome"), tr("Workspaces"), tr("Local Shell")];
    const before = titles();
    await setLanguage(setting);
    const after = titles();
    const language = currentLanguage();
    if (language !== this.menuLanguage) {
      this.menuLanguage = language;
      void translateMenu(menuTexts()).catch((err) => console.warn("The menu was not translated", err));
    }
    if (before.every((title, i) => title === after[i])) return;
    // The titles of these tabs are kept with the tab, so that the user can rename them.
    this.tabs = this.tabs.map((t) => {
      const i = before.indexOf(t.title);
      return i < 0 ? t : { ...t, title: after[i] };
    });
  }

  /** Follows the light or dark mode of the computer while Nook is open. */
  followSystemTheme(): void {
    if (typeof window === "undefined" || !window.matchMedia) return;
    window
      .matchMedia("(prefers-color-scheme: light)")
      .addEventListener("change", () => this.applyAppearanceSettings());
    void onSystemThemeChanged(() => this.applyAppearanceSettings()).catch((err) =>
      console.warn("The theme of the system is not followed", err),
    );
  }

  /** Goes back to the colours of the system, which the page may not see yet: the window knows. */
  private async returnToSystemTheme(): Promise<void> {
    await setTitleBarTheme(null);
    const theme = await systemTheme();
    if (theme && this.settings.ui_color_scheme === "system") this.showTheme(theme);
  }

  private showTheme(theme: "dark" | "light" | "light_dark"): void {
    document.documentElement.dataset.theme = theme;
    this.isDark = theme !== "light";
  }

  applyAppearanceSettings(s: SettingsDto = this.settings): void {
    if (typeof document === "undefined") return;
    const root = document.documentElement;
    let resolvedTheme: "dark" | "light" | "light_dark" = "dark";
    if (s.ui_color_scheme === "light") {
      resolvedTheme = "light";
    } else if (s.ui_color_scheme === "light_dark") {
      resolvedTheme = "light_dark";
    } else if (s.ui_color_scheme === "system" && typeof window !== "undefined") {
      resolvedTheme = window.matchMedia("(prefers-color-scheme: light)").matches ? "light" : "dark";
    }
    this.showTheme(resolvedTheme);
    if (this.platform !== "macos") {
      // The bar with the title there belongs to the system, which has a dark one too.
      const done =
        s.ui_color_scheme === "system"
          ? this.returnToSystemTheme()
          : setTitleBarTheme(resolvedTheme === "light" ? "light" : "dark");
      void done.catch((err) => console.warn("The title bar kept its colour", err));
    }
    void this.applyLanguage(s.ui_language).catch((err) => console.warn("The language was not changed", err));
    root.dataset.compact = s.ui_compact_ui ? "true" : "false";
    const accent = /^#[0-9a-fA-F]{6}$/.test(s.ui_accent_color ?? "")
      ? s.ui_accent_color
      : "#2f6df6";
    root.style.setProperty("--accent-blue", accent);
    const r = Math.min(255, Math.round(parseInt(accent.slice(1, 3), 16) + 18));
    const g = Math.min(255, Math.round(parseInt(accent.slice(3, 5), 16) + 18));
    const b = Math.min(255, Math.round(parseInt(accent.slice(5, 7), 16) + 18));
    const hoverHex = `#${r.toString(16).padStart(2, "0")}${g.toString(16).padStart(2, "0")}${b.toString(16).padStart(2, "0")}`;
    root.style.setProperty("--accent-blue-hover", hoverHex);
    root.style.setProperty("--sidebar-row-margin", `${s.ui_sidebar_row_margin}px`);
    const fontPx =
      s.ui_sidebar_font_size === "small"
        ? "12px"
        : s.ui_sidebar_font_size === "large"
          ? "14.5px"
          : "13px";
    root.style.setProperty("--sidebar-font-size", fontPx);
    if (s.ui_sidebar_width >= 180 && s.ui_sidebar_width <= 500) {
      this.sidebarWidth = s.ui_sidebar_width;
    }
  }

  async loadSettings(): Promise<void> {
    try {
      const gaveAll = this.givesAllToAi;
      const settings = await getSettings();
      this.guardBroadcast(() => (this.settings = settings));
      this.followSharing(gaveAll);
      this.settingsError = null;
    } catch (err) {
      this.settingsError = err instanceof Error ? err.message : String(err);
    }
    this.applyAppearanceSettings(this.settings);
  }

  async loadKeybindings(): Promise<void> {
    try {
      this.keybindings = await listKeybindings();
    } catch (err) {
      this.showToast(err instanceof Error ? err.message : String(err), "error");
    }
  }

  /** The app action of a key press. */
  shortcutAction(e: KeyboardEvent): string | null {
    return matchAction(this.keybindings, e, this.platform === "macos");
  }

  /** Whether the app takes a key press although a terminal or a remote desktop has the focus. */
  takesKeyFromSession(e: KeyboardEvent): boolean {
    if (this.settings.ui_terminal_passthrough_ctrl) return false;
    const action = this.shortcutAction(e);
    return action !== null && !SELECTED_CONNECTION_ACTIONS.has(action);
  }

  /** The same for a key pressed in a terminal. */
  takesKeyFromTerminal(e: KeyboardEvent): boolean {
    return this.takesKeyFromSession(e) || neverForTerminal(e, this.shortcutAction(e), this.platform);
  }

  /** The shortcut of an action, to show next to it; empty when it has none. */
  shortcutLabel(action: string): string {
    const item = this.keybindings.flatMap((g) => g.items).find((i) => i.action === action);
    return item ? formatAccel(item.current_accel, this.platform === "macos") : "";
  }

  /** The tooltip of a button, with its shortcut. */
  withShortcut(label: string, action: string): string {
    const shortcut = this.shortcutLabel(action);
    return shortcut ? `${label} (${shortcut})` : label;
  }

  async loadVaultStatus(): Promise<void> {
    try {
      this.vaultStatus = await getVaultStatus();
    } catch {
      // Vault detection is best-effort.
    }
  }

  async persistVaultSettings(input: SaveVaultSettingsInput): Promise<boolean> {
    try {
      this.vaultStatus = await saveVaultSettings(input);
      this.showToast(tr("Vault backend saved ({preferred_backend_label})", { preferred_backend_label: this.vaultStatus.preferred_backend_label }));
      return true;
    } catch (err) {
      this.showToast(err instanceof Error ? err.message : String(err), "error");
      return false;
    }
  }

  async unlockVault(backend: string, secret: string, remember = false): Promise<boolean> {
    try {
      this.vaultStatus = await unlockVaultBackend(backend, secret, remember);
      this.showToast(remember ? tr("Vault unlocked and saved") : tr("Vault unlocked for this session"));
      return true;
    } catch (err) {
      this.showToast(err instanceof Error ? err.message : String(err), "error");
      return false;
    }
  }

  async lockVault(backend: string): Promise<void> {
    try {
      this.vaultStatus = await lockVaultBackend(backend);
      this.showToast(tr("Vault locked"));
    } catch (err) {
      this.showToast(err instanceof Error ? err.message : String(err), "error");
    }
  }

  async saveVaultProfileById(input: SaveVaultProfileInput): Promise<boolean> {
    try {
      this.vaultStatus = await saveVaultProfile(input);
      this.showToast(input.id ? tr("Updated backend \"{name}\"", { name: input.name }) : tr("Added backend \"{name}\"", { name: input.name }));
      return true;
    } catch (err) {
      this.showToast(err instanceof Error ? err.message : String(err), "error");
      return false;
    }
  }

  async removeVaultProfile(profileId: string, name: string): Promise<boolean> {
    try {
      this.vaultStatus = await deleteVaultProfile(profileId);
      this.showToast(tr("Removed backend \"{name}\"", { name }));
      return true;
    } catch (err) {
      this.showToast(err instanceof Error ? err.message : String(err), "error");
      return false;
    }
  }

  async unlockVaultProfileById(
    profileId: string,
    secret: string,
    remember = false,
  ): Promise<boolean> {
    try {
      this.vaultStatus = await unlockVaultProfile(profileId, secret, remember);
      this.showToast(
        remember ? tr("Backend profile unlocked and saved") : tr("Backend profile unlocked for this session"),
      );
      return true;
    } catch (err) {
      this.showToast(err instanceof Error ? err.message : String(err), "error");
      return false;
    }
  }

  setCheckUpdatesOnStartup(enabled: boolean): void {
    this.checkUpdatesOnStartup = enabled;
    if (typeof window !== "undefined") {
      try {
        window.localStorage.setItem("nook.checkUpdatesOnStartup", String(enabled));
      } catch {
        // ignore storage errors
      }
    }
  }

  setReleaseChannel(channel: "stable" | "beta"): void {
    this.releaseChannel = channel;
    if (typeof window !== "undefined") {
      try {
        window.localStorage.setItem("nook.releaseChannel", channel);
      } catch {
        // ignore storage errors
      }
    }
  }

  async checkForUpdates(silent = false): Promise<UpdateCheckDto | null> {
    if (this.checkingUpdate) return this.updateCheck;
    this.checkingUpdate = true;
    this.updateCheckError = null;
    try {
      const result = await checkAppUpdate(this.releaseChannel === "beta");
      this.updateCheck = result;
      this.lastUpdateCheckAt = Date.now();
      if (!silent) {
        if (result.update_available) {
          this.showToast(tr("New version v{latest_version} available", { latest_version: result.latest_version }));
        } else {
          this.showToast(tr("Nook v{current_version} is up to date", { current_version: result.current_version }));
        }
      }
      return result;
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      this.updateCheckError = msg;
      if (!silent) {
        this.showToast(msg, "error");
      }
      return null;
    } finally {
      this.checkingUpdate = false;
    }
  }

  async openReleaseUrl(url: string): Promise<void> {
    try {
      await openExternalUrl(url);
    } catch (err) {
      this.showToast(err instanceof Error ? err.message : String(err), "error");
    }
  }

  async lockVaultProfileById(profileId: string): Promise<void> {
    try {
      this.vaultStatus = await lockVaultProfile(profileId);
      this.showToast(tr("Backend profile locked"));
    } catch (err) {
      this.showToast(err instanceof Error ? err.message : String(err), "error");
    }
  }

  async persistConnection(
    input: SaveConnectionInput,
    vaultPassword?: string,
  ): Promise<boolean> {
    try {
      const prevIds = input.id ? null : new Set(this.connections.map((c) => c.id));
      const snap = await saveConnection(input);
      this.applyInventory(snap);

      const trimmedPw = vaultPassword ?? "";
      if (trimmedPw.length > 0) {
        const targetId =
          input.id ?? snap.connections.find((c) => prevIds && !prevIds.has(c.id))?.id ?? null;
        if (targetId) {
          try {
            const backendLabel = await storeConnectionSecret(
              targetId,
              input.username,
              trimmedPw,
              input.domain,
            );
            await this.loadInventory();
            this.showToast(
              tr("{value} · password stored in {backendLabel}", { value: input.id ? tr("Connection updated") : tr("Connection created"), backendLabel }),
            );
          } catch (vaultErr) {
            this.showToast(
              tr("Connection saved, but vault failed: {error}", { error: vaultErr instanceof Error ? vaultErr.message : String(vaultErr) }),
              "error",
            );
          }
        }
      } else {
        this.showToast(input.id ? tr("Connection updated") : tr("Connection created"));
      }

      this.connectionModalOpen = false;
      this.editingConnection = null;
      return true;
    } catch (err) {
      this.showToast(err instanceof Error ? err.message : String(err), "error");
      return false;
    }
  }

  /**
   * Saves a connection, then its password. When only the password could not be saved it returns
   * false, so that the form keeps it, and `input` has the id of the connection.
   */
  async persistConnectionDetail(
    input: ConnectionDetailDto,
    vaultPassword?: string,
    clearStoredPassword = false,
    copyOf: string | null = null,
  ): Promise<boolean> {
    try {
      const res = await this.editWithPasswords((...force) =>
        saveConnectionDetail(input, copyOf, ...force),
      );
      if (!res) return false;
      this.applyInventory(res.inventory);

      const trimmedPw = vaultPassword ?? "";
      if (trimmedPw.length > 0) {
        const isNew = !input.id;
        try {
          const saved = { id: res.connection_id, name: input.name, password_source: "vault" };
          if (!(await this.ensureConnectionVaultUnlocked(saved, tr("save the password of \"{name}\"", { name: input.name })))) {
            input.id = res.connection_id;
            this.showToast(tr("Saved \"{name}\", but not its password: the vault is locked", { name: input.name }), "error");
            return false;
          }
          const backendLabel = await storeConnectionSecret(
            res.connection_id,
            input.username,
            trimmedPw,
            input.domain,
          );
          this.showEdited(
            isNew
              ? tr("Saved \"{name}\" · password stored in {backendLabel}", { name: input.name, backendLabel })
              : tr("Updated \"{name}\" · password stored in {backendLabel}", { name: input.name, backendLabel }),
            res,
          );
        } catch (vaultErr) {
          this.showToast(
            tr("Saved \"{name}\", but vault store failed: {error}", { name: input.name, error: vaultErr instanceof Error ? vaultErr.message : String(vaultErr) }),
            "error",
          );
          input.id = res.connection_id;
          return false;
        }
      } else if (clearStoredPassword) {
        try {
          const note = await deleteConnectionSecret(res.connection_id);
          await this.loadInventory();
          this.showToast(tr("Updated \"{name}\" · {note}", { name: input.name, note: note ? trBackend(note) : tr("stored password removed") }));
        } catch (vaultErr) {
          this.showToast(
            tr("Updated \"{name}\", but the stored password was not removed: {error}", { name: input.name, error: vaultErr instanceof Error ? vaultErr.message : String(vaultErr) }),
            "error",
          );
        }
      } else {
        this.showEdited(input.id ? tr("Updated \"{name}\"", { name: input.name }) : tr("Added \"{name}\"", { name: input.name }), res);
      }
      return true;
    } catch (err) {
      this.showToast(err instanceof Error ? err.message : String(err), "error");
      return false;
    }
  }

  /** Says why connections that a folder lists cannot be deleted one by one. */
  private isListedByFolder(connections: ConnectionDto[]): boolean {
    const listed = connections.find((c) => c.is_dynamic);
    if (listed) {
      this.showToast(tr("\"{name}\" is listed by its folder, which would bring it back", { name: listed.name }), "error");
    }
    return listed !== undefined;
  }

  async removeConnection(conn: ConnectionDto, skipConfirm = false): Promise<void> {
    if (this.isListedByFolder([conn])) return;
    if (!skipConfirm) {
      const ok = await dialogs.confirm({
        title: tr("Delete connection \"{name}\"?", { name: conn.name }),
        message: `${conn.host ? `${conn.host} · ` : ""}${tr("This action cannot be undone.")}`,
        confirmLabel: tr("Delete"),
        danger: true,
      });
      if (!ok) return;
    }
    try {
      const snap = await deleteConnections([conn.id]);
      this.applyInventory(snap);
      if (this.selectedConnectionId === conn.id) {
        this.selectedConnectionId = null;
      }
      this.showEdited(tr("Deleted \"{name}\"", { name: conn.name }), snap);
    } catch (err) {
      this.showToast(err instanceof Error ? err.message : String(err), "error");
    }
  }

  /** Changes several connections with one call, all or none. `edit` returns `null` if the user cancelled. */
  private async editAtOnce(
    edit: () => Promise<(InventorySnapshot & VaultWarning) | null>,
    done: string,
  ): Promise<boolean> {
    try {
      const snap = await edit();
      if (!snap) return false;
      this.applyInventory(snap);
      this.keepExistingSelected();
      this.showEdited(done, snap);
      return true;
    } catch (err) {
      this.showToast(err instanceof Error ? err.message : String(err), "error");
      return false;
    }
  }

  private keepExistingSelected(): void {
    const ids = new Set(this.connections.map((c) => c.id));
    this.selectedConnectionIds = this.selectedConnectionIds.filter((id) => ids.has(id));
    if (this.lastSelectedId && !ids.has(this.lastSelectedId)) this.lastSelectedId = null;
  }

  /**
   * Opens several connections, each in its own tab. The questions come one at a time, but the
   * servers are asked for their keys all together, so that one that is off does not hold up the
   * others. A connection that is in the list twice gets two tabs.
   */
  async openConnections(connections: ConnectionDto[], problems: string[] = []): Promise<void> {
    if (
      connections.length > 5 &&
      !(await dialogs.confirm({
        title: trn(connections.length, "Open {n} connection?", "Open {n} connections?"),
        message: tr("Each one opens in its own tab."),
        confirmLabel: tr("Connect"),
      }))
    ) {
      return;
    }
    const failed = (conn: ConnectionDto, err: unknown): void => {
      problems.push(`${conn.name}: ${trBackend(err instanceof Error ? err.message : String(err))}`);
    };
    const checks = new Map<string, Promise<boolean>>();
    const toCheck: ConnectionDto[] = [];
    for (const conn of new Set(connections)) {
      if (conn.protocol === "web" || this.clusterOfPod(conn) || this.openTabOf(conn)) continue;
      try {
        if (!(await this.unlockVaultsOf(conn, tr("connect to \"{name}\"", { name: conn.name })))) return;
        toCheck.push(conn);
      } catch (err) {
        checks.set(conn.id, Promise.reject(err));
      }
    }
    for (const conn of toCheck) checks.set(conn.id, this.hostKeysTrusted(conn));
    // Each is looked at in its turn, maybe after it has failed.
    for (const check of checks.values()) check.catch(() => {});

    const starting: Promise<unknown>[] = [];
    const seen = new Set<string>();
    for (const conn of connections) {
      const again = seen.has(conn.id);
      seen.add(conn.id);
      const check = checks.get(conn.id);
      let ready = false;
      try {
        ready = check ? await this.sayConnecting(conn.name, () => check) : false;
      } catch (err) {
        if (!again) failed(conn, err);
        continue;
      }
      if (ready) this.prepared.add(conn.id);
      const opened = this.openConnection(conn, again);
      // What is not ready may still ask something.
      if (ready) starting.push(opened);
      else await opened;
    }
    await Promise.all(starting);
    for (const id of seen) this.prepared.delete(id);
    if (problems.length > 0) this.showToast(problems.join("\n"), "error");
  }

  /** What a group shows in the sidebar, with its subgroups and in the same order. */
  connectionsOfGroup(groupId: string): ConnectionDto[] {
    const all = (node: GroupTreeNode): ConnectionDto[] => [...node.children.flatMap(all), ...node.connections];
    const find = (nodes: GroupTreeNode[]): GroupTreeNode | undefined => {
      for (const node of nodes) {
        const found = node.group.id === groupId ? node : find(node.children);
        if (found) return found;
      }
      return undefined;
    };
    const node = find(this.buildTree().roots);
    return node ? all(node) : [];
  }

  async removeConnections(connections: ConnectionDto[]): Promise<void> {
    if (connections.length === 1) return this.removeConnection(connections[0]);
    if (connections.length === 0 || this.isListedByFolder(connections)) return;
    const ok = await dialogs.confirm({
      title: trn(connections.length, "Delete {n} connection?", "Delete {n} connections?"),
      message: tr("This action cannot be undone."),
      detail: connections.map((c) => c.name).join("\n"),
      confirmLabel: tr("Delete"),
      danger: true,
    });
    if (!ok) return;
    await this.editAtOnce(
      () => deleteConnections(connections.map((c) => c.id)),
      trn(connections.length, "Deleted {n} connection", "Deleted {n} connections"),
    );
  }

  /** Puts a dragged connection in a group, with the other selected ones if it is one of them. */
  async dropConnections(
    draggedId: string,
    targetGroupId: string | null,
    beforeId: string | null = null,
  ): Promise<void> {
    const ids = this.selectedConnectionIds;
    if (ids.length < 2 || !ids.includes(draggedId)) {
      await this.moveConnectionToGroup(draggedId, targetGroupId, beforeId);
      return;
    }
    if (beforeId && ids.includes(beforeId)) return;
    const listed = this.listedConnectionIds();
    const moved = this.selectedConnections().sort((a, b) => listed.indexOf(a.id) - listed.indexOf(b.id));
    await this.moveConnections(moved, targetGroupId, beforeId);
  }

  async moveConnections(
    connections: ConnectionDto[],
    targetGroupId: string | null,
    beforeId: string | null = null,
  ): Promise<boolean> {
    const ids = connections.map((c) => c.id);
    const ok = await this.editAtOnce(
      () => this.editWithPasswords((...force) => moveConnections(ids, targetGroupId, beforeId, ...force)),
      trn(connections.length, "Moved {n} connection", "Moved {n} connections"),
    );
    if (ok && targetGroupId) this.expandedGroups = { ...this.expandedGroups, [targetGroupId]: true };
    return ok;
  }

  /** Changes the same fields of several connections; `null` leaves a field as it is. */
  async changeConnections(connections: ConnectionDto[], change: ConnectionChange): Promise<boolean> {
    const isForAll = Boolean(change.username || change.port || change.addTags.length || change.removeTags.length);
    const changed = isForAll ? connections : connections.filter(hasSshOptions);
    return this.editAtOnce(
      () => changeConnections(changed.map((c) => c.id), change),
      trn(changed.length, "Updated {n} connection", "Updated {n} connections"),
    );
  }

  /** Opens the dialog for the names and the color of an environment; `null` means it was cancelled. */
  askForEnvironment(old: EnvironmentEntry | null): Promise<EnvironmentAnswer | null> {
    this.answerEnvironment(null);
    return new Promise((resolve) => (this.environmentPrompt = { old, resolve }));
  }

  answerEnvironment(answer: EnvironmentAnswer | null): void {
    const prompt = this.environmentPrompt;
    this.environmentPrompt = null;
    prompt?.resolve(answer);
  }

  /** Adds an environment to the settings with the dialog: its name, or `null` when there is none. */
  async addEnvironment(
    save = (ui_environments: EnvironmentEntry[]) => this.persistSettings({ ...this.settings, ui_environments }, true),
  ): Promise<string | null> {
    const added = await this.askForEnvironment(null);
    return added && (await save([...this.environments, added])) ? added.name : null;
  }

  /** Whether a connection or a group has this environment of its own. */
  usesEnvironment(name: string): boolean {
    return [...this.groups, ...this.connections].some(
      ({ environment }) => environmentFrom(environment)?.toLowerCase() === name.toLowerCase(),
    );
  }

  /** Gives another environment, or none, to all that has `from`. */
  async replaceEnvironment(from: string, to: string | null): Promise<boolean> {
    return this.editAtOnce(() => replaceEnvironment(from, to), to ? tr("Environment renamed") : tr("Environment deleted"));
  }

  /** Offers to unlock the vault that a new password of a group goes to. */
  private async prepareGroupPassword(id: string | null, input: GroupInput, password: string | null): Promise<boolean> {
    if (!password) return true;
    const action = tr("save the password of \"{name}\"", { name: input.name });
    const check = () => checkGroupVault(id, input.parent_id);
    return this.unlockVaultFor(input.name, action, check);
  }

  async addGroup(input: GroupInput, login: GroupLoginDto, password: string | null): Promise<boolean> {
    try {
      if (!(await this.prepareGroupPassword(null, input, password))) return false;
      const snap = await createGroup(input, login, password);
      this.applyInventory(snap);
      this.showToast(tr("Group \"{name}\" created", { name: input.name }));
      return true;
    } catch (err) {
      this.showToast(err instanceof Error ? err.message : String(err), "error");
      return false;
    }
  }

  async refreshDynamicFolderById(groupId: string, quiet = false): Promise<void> {
    if (this.refreshingGroups[groupId]) return;
    const folder = this.groups.find((g) => g.id === groupId);
    const cluster = folder?.cluster;
    this.refreshingGroups = { ...this.refreshingGroups, [groupId]: true };
    if (folder?.mesh) this.deviceReads.set(groupId, Date.now());
    try {
      if (folder && !quiet && !(await this.prepareServer(folder, tr("refresh \"{name}\"", { name: folder.name })))) {
        return;
      }
      const summary = await refreshDynamicFolder(groupId);
      this.noteClusterRead(groupId, null);
      this.devicesOnline = { ...this.devicesOnline, [groupId]: summary.online ?? {} };
      this.applyInventory(summary.inventory);
      if (quiet) return;
      this.expandedGroups = { ...this.expandedGroups, [groupId]: true };
      if (cluster && summary.warnings.length > 0) {
        this.showToast(summary.warnings.map(trBackend).join("\n"), "error");
        return;
      }
      const refreshed = { group: summary.group_name, ms: summary.duration_ms };
      this.showToast(
        cluster
          ? trn(summary.discovered_count, "Refreshed \"{group}\": {n} pod ({ms} ms)", "Refreshed \"{group}\": {n} pods ({ms} ms)", refreshed)
          : trn(summary.discovered_count, "Refreshed \"{group}\": {n} host ({ms} ms)", "Refreshed \"{group}\": {n} hosts ({ms} ms)", refreshed),
      );
    } catch (err) {
      const message = err instanceof Error ? err.message : String(err);
      this.noteClusterRead(groupId, err instanceof BackendError ? err.source : message);
      this.devicesOnline = { ...this.devicesOnline, [groupId]: {} };
      await this.loadInventory(quiet);
      if (!quiet) this.showToast(message, "error");
    } finally {
      this.refreshingGroups = { ...this.refreshingGroups, [groupId]: false };
    }
  }

  async persistSnippet(input: SaveSnippetInput): Promise<boolean> {
    try {
      this.snippets = await saveSnippet(input);
      this.showToast(input.id ? tr("Snippet updated") : tr("Snippet saved"));
      return true;
    } catch (err) {
      this.showToast(err instanceof Error ? err.message : String(err), "error");
      return false;
    }
  }

  async removeSnippet(snippetId: string): Promise<void> {
    try {
      this.snippets = await deleteSnippet(snippetId);
      this.showToast(tr("Snippet deleted"));
    } catch (err) {
      this.showToast(err instanceof Error ? err.message : String(err), "error");
    }
  }

  /** The pane of a workspace that the user is working in. */
  activePane(workspace: AppTab): AppTab | null {
    const panes = workspace.workspacePanes ?? [];
    return (panes.find((p) => p.paneId === workspace.activePaneId) ?? panes[0])?.tab ?? null;
  }

  setActivePane(workspaceTabId: string, paneId: string): void {
    const workspace = this.tabs.find((t) => t.id === workspaceTabId);
    if (!workspace || workspace.activePaneId === paneId) return;
    this.patchTab(workspaceTabId, { activePaneId: paneId });
  }

  private resolveActiveTerminalTarget(): AppTab | null {
    const focusedTabId =
      this.splitMode !== "none" && this.focusedPane === "secondary" && this.secondaryTabId
        ? this.secondaryTabId
        : this.activeTabId;
    const active = this.tabs.find((t) => t.id === focusedTabId);
    if (!active) return null;
    if (active.kind === "terminal" && active.sessionId && active.status === "connected") {
      return active;
    }
    if (active.kind === "workspace") {
      const pane = this.activePane(active);
      if (pane?.kind === "terminal" && pane.sessionId && pane.status === "connected") return pane;
    }
    return null;
  }

  /** Asks for the `${name}` / `${name:-default}` values of a snippet; `null` means cancelled. */
  private async resolveSnippetCommand(snippet: SnippetDto): Promise<string | null> {
    const pattern = /\$\{([A-Za-z_][A-Za-z0-9_]*)(?::-([^}]*))?\}/g;
    const seen = new Map<string, string>();
    for (const match of snippet.command.matchAll(pattern)) {
      if (!seen.has(match[1])) seen.set(match[1], match[2] ?? "");
    }
    if (seen.size === 0) return snippet.command;

    const values = await dialogs.input({
      title: tr("Run snippet \"{name}\"", { name: snippet.name }),
      message: tr("Enter a value for each variable."),
      fields: Array.from(seen, ([name, initial]) => ({ name, label: name, initial })),
      confirmLabel: tr("Continue"),
    });
    if (values === null) return null;
    return snippet.command.replace(pattern, (_full, name: string) => values[name] ?? "");
  }

  /** Honours the snippet's "confirm before run" option. */
  private async confirmSnippetRun(
    snippet: SnippetDto,
    command: string,
    target: { title: string; connectionId?: string | null },
  ): Promise<boolean> {
    if (this.isProtected(target)) return this.confirmProtectedRun(snippet.name, target.title, command);
    if (!snippet.confirm_before_run) return true;
    return dialogs.confirm({
      title: tr("Run snippet \"{name}\"?", { name: snippet.name }),
      message: tr("This will run on {targetName}:", { targetName: target.title }),
      detail: command,
      confirmLabel: tr("Run"),
    });
  }

  async runSnippetInActiveTerminal(snippet: SnippetDto, execute = true): Promise<void> {
    const target = this.resolveActiveTerminalTarget();

    if (!target?.sessionId) {
      this.showToast(tr("Switch to an active terminal or SSH tab first to run snippets"), "error");
      return;
    }

    const resolvedCommand = await this.resolveSnippetCommand(snippet);
    if (resolvedCommand === null) return;
    if (execute && !(await this.confirmSnippetRun(snippet, resolvedCommand, target))) return;
    const marksPaste = this.marksPaste(target.id);
    if (
      !execute &&
      (!marksPaste || this.isProtected(target)) &&
      /[\r\n]/.test(resolvedCommand) &&
      !(await dialogs.confirm({
        title: tr("Insert \"{name}\"?", { name: snippet.name }),
        message: marksPaste
          ? tr("{target} is in a protected environment.", { target: target.title })
          : tr("The program in this terminal cannot tell inserted text from typing: it would run every line except the last."),
        detail: resolvedCommand,
        confirmLabel: tr("Insert Anyway"),
        danger: true,
      }))
    ) {
      return;
    }

    try {
      const payload = execute ? `${resolvedCommand}\r` : pasted(resolvedCommand, marksPaste);
      await writePty(target.sessionId, payload);
      this.showToast(tr("Sent \"{name}\" to {title}", { name: snippet.name, title: target.title }));
    } catch (err) {
      this.showToast(err instanceof Error ? err.message : String(err), "error");
    }
  }

  async runScriptInActiveTerminal(script: ScriptDto): Promise<void> {
    const quotePosix = (p: string): string => `'${p.replace(/'/g, `'\\''`)}'`;

    const focusedTabId =
      this.splitMode !== "none" && this.focusedPane === "secondary" && this.secondaryTabId
        ? this.secondaryTabId
        : this.activeTabId;
    const active = this.tabs.find((t) => t.id === focusedTabId);
    const target = this.resolveActiveTerminalTarget();

    // Ansible playbooks always execute locally via `ansible-playbook`.
    // When invoked while a remote connection tab is active, target that host automatically
    // via inline inventory (`-i <host>,`) plus its username, port, key, and ProxyJump.
    if (script.kind === "ansible") {
      if (this.platform === "windows") {
        this.showToast(tr("Ansible does not run on Windows. Run the playbook from a Linux server."), "error");
        return;
      }
      const session = active?.kind === "workspace" ? this.activePane(active) : active;
      const activeConn =
        session?.connectionId && session.protocol !== "local"
          ? this.connections.find((c) => c.id === session.connectionId)
          : undefined;
      if (activeConn && this.isProtected({ connectionId: activeConn.id })) {
        if (!(await this.confirmProtectedRun(script.id, activeConn.name, script.content))) return;
      }

      let localTab =
        target && target.protocol === "local"
          ? target
          : this.tabs.find(
              (t) =>
                t.kind === "terminal" &&
                t.protocol === "local" &&
                t.sessionId &&
                t.status === "connected",
            );
      if (!localTab?.sessionId) {
        await this.openLocalShell();
        localTab = this.tabs.find(
          (t) => t.id === this.activeTabId && t.kind === "terminal" && t.sessionId,
        );
      }
      if (!localTab?.sessionId) {
        this.showToast(tr("Could not open Local Shell to run Ansible playbook"), "error");
        return;
      }

      const args = ["ansible-playbook", quotePosix(script.path)];
      if (activeConn?.host) {
        args.push("-i", quotePosix(`${activeConn.host},`));
        const inherited = this.inheritedLogin(activeConn.group_id);
        const username = activeConn.username || inherited.username;
        const keyPath = activeConn.ssh_key_path || inherited.ssh_key_path;
        if (username) {
          args.push("-u", quotePosix(username));
        }
        if (activeConn.port && activeConn.port !== 22) {
          args.push("-e", quotePosix(`ansible_port=${activeConn.port}`));
        }
        if (keyPath) {
          args.push("--private-key", quotePosix(keyPath));
        }
        if (activeConn.ssh_proxy_jump) {
          // Not as a variable, which Ansible would split at the space.
          args.push(quotePosix(`--ssh-common-args=-J ${activeConn.ssh_proxy_jump}`));
        }
      }

      try {
        await writePty(localTab.sessionId, `${args.join(" ")}\r`);
        this.focusTab(localTab.id);
        this.showToast(
          activeConn?.host
            ? tr("Running Ansible playbook \"{id}\" on {host}", { id: script.id, host: activeConn.host })
            : tr("Running Ansible playbook \"{id}\"", { id: script.id }),
        );
      } catch (err) {
        this.showToast(err instanceof Error ? err.message : String(err), "error");
      }
      return;
    }

    if (!target?.sessionId) {
      this.showToast(tr("Open a terminal or SSH session first to run scripts"), "error");
      return;
    }
    if (this.isProtected(target) && !(await this.confirmProtectedRun(script.id, target.title, script.content))) return;

    try {
      const isLocal = target.protocol === "local" || !target.connectionId;
      let payload: string;
      if (isLocal && this.platform === "windows") {
        const command = windowsScriptCommand(script);
        if (!command) {
          this.showToast(
            tr("Windows cannot run \"{id}\". Open a session with a Linux server and run it there.", { id: script.id }),
            "error",
          );
          return;
        }
        payload = `${command}\r`;
      } else if (isLocal) {
        if (script.kind === "python") {
          payload = `python3 ${quotePosix(script.path)}\r`;
        } else if (script.kind === "bash") {
          payload = `bash ${quotePosix(script.path)}\r`;
        } else {
          payload = `${quotePosix(script.path)}\r`;
        }
      } else {
        payload = `${remoteScriptCommand(script)}\r`;
      }
      await writePty(target.sessionId, payload);
      this.focusTab(target.id);
      this.showToast(tr("Running \"{id}\" in {title}", { id: script.id, title: target.title }));
    } catch (err) {
      this.showToast(err instanceof Error ? err.message : String(err), "error");
    }
  }

  async wipeHistory(): Promise<void> {
    try {
      await clearHistory();
      this.history = [];
      this.showToast(tr("Connection history cleared"));
    } catch (err) {
      this.showToast(err instanceof Error ? err.message : String(err), "error");
    }
  }

  async persistSettings(next: SettingsDto, silent = false): Promise<boolean> {
    try {
      const gaveAll = this.givesAllToAi;
      const settings = await saveSettings(next);
      this.guardBroadcast(() => (this.settings = settings));
      this.applyAppearanceSettings(this.settings);
      this.followSharing(gaveAll);
      if (!silent) {
        this.showToast(tr("Settings saved"));
      }
      return true;
    } catch (err) {
      this.showToast(err instanceof Error ? err.message : String(err), "error");
      return false;
    }
  }

  async resetSettingsToDefaults(): Promise<boolean> {
    try {
      const gaveAll = this.givesAllToAi;
      const settings = await resetAllSettings();
      this.guardBroadcast(() => (this.settings = settings));
      this.applyAppearanceSettings(this.settings);
      this.followSharing(gaveAll);
      await this.loadKeybindings();
      this.showToast(tr("Preferences reset to factory defaults"));
      return true;
    } catch (err) {
      this.showToast(err instanceof Error ? err.message : String(err), "error");
      return false;
    }
  }

  async runSshConfigImport(): Promise<{ imported: number; skipped: number } | null> {
    try {
      const res = await applySshConfigImport();
      this.applyInventory(res.inventory);
      this.showToast(tr("Imported {imported_count} hosts from ~/.ssh/config", { imported_count: res.imported_count }));
      return { imported: res.imported_count, skipped: res.skipped_duplicates };
    } catch (err) {
      this.showToast(err instanceof Error ? err.message : String(err), "error");
      return null;
    }
  }

  /** Imports the `chosen` connections of a source. Without them, only tells what the source has. */
  async runConnectionImport(
    sourceId: string,
    sourceName: string,
    filePath: string | null = null,
    passphrase: string | null = null,
    chosen: ImportKey[] | null = null,
    allowed: ImportedCommands[] = [],
  ): Promise<ImportAppliedDto | "needs_passphrase" | null> {
    try {
      const res = await runImportSource(sourceId, filePath, passphrase, chosen, allowed);
      if (res.preview || res.waiting.length > 0) return res;
      this.applyInventory(res.inventory);
      const dupText =
        res.skipped_duplicates > 0 ? tr(" ({skipped_duplicates} duplicates skipped)", { skipped_duplicates: res.skipped_duplicates }) : "";
      const updated = res.updated_count ?? 0;
      const done = [
        updated > 0 && trn(updated, "Updated {n} connection", "Updated {n} connections"),
        res.imported_count > 0
          ? trn(res.imported_count, "Imported {n} connection from {sourceName}{dupText}", "Imported {n} connections from {sourceName}{dupText}", { sourceName, dupText })
          : updated === 0 && tr("No new connections imported from {sourceName}{dupText}", { sourceName, dupText }),
      ];
      this.showToast(done.filter(Boolean).join(" · "));
      return res;
    } catch (err) {
      if (err instanceof BackendError && err.source === ENCRYPTED_EXPORT) return "needs_passphrase";
      this.showToast(err instanceof Error ? err.message : String(err), "error");
      return null;
    }
  }

  openNewConnectionModal(initialGroupId: string | null = null): void {
    this.editingConnection = null;
    this.newConnectionInitialGroupId = initialGroupId;
    this.newConnectionPickerOpen = true;
  }

  openConnectionFormWithProtocol(protocolId: string, defaultPort: number): void {
    this.editingConnection = null;
    this.editingClusterId = null;
    this.newConnectionInitialProtocol = { id: protocolId, port: defaultPort };
    this.connectionModalOpen = true;
  }

  openGroupModal(parentId: string | null = null): void {
    this.editingGroup = null;
    this.groupModalInitialParentId = parentId;
    this.groupModalOpen = true;
  }

  /** The Proxmox VE, Docker or script folder that is open in its wizard. */
  folderForm = $state<FolderDto | null>(null);

  openFolderForm(kind: FolderDto["kind"]): void {
    this.folderForm = createEmptyFolder(kind, this.newConnectionInitialGroupId);
  }

  async openEditFolderForm(groupId: string): Promise<void> {
    try {
      this.folderForm = await getFolder(groupId);
    } catch (err) {
      this.showToast(err instanceof Error ? err.message : String(err), "error");
    }
  }

  /** Tries a folder in its wizard. Returns null when the user stopped it. */
  async probeFolder(input: FolderDto, password: string | null): Promise<FolderProbeDto | null> {
    if (input.kind !== "script" && input.kind !== "mesh") {
      const check = () => checkFolderHostKeys(input);
      if (!(await this.trustServer(input.jump_host_id, check, tr("test \"{host}\"", { host: input.host })))) return null;
    }
    return probeFolder(input, password);
  }

  async persistFolder(input: FolderDto, password: string | null): Promise<boolean> {
    const isNew = !input.id;
    try {
      const saved = await this.saveWithPassword(input, () => saveFolder(input, password));
      if (!saved) return false;
      // It is read below, where what goes wrong is shown.
      if (input.kind === "mesh") this.deviceReads.set(saved.group_id, Date.now());
      this.applyInventory(saved.inventory);
      this.showEdited(!isNew ? tr("Updated \"{name}\"", { name: input.name }) : tr("Added \"{name}\"", { name: input.name }), saved);
      if (this.expandedGroups[saved.group_id]) {
        void this.refreshDynamicFolderById(saved.group_id);
      }
      return true;
    } catch (err) {
      this.showToast(err instanceof Error ? err.message : String(err), "error");
      return false;
    }
  }

  openEditGroupModal(group: GroupDto): void {
    if (group.cluster) {
      this.openEditClusterModal(group.id);
      return;
    }
    if (group.is_dynamic) {
      void this.openEditFolderForm(group.id);
      return;
    }
    this.editingGroup = group;
    this.groupModalInitialParentId = group.parent_id;
    this.groupModalOpen = true;
  }

  async updateGroupById(
    groupId: string,
    input: GroupInput,
    login: GroupLoginDto,
    password: string | null,
  ): Promise<boolean> {
    try {
      if (!(await this.prepareGroupPassword(groupId, input, password))) return false;
      const snap = await this.editWithPasswords((...force) =>
        updateGroup(groupId, input, login, password, ...force),
      );
      if (!snap) return false;
      this.applyInventory(snap);
      this.showEdited(tr("Group \"{name}\" updated", { name: input.name }), snap);
      return true;
    } catch (err) {
      this.showToast(err instanceof Error ? err.message : String(err), "error");
      return false;
    }
  }

  /** What a connection in `groupId` inherits: each value from the nearest group that has it. */
  environmentOfGroup(groupId: string | null | undefined): string | null {
    return this.environmentsOfGroups.get(groupId ?? "") ?? null;
  }

  /** The environment of a connection, its own or that of its group. */
  environmentOf(connectionId: string | null | undefined): string | null {
    return this.environmentsOfConnections.get(connectionId ?? "") ?? null;
  }

  /** Whether the environment of the terminal is one in which Nook asks before risky actions. */
  isProtected(tab: { connectionId?: string | null } | null | undefined): boolean {
    const environment = this.environmentOf(tab?.connectionId);
    return environment !== null && isProtected(environment, this.settings.ui_environments);
  }

  /** Whether text of several lines has to be confirmed before it goes to a terminal, and to those it broadcasts to. */
  asksBeforePaste(tabId: string): boolean {
    return this.settings.terminal_confirm_multiline_paste || this.protectedAmong(tabId).length > 0;
  }

  /** The protected systems among a terminal and those it broadcasts to. */
  protectedAmong(tabId: string): string[] {
    const own = this.findTab(tabId);
    return [...(own ? [own] : []), ...this.broadcastTargets(tabId)].filter((t) => this.isProtected(t)).map((t) => t.title);
  }

  private confirmProtectedRun(name: string, target: string, command?: string): Promise<boolean> {
    return dialogs.confirm({
      title: tr("Run \"{name}\" on a protected system?", { name }),
      message: tr("{target} is in a protected environment.", { target }),
      detail: command,
      confirmLabel: tr("Run"),
      danger: true,
    });
  }

  /** Asks before typing goes to several terminals at once with a protected system among them. */
  private async confirmBroadcast(terminals: AppTab[]): Promise<boolean> {
    const guarded = terminals.filter((t) => this.isProtected(t));
    if (terminals.length < 2 || guarded.length === 0) return true;
    return dialogs.confirm({
      title: tr("Broadcast to protected systems?"),
      message: trn(terminals.length, "What you type will go to {n} terminal at once, also to these protected systems:", "What you type will go to {n} terminals at once, also to these protected systems:"),
      detail: guarded.map((t) => t.title).join("\n"),
      confirmLabel: tr("Broadcast"),
      danger: true,
    });
  }

  /** The terminal colors that a group gives to what is in it: each from the nearest group that has it. */
  terminalColorsOf(groupId: string | null | undefined): TerminalColorsDto {
    const found: TerminalColorsDto = { background: null, foreground: null, cursor: null };
    const seen = new Set<string>();
    for (let id = groupId; id && !seen.has(id); ) {
      seen.add(id);
      const group = this.groups.find((g) => g.id === id);
      found.background ||= group?.theme?.background ?? null;
      found.foreground ||= group?.theme?.foreground ?? null;
      found.cursor ||= group?.theme?.cursor ?? null;
      id = group?.parent_id ?? null;
    }
    return found;
  }

  inheritedLogin(groupId: string | null): GroupLoginDto {
    const found: GroupLoginDto = {
      username: null,
      domain: null,
      has_password: false,
      ssh_key_path: null,
      ssh_jump_host_id: null,
    };
    const seen = new Set<string>();
    for (let id = groupId; id && !seen.has(id); ) {
      seen.add(id);
      const group = this.groups.find((g) => g.id === id);
      const login = group?.login;
      found.username ||= login?.username ?? null;
      found.domain ||= login?.domain ?? null;
      found.has_password ||= login?.has_password ?? false;
      found.ssh_key_path ||= login?.ssh_key_path ?? null;
      found.ssh_jump_host_id ||= login?.ssh_jump_host_id ?? null;
      id = group?.parent_id ?? null;
    }
    return found;
  }

  async deleteGroupById(group: GroupDto, skipConfirm = false): Promise<void> {
    if (!skipConfirm) {
      const ok = await dialogs.confirm({
        title: tr("Delete group \"{name}\"?", { name: group.name }),
        message: group.cluster
          ? tr("Its namespaces and pods leave the sidebar. Nothing changes in the cluster.")
          : group.is_dynamic
            ? tr("The connections that it lists leave the sidebar. Nothing changes on the server.")
            : tr("Connections inside will be moved to the parent group."),
        confirmLabel: tr("Delete"),
        danger: true,
      });
      if (!ok) return;
    }
    try {
      const snap = await this.editWithPasswords((...force) => deleteGroup(group.id, ...force));
      if (!snap) return;
      this.applyInventory(snap);
      this.showEdited(tr("Deleted group \"{name}\"", { name: group.name }), snap);
    } catch (err) {
      this.showToast(err instanceof Error ? err.message : String(err), "error");
    }
  }

  openEditConnectionModal(conn: ConnectionDto): void {
    // A pod has no settings of its own: they are those of its cluster.
    const cluster = this.clusterOfPod(conn);
    if (cluster) {
      this.openEditClusterModal(cluster.id);
      return;
    }
    this.newConnectionInitialProtocol = null;
    this.editingConnection = conn;
    this.connectionModalOpen = true;
  }

  openDuplicateWizardModal(conn: ConnectionDto): void {
    this.newConnectionInitialProtocol = null;
    this.duplicateSourceId = conn.id;
    this.editingConnection = { ...conn, id: "", name: tr("{name} (Copy)", { name: conn.name }) };
    this.connectionModalOpen = true;
  }

  openConnectionActionModal(
    kind:
      | "rename"
      | "move"
      | "duplicate_range"
      | "edit_remote_file"
      | "setup_key_auth"
      | "execute_snippet"
      | "run_local_script"
      | "session_log"
      | "change_several"
      | "move_several",
    connection: ConnectionDto,
  ): void {
    this.connectionActionModal = { kind, connection };
  }

  async toggleFavorite(conn: ConnectionDto): Promise<void> {
    try {
      const snap = await toggleConnectionFavorite(conn.id);
      this.applyInventory(snap);
      this.showToast(
        conn.is_pinned ? tr("Removed \"{name}\" from Favorites", { name: conn.name }) : tr("Added \"{name}\" to Favorites", { name: conn.name }),
      );
    } catch (err) {
      this.showToast(err instanceof Error ? err.message : String(err), "error");
    }
  }

  /** The saved connections and workspaces of the open tabs that are not favorites yet. */
  tabsToFavorite(): { connections: ConnectionDto[]; workspaces: WorkspaceDto[] } {
    return {
      connections: this.connections.filter((c) => !c.is_pinned && this.tabs.some((t) => t.connectionId === c.id)),
      workspaces: this.workspaces.filter((w) => !w.favorite && this.tabs.some((t) => t.workspaceId === w.id)),
    };
  }

  async addTabsToFavorites(): Promise<void> {
    const { connections, workspaces } = this.tabsToFavorite();
    let added = 0;
    if (connections.length > 0) {
      const ids = connections.map((c) => c.id);
      try {
        this.applyInventory(await addConnectionsToFavorites(ids));
      } catch (err) {
        this.showToast(err instanceof Error ? err.message : String(err), "error");
        return;
      }
      added = this.connections.filter((c) => c.is_pinned && ids.includes(c.id)).length;
    }
    const problem = workspaces.length > 0 ? this.workspacesError : null;
    if (workspaces.length > 0 && !problem) {
      const ids = workspaces.map((w) => w.id);
      this.commitWorkspaces(this.workspaces.map((w) => (ids.includes(w.id) ? { ...w, favorite: true } : w)));
      added += workspaces.length;
    }
    const done = added > 0 ? [trn(added, "Added {n} favorite", "Added {n} favorites")] : [];
    this.showToast([...done, ...(problem ? [trBackend(problem)] : [])].join("\n"), problem ? "error" : "info");
  }

  async renameConnectionById(connectionId: string, newName: string): Promise<boolean> {
    try {
      const snap = await this.editWithPasswords((...force) =>
        renameConnection(connectionId, newName, ...force),
      );
      if (!snap) return false;
      this.applyInventory(snap);
      this.showEdited(tr("Renamed to \"{newName}\"", { newName: newName.trim() }), snap);
      return true;
    } catch (err) {
      this.showToast(err instanceof Error ? err.message : String(err), "error");
      return false;
    }
  }

  async moveConnectionToGroup(
    connectionId: string,
    targetGroupId: string | null,
    beforeConnectionId: string | null = null,
  ): Promise<boolean> {
    try {
      const snap = await this.editWithPasswords((...force) =>
        moveConnections([connectionId], targetGroupId, beforeConnectionId, ...force),
      );
      if (!snap) return false;
      this.applyInventory(snap);
      if (targetGroupId) {
        this.expandedGroups = { ...this.expandedGroups, [targetGroupId]: true };
      }
      this.showEdited(beforeConnectionId ? tr("Connection reordered") : tr("Connection moved"), snap);
      return true;
    } catch (err) {
      this.showToast(err instanceof Error ? err.message : String(err), "error");
      return false;
    }
  }

  async duplicateConnectionById(conn: ConnectionDto): Promise<void> {
    try {
      const snap = await duplicateConnection(conn.id, tr("{name} (Copy)", { name: conn.name }));
      this.applyInventory(snap);
      this.showToast(tr("Duplicated \"{name}\"", { name: conn.name }));
    } catch (err) {
      this.showToast(err instanceof Error ? err.message : String(err), "error");
    }
  }

  async duplicateConnectionRangeById(
    connectionId: string,
    nameTemplate: string,
    hostTemplate: string,
    start: number,
    end: number,
  ): Promise<boolean> {
    try {
      const snap = await duplicateConnectionRange(
        connectionId,
        nameTemplate,
        hostTemplate,
        start,
        end,
      );
      this.applyInventory(snap);
      const count = Math.max(0, end - start + 1);
      this.showToast(trn(count, "Created {n} connection", "Created {n} connections"));
      return true;
    } catch (err) {
      this.showToast(err instanceof Error ? err.message : String(err), "error");
      return false;
    }
  }

  async checkOnline(conn: ConnectionDto): Promise<void> {
    const prevTimer = this.onlineCheckTimers.get(conn.id);
    if (prevTimer) {
      clearTimeout(prevTimer);
      this.onlineCheckTimers.delete(conn.id);
    }
    this.onlineCheckMap = { ...this.onlineCheckMap, [conn.id]: "checking" };
    try {
      const res = await checkConnectionOnline(conn.id);
      this.onlineCheckMap = {
        ...this.onlineCheckMap,
        [conn.id]: res.online ? "online" : "offline",
      };
      this.showToast(res.message, res.online ? "info" : "error");
    } catch (err) {
      this.onlineCheckMap = { ...this.onlineCheckMap, [conn.id]: "offline" };
      this.showToast(err instanceof Error ? err.message : String(err), "error");
    }
    const timer = setTimeout(() => {
      this.onlineCheckTimers.delete(conn.id);
      if (conn.id in this.onlineCheckMap) {
        const next = { ...this.onlineCheckMap };
        delete next[conn.id];
        this.onlineCheckMap = next;
      }
    }, 15_000);
    this.onlineCheckTimers.set(conn.id, timer);
  }

  /** Starts, stops or restarts the Docker container of a connection. Asks before what ends its sessions. */
  async containerAction(conn: ConnectionDto, action: ContainerAction): Promise<void> {
    // The connection may have been given another name than the container that stops.
    const container = conn.docker_container ?? conn.name;
    const name = container === conn.name ? container : `${conn.name} (${container})`;
    if (action !== "start") {
      const stop = action === "stop";
      const ok = await dialogs.confirm({
        title: stop ? tr("Stop the container \"{name}\"?", { name }) : tr("Restart the container \"{name}\"?", { name }),
        message: stop
          ? tr("What runs in it stops, and its open sessions end.")
          : tr("What runs in it stops for a moment, and its open sessions end."),
        confirmLabel: stop ? tr("Stop Container") : tr("Restart"),
        danger: true,
      });
      if (!ok) return;
    }
    const texts = {
      start: [tr("Starting {name}…", { name }), tr("{name} was started", { name })],
      stop: [tr("Stopping {name}…", { name }), tr("{name} was stopped", { name })],
      restart: [tr("Restarting {name}…", { name }), tr("{name} was restarted", { name })],
    }[action];
    try {
      if (!(await this.prepareConnection(conn, tr("connect to \"{name}\"", { name })))) return;
      this.showToast(texts[0], "info");
      await containerAction(conn.id, action);
      this.showToast(texts[1], "info");
    } catch (err) {
      this.showToast(err instanceof Error ? err.message : String(err), "error");
    }
  }

  async wake(conn: ConnectionDto): Promise<void> {
    try {
      await wakeConnection(conn.id);
      this.showToast(tr("Wake-up packet sent to {name}. It may take a minute to start.", { name: conn.name }), "info");
    } catch (err) {
      this.showToast(err instanceof Error ? err.message : String(err), "error");
    }
  }

  async ensureConnectionVaultUnlocked(
    conn: Login,
    actionLabel: string,
  ): Promise<boolean> {
    if (!usesVault(conn)) return true;
    return this.unlockVaultFor(conn.name, actionLabel, () => checkConnectionSecret(conn.id));
  }

  private async isVaultLocked(login: Login): Promise<boolean> {
    if (!usesVault(login)) return false;
    // Without an answer the terminal asks for the password.
    return checkConnectionSecret(login.id).then((info) => Boolean(info?.needs_unlock), () => false);
  }

  /** The answer to the question on screen. */
  private vaultAnswer: Promise<boolean> = Promise.resolve(false);

  private askToUnlock(question: Omit<NonNullable<NookStore["vaultUnlockPrompt"]>, "resolve">): Promise<boolean> {
    this.vaultAnswer = new Promise((resolve) => {
      this.vaultUnlockPrompt = { ...question, resolve };
    });
    return this.vaultAnswer;
  }

  /** Asks to unlock the vault that `check` finds locked. Returns false when the user does not. */
  private async unlockVaultFor(
    name: string,
    actionLabel: string,
    check: () => Promise<ConnectionSecretInfoDto>,
  ): Promise<boolean> {
    let info: ConnectionSecretInfoDto;
    for (;;) {
      try {
        info = await check();
      } catch {
        return true;
      }
      if (!info?.needs_unlock) return true;
      if (!this.vaultUnlockPrompt) break;
      // One question at a time. Its answer may unlock this vault too.
      await this.vaultAnswer;
    }
    return this.askToUnlock({
      connectionName: name,
      actionLabel,
      backendLabel: info.backend_label,
      accountHint: info.account_hint ?? null,
      backendId: info.backend_id,
      profileId: info.profile_id ?? null,
      keyringLabel:
        info.keyring_label ??
        (/Mac/i.test(navigator.platform)
          ? "macOS Keychain"
          : /Win/i.test(navigator.platform)
            ? tr("Windows Encrypted Storage")
            : tr("System Keyring")),
    });
  }

  resolveVaultUnlockPrompt(unlocked: boolean): void {
    const prompt = this.vaultUnlockPrompt;
    this.vaultUnlockPrompt = null;
    prompt?.resolve(unlocked);
  }

  async promptUnlockVaultProfile(prof: {
    id: string;
    name: string;
    backend_type: string;
    backend_label: string;
    bitwarden_server_url?: string | null;
    kdbx_path?: string | null;
    pass_store_dir?: string | null;
  }): Promise<boolean> {
    const accountHint =
      prof.bitwarden_server_url || prof.kdbx_path || prof.pass_store_dir || null;
    const keyringLabel =
      this.platform === "macos"
        ? "macOS Keychain"
        : this.platform === "windows"
          ? tr("Windows Encrypted Storage")
          : tr("System Keyring");
    while (this.vaultUnlockPrompt) await this.vaultAnswer;
    return this.askToUnlock({
      connectionName: prof.name,
      actionLabel: tr("test \"{name}\"", { name: prof.name }),
      backendLabel: `${prof.backend_label} · ${prof.name}`,
      accountHint,
      backendId: prof.backend_type,
      profileId: prof.id,
      keyringLabel,
    });
  }

  async copyConnectionPassword(conn: ConnectionDto): Promise<void> {
    try {
      let res = await copyConnectionPasswordNative(conn.id);
      if (res.needs_unlock) {
        const unlocked = await this.ensureConnectionVaultUnlocked(
          conn,
          tr("copy password for \"{name}\"", { name: conn.name }),
        );
        if (!unlocked) return;
        res = await copyConnectionPasswordNative(conn.id);
      }
      this.showToast(res.message, res.copied ? "info" : "error");
    } catch (err) {
      this.showToast(err instanceof Error ? err.message : String(err), "error");
    }
  }

  /** The screenshot that was just taken, when the settings ask to show it. */
  screenshotPreview = $state<{ path: string; dataUrl: string } | null>(null);

  async copyText(label: string, text: string): Promise<void> {
    try {
      await navigator.clipboard.writeText(text);
      this.showToast(tr("Copied {label}", { label }));
    } catch {
      try {
        await copyTextNative(text);
        this.showToast(tr("Copied {label}", { label }));
      } catch {
        this.showToast(tr("Unable to write to clipboard"), "error");
      }
    }
  }

  async copyConnectionCommand(conn: ConnectionDto): Promise<void> {
    try {
      const cmd = await getConnectionCommandPreview(conn.id);
      await this.copyText(tr("connection command"), cmd);
    } catch (err) {
      this.showToast(err instanceof Error ? err.message : String(err), "error");
    }
  }

  async openConnectionTool(
    conn: ConnectionDto,
    toolKind: ConnectionToolKind,
    arg: string | null = null,
  ): Promise<boolean> {
    return (await this.openToolTab(conn, toolKind, arg)) !== null;
  }

  /** Runs a tool in a new tab, and returns the tab once the tool has started. */
  private async openToolTab(
    conn: ConnectionDto,
    toolKind: ConnectionToolKind,
    arg: string | null,
  ): Promise<string | null> {
    if (!(await this.prepareConnection(conn, tr("connect to \"{name}\"", { name: conn.name })))) return null;
    const toolArg = toolKind === "browser_tunnel" ? await this.freeSocksPort() : arg;
    const { tabId, started } = await this.openTerminalTab(
      { kind: "tool", connectionId: conn.id, toolKind, arg: toolArg },
      { title: conn.name, protocol: conn.protocol },
    );
    return started ? tabId : null;
  }

  /** The windows that browse through a server, by connection, each with the tab of its proxy. */
  private serverBrowsers = new Map<string, { label: string; tabId: string; ownsTab: boolean }>();
  private openingBrowsers = new Set<string>();

  /** Opens a window whose pages go through the server. Each server has one. */
  async browseThrough(conn: ConnectionDto): Promise<void> {
    if (this.openingBrowsers.has(conn.id)) return;
    this.openingBrowsers.add(conn.id);
    try {
      const open = this.serverBrowsers.get(conn.id);
      if (open) await focusServerBrowser(open.label);
      else await this.openBrowserThrough(conn);
    } catch (err) {
      this.showToast(err instanceof Error ? err.message : String(err), "error");
    } finally {
      this.openingBrowsers.delete(conn.id);
    }
  }

  private async openBrowserThrough(conn: ConnectionDto): Promise<void> {
    const running = this.sessionTabs().find(
      (t) =>
        t.connectionId === conn.id &&
        isProxyTab(t) &&
        (t.status === "connected" || t.status === "connecting"),
    );
    const tabId = running?.id ?? (await this.openToolTab(conn, "browser_tunnel", null));
    // A failed login is explained in the tab.
    const tab = tabId ? await this.whenConnected(tabId) : null;
    if (tab?.launch?.kind !== "tool" || !(await this.proxyAnswers(tab.id))) return;
    const ownsTab = !running;
    let label: string;
    try {
      label = await openServerBrowser(conn.id, conn.name, tr("Cancel"), Number(tab.launch.arg));
    } catch (err) {
      if (ownsTab) await this.closeTab(tab.id, true, false);
      throw err;
    }
    if (!this.findTab(tab.id)) {
      // Closed meanwhile.
      await closeServerBrowser(label);
      return;
    }
    this.serverBrowsers.set(conn.id, { label, tabId: tab.id, ownsTab });
  }

  /**
   * Waits for the proxy of a tab, and tells whether it is there. On Windows a tab counts as
   * connected from the start, while `ssh` opens the proxy only after the login.
   */
  private async proxyAnswers(tabId: string): Promise<boolean> {
    if (this.platform !== "windows") return true;
    const session = this.findTab(tabId)?.sessionId;
    for (;;) {
      const tab = this.findTab(tabId);
      if (tab?.status !== "connected" || tab.sessionId !== session || tab.launch?.kind !== "tool") return false;
      const proxy = await testHostPort("127.0.0.1", Number(tab.launch.arg)).catch(() => null);
      if (proxy?.online) return true;
      await new Promise((resolve) => setTimeout(resolve, 400));
    }
  }

  /** A window that browsed through a server is gone: so is the tunnel that was opened for it. */
  async serverBrowserClosed(label: string): Promise<void> {
    for (const [connectionId, browser] of this.serverBrowsers) {
      if (browser.label !== label) continue;
      this.serverBrowsers.delete(connectionId);
      if (browser.ownsTab) await this.closeTab(browser.tabId, true, false);
      return;
    }
  }

  /** Tells the window that uses this tab whether its tunnel is up. */
  private reportTunnel(tabId: string, status: AppTab["status"]): void {
    for (const browser of this.serverBrowsers.values()) {
      if (browser.tabId !== tabId) continue;
      const tell = (open: boolean) => setServerBrowserTunnel(browser.label, open).catch(() => undefined);
      if (status !== "connected") void tell(false);
      else void this.proxyAnswers(tabId).then((open) => (open ? tell(true) : undefined));
    }
  }

  private closeBrowserOf(tabId: string): void {
    for (const [connectionId, browser] of this.serverBrowsers) {
      if (browser.tabId !== tabId) continue;
      this.serverBrowsers.delete(connectionId);
      void closeServerBrowser(browser.label).catch(() => undefined);
    }
  }

  /** The first local port from 1080 on which nothing listens, so that every proxy has its own. */
  private async freeSocksPort(): Promise<string> {
    for (let port = 1080; port < 1090; port += 1) {
      const taken = await testHostPort("127.0.0.1", port).catch(() => null);
      if (!taken?.online) return String(port);
    }
    return "1080";
  }

  async executeSnippetOnConnection(conn: ConnectionDto, snippet: SnippetDto): Promise<void> {
    const resolvedCommand = await this.resolveSnippetCommand(snippet);
    if (resolvedCommand === null) return;
    if (!(await this.confirmSnippetRun(snippet, resolvedCommand, { title: conn.name, connectionId: conn.id }))) return;

    const existing = this.sessionTabs().find(
      (t) =>
        t.kind === "terminal" &&
        t.launch?.kind !== "tool" &&
        t.connectionId === conn.id &&
        t.sessionId &&
        t.status === "connected",
    );
    let tabId = existing?.id ?? null;
    if (tabId) {
      this.selectTab(tabId);
    } else {
      tabId = await this.openConnection(conn);
      if (!tabId) return;
      if (this.findTab(tabId)?.status === "connecting") {
        this.showToast(tr("\"{name}\" will run once {host} is connected", { name: snippet.name, host: conn.name }));
      }
    }

    // While the user is still logging in, the command would end up in the password prompt.
    const target = await this.whenConnected(tabId);
    if (!target?.sessionId) {
      this.showToast(tr("\"{name}\" was not run: {host} is not connected", { name: snippet.name, host: conn.name }), "error");
      return;
    }
    try {
      await writePty(target.sessionId, `${resolvedCommand}\r`);
      this.showToast(tr("Sent \"{name}\" to {host}", { name: snippet.name, host: conn.name }));
    } catch (err) {
      this.showToast(err instanceof Error ? err.message : String(err), "error");
    }
  }

  toggleGroup(groupId: string): void {
    const next = !this.expandedGroups[groupId];
    this.expandedGroups = {
      ...this.expandedGroups,
      [groupId]: next,
    };
    void setGroupExpanded(groupId, next).catch(() => {});
    const read = this.clusterReads.get(groupId);
    if (next && read && Date.now() - read.at > 60_000) void this.refreshDynamicFolderById(groupId);
    const folder = this.groups.find((g) => g.id === groupId);
    if (next && folder?.mesh) this.readDevices(folder, 15_000);
  }

  cycleSortMode(): void {
    if (this.sortMode === "order") {
      this.sortMode = "name-asc";
      this.showToast(tr("Sorted A → Z"));
    } else if (this.sortMode === "name-asc") {
      this.sortMode = "name-desc";
      this.showToast(tr("Sorted Z → A"));
    } else {
      this.sortMode = "order";
      this.showToast(tr("Default order"));
    }
  }

  cycleProtocolFilter(): void {
    const order: ProtocolFilter[] = ["all", "ssh", "rdp", "vnc", "spice", "other"];
    const next = order[(order.indexOf(this.protocolFilter) + 1) % order.length];
    this.protocolFilter = next;
    this.showToast(next === "all" ? tr("Showing all protocols") : tr("Filter: {next}", { next: next.toUpperCase() }));
  }

  hasActiveFilters(): boolean {
    return (
      this.protocolFilter !== "all" ||
      this.filterTypes.length > 0 ||
      this.filterFavorites ||
      this.filterTags.length > 0
    );
  }

  toggleFilterType(kind: "active" | "proxmox" | "ssh" | "vnc_rdp"): void {
    if (this.filterTypes.includes(kind)) {
      this.filterTypes = this.filterTypes.filter((k) => k !== kind);
    } else {
      this.filterTypes = [...this.filterTypes, kind];
    }
  }

  toggleFilterTag(tag: string): void {
    if (this.filterTags.includes(tag)) {
      this.filterTags = this.filterTags.filter((t) => t !== tag);
    } else {
      this.filterTags = [...this.filterTags, tag];
    }
  }

  clearAllFilters(): void {
    this.protocolFilter = "all";
    this.filterTypes = [];
    this.filterFavorites = false;
    this.filterTags = [];
  }

  availableFilterTags(): string[] {
    const seen = new Map<string, string>();
    for (const c of this.connections) {
      for (const t of c.tags) {
        const trimmed = t.trim();
        if (trimmed && !seen.has(trimmed.toLowerCase())) {
          seen.set(trimmed.toLowerCase(), trimmed);
        }
      }
    }
    for (const g of this.groups) {
      if (g.parent_id === null) {
        const trimmed = g.name.trim();
        if (trimmed && !seen.has(trimmed.toLowerCase())) {
          seen.set(trimmed.toLowerCase(), trimmed);
        }
      }
    }
    return Array.from(seen.values()).sort((a, b) => a.localeCompare(b));
  }

  activeConnectionIds(): Set<string> {
    const ids = new Set<string>();
    for (const tab of [...this.tabs, ...this.sessionTabs(), ...this.movedTabs()]) {
      if (tab.connectionId && tab.status === "connected") ids.add(tab.connectionId);
    }
    return ids;
  }

  sharedConnectionIds(): Set<string> {
    const ids = new Set<string>();
    for (const tab of [...this.sessionTabs(), ...this.movedTabs()]) {
      if (
        tab.connectionId &&
        tab.status === "connected" &&
        tab.shareMode &&
        tab.shareMode !== "none"
      ) {
        ids.add(tab.connectionId);
      }
    }
    return ids;
  }

  /** What to look for: the text as it was typed or, when nothing has it, each of its words. */
  private searchedWords(): string[] {
    const text = searchable(this.searchQuery.trim());
    if (!/\s/.test(text)) return text ? [text] : [];
    const has = (other: string): boolean => searchable(other).includes(text);
    const isFound =
      this.connections.some((c) => has(c.name) || c.tags.some(has)) || this.groups.some((g) => has(g.name));
    return isFound ? [text] : text.split(/\s+/);
  }

  buildTree(): { roots: GroupTreeNode[]; ungrouped: ConnectionDto[] } {
    const words = this.searchedWords();
    const hasFilters = this.hasActiveFilters();
    const activeIds = this.activeConnectionIds();
    const groupById = new Map<string, GroupDto>(this.groups.map((g) => [g.id, g]));

    const isUnderProxmox = (groupId: string | null): boolean => {
      let cur = groupId;
      let guard = 0;
      while (cur && guard < 16) {
        const g = groupById.get(cur);
        if (!g) break;
        if (g.is_proxmox || g.name.toLowerCase().includes("proxmox")) return true;
        cur = g.parent_id;
        guard += 1;
      }
      return false;
    };

    const ancestorNames = (groupId: string | null): Set<string> => {
      const names = new Set<string>();
      let cur = groupId;
      let guard = 0;
      while (cur && guard < 16) {
        const g = groupById.get(cur);
        if (!g) break;
        names.add(g.name.trim().toLowerCase());
        cur = g.parent_id;
        guard += 1;
      }
      return names;
    };

    // A group found by its name shows all that it holds, unless there are filters too.
    const namesOfGroups = new Map<string, string>();
    const groupNames = (id: string | null, depth = 0): string => {
      const group = id && !hasFilters && depth < 64 ? groupById.get(id) : undefined;
      if (!group) return "";
      let names = namesOfGroups.get(group.id);
      if (names === undefined) {
        // A line for each, so that no word is found across two of them.
        names = `${groupNames(group.parent_id, depth + 1)}\n${searchable(group.name)}`;
        namesOfGroups.set(group.id, names);
      }
      return names;
    };

    const isHidden = (c: ConnectionDto): boolean =>
      this.deviceOnline(c) === false && groupById.get(c.group_id ?? "")?.hides_offline === true;

    const matchesFilter = (c: ConnectionDto): boolean => {
      if (this.protocolFilter !== "all") {
        if (this.protocolFilter === "other") {
          if (["ssh", "rdp", "vnc", "spice"].includes(c.protocol)) return false;
        } else if (c.protocol !== this.protocolFilter) {
          return false;
        }
      }
      if (this.filterTypes.length > 0) {
        const matchesType = this.filterTypes.some((ft) => {
          if (ft === "active") return activeIds.has(c.id);
          if (ft === "proxmox") return isUnderProxmox(c.group_id);
          if (ft === "ssh") return c.protocol === "ssh";
          if (ft === "vnc_rdp") {
            return isDesktopProtocol(c.protocol);
          }
          return true;
        });
        if (!matchesType) return false;
      }
      if (this.filterFavorites && !c.is_pinned) {
        return false;
      }
      if (this.filterTags.length > 0) {
        const connTags = new Set(c.tags.map((t) => t.trim().toLowerCase()));
        const ancestors = ancestorNames(c.group_id);
        const matchesTag = this.filterTags.some((ft) => {
          const low = ft.toLowerCase();
          return connTags.has(low) || ancestors.has(low);
        });
        if (!matchesTag) return false;
      }
      if (words.length === 0) return true;
      const texts = [c.name, c.host, c.protocol, ...c.tags].map(searchable);
      const groups = groupNames(c.group_id);
      return words.every((word) => groups.includes(word) || texts.some((text) => text.includes(word)));
    };

    const sortConns = (list: ConnectionDto[]): ConnectionDto[] => {
      const copy = [...list];
      if (this.sortMode === "name-asc") {
        copy.sort((a, b) => byName.compare(a.name, b.name));
      } else if (this.sortMode === "name-desc") {
        copy.sort((a, b) => byName.compare(b.name, a.name));
      } else {
        copy.sort((a, b) => a.sort_order - b.sort_order || byName.compare(a.name, b.name));
      }
      return copy;
    };

    const sortGroups = (list: GroupDto[]): GroupDto[] => {
      const copy = [...list];
      if (this.sortMode === "name-asc") {
        copy.sort((a, b) => byName.compare(a.name, b.name));
      } else if (this.sortMode === "name-desc") {
        copy.sort((a, b) => byName.compare(b.name, a.name));
      } else {
        copy.sort((a, b) => a.sort_order - b.sort_order || byName.compare(a.name, b.name));
      }
      return copy;
    };

    const byGroup = new Map<string, ConnectionDto[]>();
    const ungrouped: ConnectionDto[] = [];

    // When the groups could not be read, what is in them is shown without them.
    const known = new Set(this.groups.map((g) => g.id));
    for (const conn of this.connections) {
      if (isHidden(conn)) continue;
      if (!matchesFilter(conn)) continue;
      if (conn.group_id && known.has(conn.group_id)) {
        const list = byGroup.get(conn.group_id) ?? [];
        list.push(conn);
        byGroup.set(conn.group_id, list);
      } else {
        ungrouped.push(conn);
      }
    }

    const childrenByParent = new Map<string | null, GroupDto[]>();
    for (const g of this.groups) {
      const key = g.parent_id;
      const list = childrenByParent.get(key) ?? [];
      list.push(g);
      childrenByParent.set(key, list);
    }

    const buildNode = (group: GroupDto): GroupTreeNode | null => {
      const childGroups = sortGroups(childrenByParent.get(group.id) ?? []);
      const children: GroupTreeNode[] = [];
      for (const cg of childGroups) {
        const built = buildNode(cg);
        if (built) children.push(built);
      }
      const conns = sortConns(byGroup.get(group.id) ?? []);

      if (words.length > 0 || hasFilters) {
        const names = groupNames(group.id);
        const groupNameMatches = words.length > 0 && names !== "" && words.every((word) => names.includes(word));
        if (children.length === 0 && conns.length === 0 && !groupNameMatches) {
          return null;
        }
      }

      return { group, children, connections: conns };
    };

    const roots: GroupTreeNode[] = [];
    for (const rg of sortGroups(childrenByParent.get(null) ?? [])) {
      const node = buildNode(rg);
      if (node) roots.push(node);
    }

    return { roots, ungrouped: sortConns(ungrouped) };
  }

  /** The connection selected last. Setting it drops the others. */
  get selectedConnectionId(): string | null {
    return this.lastSelectedId;
  }

  set selectedConnectionId(id: string | null) {
    this.lastSelectedId = id;
    this.selectedConnectionIds = id ? [id] : [];
  }

  selectedConnections(): ConnectionDto[] {
    const ids = new Set(this.selectedConnectionIds);
    return this.connections.filter((c) => ids.has(c.id));
  }

  /** The connections of the sidebar, as they are listed: those of closed groups are left out. */
  private listedConnectionIds(): string[] {
    const tree = this.buildTree();
    const allOpen = this.searchQuery.trim().length > 0 || this.hasActiveFilters();
    const ids: string[] = [];
    const visit = (node: GroupTreeNode): void => {
      if (!allOpen && !this.expandedGroups[node.group.id]) return;
      node.children.forEach(visit);
      ids.push(...node.connections.map((c) => c.id));
    };
    tree.roots.forEach(visit);
    return [...ids, ...tree.ungrouped.map((c) => c.id)];
  }

  /** A click in the sidebar: with Cmd or Ctrl it adds or removes one, with Shift all up to it. */
  selectConnection(id: string, e: { metaKey: boolean; ctrlKey: boolean; shiftKey: boolean }): void {
    const last = this.lastSelectedId;
    if (e.shiftKey && last) {
      const listed = this.listedConnectionIds();
      const [from, to] = [listed.indexOf(last), listed.indexOf(id)];
      if (from >= 0 && to >= 0) {
        // The start stays, so that another Shift+click changes the end.
        this.selectedConnectionIds = listed.slice(Math.min(from, to), Math.max(from, to) + 1);
        return;
      }
    }
    if (e.metaKey || e.ctrlKey) {
      const others = this.selectedConnectionIds.filter((s) => s !== id);
      const wasSelected = others.length < this.selectedConnectionIds.length;
      this.selectedConnectionIds = wasSelected ? others : [...others, id];
      this.lastSelectedId = wasSelected ? (others.at(-1) ?? null) : id;
      return;
    }
    this.selectedConnectionId = id;
  }

  /** Selects every connection of the sidebar; `id` stays the one from which Shift goes on. */
  selectListedConnections(id: string | undefined): void {
    this.selectedConnectionIds = this.listedConnectionIds();
    this.lastSelectedId = id ?? this.selectedConnectionIds[0] ?? null;
  }

  /** Opens the menu of a connection, or of all the selected ones if it is one of them. */
  openConnectionMenu(connection: ConnectionDto, x: number, y: number): void {
    this.groupContextMenu = null;
    this.tabContextMenu = null;
    if (!this.selectedConnectionIds.includes(connection.id)) {
      this.selectedConnectionId = connection.id;
    }
    this.contextMenu = { x, y, connection };
  }

  selectTab(id: string): void {
    const workspace = this.workspaceOf(id);
    if (workspace) this.setActivePane(workspace.id, id);
    const tabId = workspace?.id ?? id;
    this.settingsOpen = false;
    if (this.splitMode !== "none" && this.focusedPane === "secondary") {
      if (tabId === this.activeTabId) {
        this.focusedPane = "primary";
        return;
      }
      this.secondaryTabId = tabId;
      return;
    }
    if (this.splitMode !== "none" && tabId === this.secondaryTabId) {
      this.focusedPane = "secondary";
      return;
    }
    this.activeTabId = tabId;
  }

  /** Every session, whether it has a tab of its own or a pane in a workspace. */
  sessionTabs(): AppTab[] {
    return this.tabs.flatMap((t) =>
      t.kind === "workspace" ? (t.workspacePanes ?? []).map((p) => p.tab) : [t],
    );
  }

  findTab(tabId: string): AppTab | undefined {
    return this.tabs.find((t) => t.id === tabId) ?? this.sessionTabs().find((t) => t.id === tabId);
  }

  /** The workspace that has this session in one of its panes. */
  workspaceOf(tabId: string): AppTab | undefined {
    return this.tabs.find((t) => t.workspacePanes?.some((p) => p.tab.id === tabId));
  }

  /** Changes a tab, or the tab inside a workspace pane. */
  private patchTab(tabId: string, patch: Partial<AppTab>): void {
    this.tabs = this.tabs.map((t) => {
      if (t.id === tabId) return { ...t, ...patch };
      if (!t.workspacePanes?.some((p) => p.tab.id === tabId)) return t;
      return {
        ...t,
        workspacePanes: t.workspacePanes.map((p) =>
          p.tab.id === tabId ? { ...p, tab: { ...p.tab, ...patch } } : p,
        ),
      };
    });
    if (patch.status && patch.status !== "connecting") this.settleWaiters(tabId);
    if (patch.status) this.reportTunnel(tabId, patch.status);
  }

  private settleWaiters(tabId: string): void {
    const waiters = this.connectionWaiters.get(tabId) ?? [];
    this.connectionWaiters.delete(tabId);
    for (const settle of waiters) settle();
  }

  /** Waits until a session is past its login; `null` when it ended before that. */
  private async whenConnected(tabId: string): Promise<AppTab | null> {
    if (this.findTab(tabId)?.status === "connecting") {
      await new Promise<void>((settle) => {
        this.connectionWaiters.set(tabId, [...(this.connectionWaiters.get(tabId) ?? []), settle]);
      });
    }
    const tab = this.findTab(tabId);
    return tab?.status === "connected" ? tab : null;
  }

  /** Opens a tab that is still connecting, then starts its session. */
  private async openTerminalTab(
    launch: SessionLaunch,
    { title, protocol }: { title: string; protocol: string },
    password: string | null = null,
    behind = false,
  ): Promise<{ tabId: string; started: boolean }> {
    const tabId = `pty-${this.nextLaunchId()}`;
    const tab: AppTab = {
      id: tabId,
      kind: "terminal",
      title,
      protocol,
      connectionId: "connectionId" in launch ? launch.connectionId : undefined,
      status: "connecting",
      startedAt: new Date().toISOString(),
      launch,
    };
    if (behind) this.tabs = this.withNewTab(tab);
    else this.activateNewTab(tab);
    return { tabId, started: await this.startSession(tabId, launch, password) };
  }

  private nextLaunchId(): string {
    this.launchCounter += 1;
    return `${Date.now().toString(36)}-${this.launchCounter}`;
  }

  private spawn(
    tabId: string,
    launch: SessionLaunch,
    launchId: string,
    password: string | null,
  ): Promise<SpawnedSession> {
    // A terminal that already has text keeps its size: the program may ask where the cursor is.
    const { cols, rows } = this.terminalHandles.get(tabId)?.getPlace?.() ?? { cols: 100, rows: 30 };
    switch (launch.kind) {
      case "local":
        return spawnLocalShell(cols, rows);
      case "bitwarden_login":
        return spawnBitwardenLogin(launch.profileId, cols, rows);
      case "connection":
        return spawnConnection(
          launch.connectionId,
          cols,
          rows,
          launchId,
          launch.asSsh,
          launch.container,
          launch.logs,
        );
      case "quick":
        return spawnQuickConnect(launch.target, cols, rows, launch.protocol, password);
      case "tool":
        return spawnConnectionTool(launch.connectionId, launch.toolKind, launch.arg, 110, 32);
    }
  }

  /** Starts the session of a tab already on screen; a failure is shown in the tab. */
  private async startSession(
    tabId: string,
    launch: SessionLaunch,
    password: string | null = null,
  ): Promise<boolean> {
    const launchId = this.nextLaunchId();
    this.pendingLaunches.set(tabId, launchId);
    this.patchTab(tabId, { status: "connecting", error: undefined });
    const isCurrent = (): boolean => this.pendingLaunches.get(tabId) === launchId;
    try {
      const spawned = await this.spawn(tabId, launch, launchId, password);
      if (!isCurrent()) {
        // Closed or cancelled meanwhile.
        await closePty(spawned.session_id).catch(() => {});
        return false;
      }
      this.pendingLaunches.delete(tabId);
      const before = this.findTab(tabId);
      const takesTitle = !before?.sessionId && !before?.renamed;
      this.patchTab(tabId, {
        sessionId: spawned.session_id,
        commandPreview: spawned.command_preview,
        status: spawned.connecting ? "connecting" : "connected",
        startedAt: new Date().toISOString(),
        recording: spawned.recording ?? false,
        ...(takesTitle ? { title: trBackend(spawned.title) } : {}),
      });
      if (spawned.warning) this.showToast(spawned.warning, "error");
      if (this.givesAllToAi) this.shareWithAll([this.findTab(tabId)]);
      else if ((this.findTab(tabId)?.shareMode ?? "none") !== "none") {
        void this.applyShareMode(tabId, "none");
      }
      return true;
    } catch (err) {
      if (!isCurrent()) return false;
      this.pendingLaunches.delete(tabId);
      this.patchTab(tabId, {
        status: "exited",
        error: err instanceof Error ? err.message : String(err),
      });
      return false;
    } finally {
      this.persistSessionRestoreSnapshot();
      void this.loadHistory();
    }
  }

  private cancelPendingLaunch(tabId: string): void {
    const launchId = this.pendingLaunches.get(tabId);
    if (!launchId) return;
    this.pendingLaunches.delete(tabId);
    void cancelLaunch(launchId).catch(() => {});
  }

  /** Brings a session tab to the front and moves keyboard focus into it. */
  focusTab(tabId: string): void {
    this.selectTab(tabId);
    if (!this.findTab(tabId)) return;
    this.focusRequest = { tabId, nonce: (this.focusRequest?.nonce ?? 0) + 1 };
  }

  /** The tab on screen; of a split view, the one the user is working in. */
  focusedTabId(): string {
    const inSecondary = this.splitMode !== "none" && this.focusedPane === "secondary";
    return (inSecondary && this.secondaryTabId) || this.activeTabId;
  }

  /** Goes to the tab after the one on screen, or before it with -1; after the last comes the first. */
  focusNextTab(step: 1 | -1): void {
    const at = this.tabs.findIndex((t) => t.id === this.focusedTabId());
    const next = this.tabs.at((at + step) % this.tabs.length);
    if (next) this.focusTab(next.id);
  }

  toggleSplit(mode: "right" | "down"): void {
    this.settingsOpen = false;
    if (this.splitMode === mode) {
      this.splitMode = "none";
      this.secondaryTabId = null;
      this.focusedPane = "primary";
      return;
    }
    this.splitMode = mode;
    if (this.secondaryTabId === this.activeTabId) {
      this.secondaryTabId = null;
    }
    this.focusedPane = "secondary";
  }

  startConnectionPointerDrag(conn: ConnectionDto, e: PointerEvent): void {
    if (e.button !== 0 || typeof window === "undefined") return;
    // Only engage pointer-drag when split view is open so standard HTML5 sidebar D&D keeps working smoothly.
    if (this.splitMode === "none") return;
    const startX = e.clientX;
    const startY = e.clientY;
    let active = false;

    const isOverSecondary = (x: number, y: number): boolean => {
      if (typeof document === "undefined" || !document.elementsFromPoint) return false;
      return document
        .elementsFromPoint(x, y)
        .some((el) => el instanceof HTMLElement && el.dataset.splitDrop === "secondary");
    };

    const onMove = (ev: PointerEvent) => {
      const dx = ev.clientX - startX;
      const dy = ev.clientY - startY;
      if (!active && Math.hypot(dx, dy) >= 6) {
        active = true;
        this.draggingConnectionId = conn.id;
      }
      if (active) {
        this.pointerDragConn = { conn, x: ev.clientX, y: ev.clientY };
        this.pointerOverSplit = isOverSecondary(ev.clientX, ev.clientY);
      }
    };

    const onUp = (ev: PointerEvent) => {
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
      window.removeEventListener("pointercancel", onUp);
      if (active) {
        const droppedOnSplit = isOverSecondary(ev.clientX, ev.clientY);
        this.pointerDragConn = null;
        this.pointerOverSplit = false;
        this.draggingConnectionId = null;
        if (droppedOnSplit) {
          this.focusedPane = "secondary";
          void this.openConnection(conn);
        }
      }
    };

    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
    window.addEventListener("pointercancel", onUp);
  }

  closeSplit(): void {
    this.splitMode = "none";
    this.secondaryTabId = null;
    this.focusedPane = "primary";
  }

  closePrimarySplitPane(): void {
    if (this.secondaryTabId) {
      this.activeTabId = this.secondaryTabId;
    }
    this.splitMode = "none";
    this.secondaryTabId = null;
    this.focusedPane = "primary";
  }

  swapSplitPanes(): void {
    if (this.splitMode === "none" || !this.secondaryTabId) return;
    const prevPrimary = this.activeTabId;
    this.activeTabId = this.secondaryTabId;
    this.secondaryTabId = prevPrimary;
  }

  private activateNewTab(tab: AppTab): void {
    this.settingsOpen = false;
    this.tabs = this.withNewTab(tab);
    if (this.splitMode !== "none" && this.focusedPane === "secondary") {
      this.secondaryTabId = tab.id;
    } else {
      this.activeTabId = tab.id;
    }
    if (
      (tab.kind !== "welcome" && this.settings.ui_auto_hide_sidebar_on_connect) ||
      (tab.kind === "workspace" && this.settings.ui_workspace_hide_sidebar_on_open)
    ) {
      this.sidebarOpen = false;
    }
    this.persistSessionRestoreSnapshot();
  }

  /** The tabs with a new one at the end, or where it was if the user is reopening it. */
  private withNewTab(tab: AppTab): AppTab[] {
    const closed = this.reopening;
    if (!closed || closed.tab.connectionId !== tab.connectionId || closed.tab.workspaceId !== tab.workspaceId) {
      return [...this.tabs, tab];
    }
    this.reopening = null;
    const { title, renamed, pinned, tabGroup } = closed.tab;
    const tabs = [...this.tabs];
    tabs.splice(closed.index, 0, { ...tab, pinned, tabGroup, ...(renamed ? { title, renamed } : {}) });
    return [...tabs.filter((t) => t.pinned), ...tabs.filter((t) => !t.pinned)];
  }

  openWelcomeTab(): void {
    this.settingsOpen = false;
    const existing = this.tabs.find((t) => t.kind === "welcome");
    if (existing) {
      this.selectTab(existing.id);
      return;
    }
    const tab: AppTab = {
      id: "welcome",
      kind: "welcome",
      title: tr("Welcome"),
      status: "connected",
    };
    this.tabs = [tab, ...this.tabs];
    this.selectTab(tab.id);
  }

  openWorkspacesHomeTab(): void {
    this.settingsOpen = false;
    const existing = this.tabs.find((t) => t.kind === "workspaces_home");
    if (existing) {
      this.selectTab(existing.id);
      return;
    }
    const tab: AppTab = {
      id: "workspaces-home",
      kind: "workspaces_home",
      title: tr("Workspaces"),
      status: "connected",
    };
    this.activateNewTab(tab);
  }

  openNewWorkspaceModal(): void {
    this.editingWorkspace = null;
    this.workspaceModalOpen = true;
  }

  openEditWorkspaceModal(ws: WorkspaceDto): void {
    this.editingWorkspace = ws;
    this.workspaceModalOpen = true;
  }

  /** What is written in the snippets panel and not saved, kept while the panel is not shown. */
  libraryDraft = $state.raw<LibraryDraft | null>(null);

  /** The script shown in the large editor; it writes to the draft of the small one. */
  expandedScript = $state.raw<ExpandedScript | null>(null);

  /** An assistant waits for the user to allow or deny something; shown above everything else. */
  mcpApprovalOpen = $state(false);

  /** Whether Escape is for the open form, and not for a dialog on top of it. */
  escapesForm(e: KeyboardEvent): boolean {
    return (
      e.key === "Escape" &&
      !e.defaultPrevented &&
      !e.isComposing &&
      !dialogs.current &&
      !this.hostKeyPrompt &&
      !this.vaultUnlockPrompt &&
      !this.environmentPrompt &&
      !this.mcpApprovalOpen
    );
  }

  closeWorkspaceModal(): void {
    this.workspaceModalOpen = false;
    this.editingWorkspace = null;
  }

  saveWorkspace(input: {
    id?: string | null;
    name: string;
    layout: WorkspaceLayout;
    customLayout?: CustomLayoutNode;
    connectionIds: string[];
  }): WorkspaceDto | null {
    const trimmed = input.name.trim() || tr("Untitled Workspace");
    const customLayout = input.layout === "custom" ? input.customLayout : undefined;
    if (input.id) {
      const updated = this.workspaces.map((w) =>
        w.id === input.id
          ? {
              ...w,
              name: trimmed,
              layout: input.layout,
              customLayout,
              connectionIds: [...input.connectionIds],
            }
          : w,
      );
      if (!this.commitWorkspaces(updated)) return null;
      const found = updated.find((w) => w.id === input.id)!;
      this.showToast(tr("Workspace \"{trimmed}\" updated", { trimmed }));
      return found;
    }
    const created: WorkspaceDto = {
      id: `ws-${Date.now()}-${Math.random().toString(36).slice(2, 7)}`,
      name: trimmed,
      layout: input.layout,
      customLayout,
      connectionIds: [...input.connectionIds],
      favorite: false,
    };
    if (!this.commitWorkspaces([...this.workspaces, created])) return null;
    this.showToast(tr("Workspace \"{trimmed}\" created", { trimmed }));
    return created;
  }

  cloneWorkspace(ws: WorkspaceDto): WorkspaceDto | null {
    const cloned: WorkspaceDto = {
      id: `ws-${Date.now()}-${Math.random().toString(36).slice(2, 7)}`,
      name: tr("{name} (Copy)", { name: ws.name }),
      layout: ws.layout,
      customLayout: ws.customLayout ? $state.snapshot(ws.customLayout) : undefined,
      connectionIds: [...ws.connectionIds],
      favorite: false,
    };
    if (!this.commitWorkspaces([...this.workspaces, cloned])) return null;
    this.showToast(tr("Cloned workspace \"{name}\"", { name: ws.name }));
    return cloned;
  }

  toggleWorkspaceFavorite(id: string): void {
    const target = this.workspaces.find((w) => w.id === id);
    if (!target) return;
    const favorite = !target.favorite;
    const next = this.workspaces.map((w) => (w.id === id ? { ...w, favorite } : w));
    if (!this.commitWorkspaces(next)) return;
    this.showToast(
      favorite ? tr("Added \"{name}\" to favorites", { name: target.name }) : tr("Removed \"{name}\" from favorites", { name: target.name }),
    );
  }

  async requestDeleteWorkspace(ws: WorkspaceDto): Promise<void> {
    const confirmed = await dialogs.confirm({
      title: tr("Delete workspace \"{name}\"?", { name: ws.name }),
      message: tr("Its connections are kept. This cannot be undone."),
      confirmLabel: tr("Delete"),
      danger: true,
    });
    if (confirmed) this.deleteWorkspace(ws.id);
  }

  deleteWorkspace(id: string): void {
    const target = this.workspaces.find((w) => w.id === id);
    if (!this.commitWorkspaces(this.workspaces.filter((w) => w.id !== id))) return;
    if (target) {
      this.showToast(tr("Deleted workspace \"{name}\"", { name: target.name }));
    }
  }

  async exportWorkspaceLayout(ws: WorkspaceDto): Promise<void> {
    const hosts = ws.connectionIds.map((id) => {
      const conn = this.connections.find((c) => c.id === id);
      return conn
        ? {
            id: conn.id,
            name: conn.name,
            host: conn.host,
            port: conn.port,
            protocol: conn.protocol,
          }
        : { id };
    });
    const payload = {
      version: 1,
      name: ws.name,
      layout: ws.layout,
      customLayout: ws.customLayout ?? null,
      connectionIds: ws.connectionIds,
      hosts,
      favorite: ws.favorite,
    };
    const safeSlug = ws.name
      .trim()
      .toLowerCase()
      .replace(/[^a-z0-9-_]+/g, "-")
      .replace(/^-+|-+$/g, "");
    const filename = `${safeSlug || "workspace"}-layout.json`;
    const json = JSON.stringify(payload, null, 2);

    try {
      if (isTauriRuntime()) {
        const savedPath = await exportTextFile(tr("Export Workspace Layout"), filename, json);
        if (savedPath) {
          const shortName = savedPath.split(/[\\/]/).pop() || filename;
          this.showToast(tr("Exported \"{name}\" to {shortName}", { name: ws.name, shortName }));
        }
      } else {
        this.triggerTextDownload(filename, json);
        this.showToast(tr("Exported \"{name}\" to {filename}", { name: ws.name, filename }));
      }
    } catch (err) {
      this.showToast(
        err instanceof Error ? tr("Export failed: {message}", { message: err.message }) : tr("Failed to export workspace layout"),
        "error",
      );
    }
  }

  importWorkspacesFromJson(raw: string): number {
    const parsed = JSON.parse(raw);
    const items = Array.isArray(parsed) ? parsed : [parsed];
    const validConnIds = new Set(this.connections.map((c) => c.id));
    const resolveHostEntry = (entry: unknown): string | null => {
      if (typeof entry === "string") {
        return validConnIds.has(entry) ? entry : null;
      }
      if (!entry || typeof entry !== "object") return null;
      const obj = entry as Record<string, unknown>;
      if (typeof obj.id === "string" && validConnIds.has(obj.id)) {
        return obj.id;
      }
      if (typeof obj.name === "string" && obj.name.trim()) {
        const nameLower = obj.name.trim().toLowerCase();
        const byName = this.connections.find((c) => c.name.trim().toLowerCase() === nameLower);
        if (byName) return byName.id;
      }
      if (typeof obj.host === "string" && obj.host.trim()) {
        const hostLower = obj.host.trim().toLowerCase();
        const port = typeof obj.port === "number" ? obj.port : null;
        const byHost = this.connections.find(
          (c) =>
            c.host.trim().toLowerCase() === hostLower && (port === null || c.port === port),
        );
        if (byHost) return byHost.id;
      }
      return null;
    };

    const added: WorkspaceDto[] = [];
    for (const item of items) {
      if (!item || typeof item.name !== "string") continue;
      const layout: WorkspaceLayout = [
        "dual_horizontal",
        "triple_horizontal",
        "grid_2x2",
        "split_stack",
        "custom",
      ].includes(item.layout)
        ? item.layout
        : "dual_horizontal";
      const hosts: unknown[] =
        Array.isArray(item.hosts) && item.hosts.length > 0
          ? item.hosts
          : Array.isArray(item.connectionIds)
            ? item.connectionIds
            : [];
      // A host that is not here keeps its place, so that the others stay in their panes.
      const ids = hosts.map((host, idx) => resolveHostEntry(host) ?? `missing-${idx}`);
      added.push({
        id: `ws-${Date.now()}-${Math.random().toString(36).slice(2, 7)}`,
        name: item.name.trim() || tr("Imported Workspace"),
        layout,
        customLayout: isValidCustomLayout(item.customLayout) ? item.customLayout : undefined,
        connectionIds: ids,
        favorite: Boolean(item.favorite),
      });
    }
    if (added.length > 0 && !this.commitWorkspaces([...this.workspaces, ...added])) {
      throw new Error(this.workspacesError ?? tr("Workspaces cannot be saved"));
    }
    return added.length;
  }

  hostKeyPrompt = $state<SshHostKeyCheckDto | null>(null);
  private hostKeyPromptResolve: ((ok: boolean) => void) | null = null;

  private static asksAboutKey({ status }: SshHostKeyCheckDto): boolean {
    return status === "unknown" || status === "changed" || status === "revoked";
  }

  /** Whether a connection can start without a question about a host key. */
  private async hostKeysTrusted(conn: ConnectionDto): Promise<boolean> {
    return !usesSsh(conn) || !NookStore.asksAboutKey(await checkConnectionHostKeys(conn.id));
  }

  /** The connections that have passed the checks of `prepareConnection` a moment ago. */
  private prepared = new Set<string>();

  /**
   * Shows every host key on the way that the user has not accepted yet. Returns false when the
   * connection must not go on.
   */
  private async ensureHostKeysTrusted(check: () => Promise<SshHostKeyCheckDto>): Promise<boolean> {
    let previous = "";
    for (;;) {
      const result = await check();
      if (!NookStore.asksAboutKey(result)) return true;
      const shown = `${result.known_hosts_name} ${result.fingerprint}`;
      if (result.status === "unknown" && shown === previous) {
        throw new Error(tr("The host key of {known_hosts_name} could not be saved", { known_hosts_name: result.known_hosts_name }));
      }
      previous = shown;
      const accepted = await new Promise<boolean>((resolve) => {
        this.hostKeyPromptResolve?.(false);
        this.hostKeyPromptResolve = resolve;
        this.hostKeyPrompt = result;
      });
      if (!accepted) return false;
    }
  }

  /** Unlocks the vaults with the passwords of a connection and of its jump hosts. */
  private async unlockVaultsOf(conn: ConnectionDto, actionLabel: string): Promise<boolean> {
    for (const login of await this.loginsOf(conn)) {
      if (!(await this.ensureConnectionVaultUnlocked(login, actionLabel))) return false;
    }
    return true;
  }

  /**
   * Asks for what a connection needs before it starts. The vaults come first: the key of a server
   * behind a jump host is read by logging in to the jump host.
   */
  private async prepareConnection(conn: ConnectionDto, actionLabel: string): Promise<boolean> {
    if (this.prepared.has(conn.id)) return true;
    try {
      const cluster = this.clusterOfPod(conn);
      if (cluster) return await this.prepareServer(cluster, actionLabel);
      if (!(await this.unlockVaultsOf(conn, actionLabel))) return false;
      if (!usesSsh(conn)) return true;
      return await this.ensureHostKeysTrusted(() =>
        this.sayConnecting(conn.name, () => checkConnectionHostKeys(conn.id)),
      );
    } catch (err) {
      this.showToast(err instanceof Error ? err.message : String(err), "error");
      return false;
    }
  }

  async confirmHostKeyPrompt(): Promise<void> {
    const current = this.hostKeyPrompt;
    if (!current || current.status !== "unknown" || !current.fingerprint) {
      this.cancelHostKeyPrompt();
      return;
    }
    await acceptSshHostKey(current.known_hosts_name, current.fingerprint);
    const resolve = this.hostKeyPromptResolve;
    this.hostKeyPromptResolve = null;
    this.hostKeyPrompt = null;
    resolve?.(true);
  }

  cancelHostKeyPrompt(): void {
    const resolve = this.hostKeyPromptResolve;
    this.hostKeyPromptResolve = null;
    this.hostKeyPrompt = null;
    resolve?.(false);
  }

  /** What to say when connections of a workspace have been deleted. */
  private missingFrom(ws: WorkspaceDto): string | null {
    const missing = ws.connectionIds.filter((id) => !this.connections.some((c) => c.id === id)).length;
    if (missing === 0) return null;
    return trn(missing, "{n} connection of \"{name}\" no longer exists; edit the workspace to replace it", "{n} connections of \"{name}\" no longer exist; edit the workspace to replace them", { name: ws.name });
  }

  /** Opens the connections of a workspace as if each had been opened by itself. */
  async openWorkspaceInTabs(ws: WorkspaceDto): Promise<void> {
    const conns = ws.connectionIds.flatMap((id) => this.connections.find((c) => c.id === id) ?? []);
    if (conns.length === 0) {
      this.showToast(tr("No valid connections found in \"{name}\"", { name: ws.name }), "error");
      return;
    }
    const missing = this.missingFrom(ws);
    await this.openConnections(conns, missing ? [missing] : []);
  }

  async openWorkspace(ws: WorkspaceDto): Promise<void> {
    const byPosition = ws.connectionIds.map((id) => this.connections.find((c) => c.id === id));
    const conns = byPosition.filter((c): c is ConnectionDto => Boolean(c));
    if (conns.length === 0) {
      this.showToast(tr("No valid connections found in \"{name}\"", { name: ws.name }), "error");
      return;
    }
    // Without the panes of deleted connections, so that the others stay in theirs.
    let customLayout = ws.customLayout;
    if (customLayout && conns.length < byPosition.length) {
      const paneIds = collectPaneIds(customLayout);
      for (const [idx, conn] of byPosition.entries()) {
        if (!conn && paneIds[idx]) customLayout = deletePaneNode(customLayout, paneIds[idx]);
      }
    }

    for (const conn of conns) {
      if (!(await this.prepareConnection(conn, tr("connect to \"{name}\"", { name: conn.name })))) return;
    }

    const tabId = `workspace-${ws.id}-${Date.now()}`;
    const panes: WorkspacePaneItem[] = conns.map((conn, idx) => {
      const proto = conn.protocol.toLowerCase();
      const paneTabId = `${tabId}-p${idx}`;
      if (proto === "sftp") {
        return {
          paneId: paneTabId,
          connectionId: conn.id,
          tab: {
            id: paneTabId,
            kind: "sftp",
            title: conn.name,
            connectionId: conn.id,
            protocol: "sftp",
            status: "connected",
            startedAt: new Date().toISOString(),
          },
        };
      }
      if (isDesktopProtocol(proto)) {
        return {
          paneId: paneTabId,
          connectionId: conn.id,
          tab: {
            id: paneTabId,
            kind: "desktop",
            title: conn.name,
            connectionId: conn.id,
            protocol: proto,
            status: "connecting",
            startedAt: new Date().toISOString(),
            desktopConfig: this.desktopConfigOf(conn, proto),
          },
        };
      }
      return {
        paneId: paneTabId,
        connectionId: conn.id,
        tab: {
          id: paneTabId,
          kind: "terminal",
          title: conn.name,
          connectionId: conn.id,
          protocol: conn.protocol,
          status: "connecting",
          startedAt: new Date().toISOString(),
          launch: { kind: "connection", connectionId: conn.id },
        },
      };
    });

    const tab: AppTab = {
      id: tabId,
      kind: "workspace",
      title: ws.name,
      status: "connected",
      startedAt: new Date().toISOString(),
      workspaceId: ws.id,
      workspaceLayout: ws.layout,
      workspaceCustomLayout: customLayout,
      workspacePanes: panes,
      activePaneId: panes[0].paneId,
    };
    this.activateNewTab(tab);
    const missing = this.missingFrom(ws);
    if (missing) this.showToast(missing, "error");

    await Promise.all(
      panes.map(({ tab: pane }) =>
        pane.launch ? this.startSession(pane.id, pane.launch) : Promise.resolve(true),
      ),
    );
  }

  private desktopConfigOf(conn: ConnectionDto, protocol: DesktopProtocol): DesktopTabConfig {
    return {
      connectionId: conn.id,
      protocol,
      host: conn.host,
      port: conn.port,
      username: conn.username,
      domain: conn.domain,
      ignoreCertificate: conn.rdp_ignore_cert,
      nlaEnabled: !conn.rdp_disable_nla,
      viewOnly: conn.view_only,
      scaleToFit: conn.vnc_scaling,
    };
  }

  swapWorkspacePanes(workspaceTabId: string, fromPaneId: string, toPaneId: string): void {
    if (fromPaneId === toPaneId) return;
    let updatedWorkspaceId: string | undefined;
    let nextConnectionOrder: string[] = [];

    this.tabs = this.tabs.map((t) => {
      if (t.id !== workspaceTabId || !t.workspacePanes) return t;
      const fromIdx = t.workspacePanes.findIndex((p) => p.paneId === fromPaneId);
      const toIdx = t.workspacePanes.findIndex((p) => p.paneId === toPaneId);
      if (fromIdx === -1 || toIdx === -1) return t;
      const nextPanes = [...t.workspacePanes];
      const temp = nextPanes[fromIdx];
      nextPanes[fromIdx] = nextPanes[toIdx];
      nextPanes[toIdx] = temp;
      updatedWorkspaceId = t.workspaceId;
      nextConnectionOrder = nextPanes.map((p) => p.connectionId);
      return { ...t, workspacePanes: nextPanes };
    });

    // Persist the new pane order on the saved workspace so future launches keep it.
    if (updatedWorkspaceId) {
      const order = nextConnectionOrder;
      this.commitWorkspaces(
        this.workspaces.map((w) =>
          // After a pane has been closed, the open ones are not the whole workspace.
          w.id === updatedWorkspaceId && w.connectionIds.length === order.length
            ? { ...w, connectionIds: order }
            : w,
        ),
      );
    }
  }

  /** The section that the settings show when they open. */
  settingsSection = $state<SectionId | null>(null);

  openSettingsTab(section: SectionId | null = null): void {
    this.settingsSection = section;
    void this.loadSettings();
    this.settingsOpen = true;
  }

  toggleSettings(): void {
    if (this.settingsOpen) {
      this.settingsOpen = false;
    } else {
      this.openSettingsTab();
    }
  }

  closeSettings(): void {
    this.settingsOpen = false;
  }

  /** Opens the sign-in of Bitwarden in a tab, instead of the question for the master password. */
  async signInToBitwarden(profileId: string | null): Promise<void> {
    this.resolveVaultUnlockPrompt(false);
    this.settingsOpen = false;
    await this.openTerminalTab(
      { kind: "bitwarden_login", profileId },
      { title: tr("Bitwarden Sign-In"), protocol: "bitwarden" },
    );
  }

  async openLocalShell(): Promise<void> {
    await this.openTerminalTab({ kind: "local" }, { title: tr("Local Shell"), protocol: "local" });
  }

  /** The tab that opening a connection shows again, if the settings want no second one. */
  private openTabOf(conn: ConnectionDto): AppTab | undefined {
    if (this.settings.ui_double_click_opens_new_session || conn.protocol === "sftp") return undefined;
    return this.tabs.find(
      (t) => t.connectionId === conn.id && t.kind !== "sftp" &&
        t.launch?.kind !== "tool" &&
        t.status !== "exited",
    );
  }

  /** The connections that are being opened: a slow server takes a while before its tab is there. */
  private opening = new Map<string, Promise<string | null>>();

  /** Opens a connection, or shows its open session. Returns the tab it is in. */
  async openConnection(conn: ConnectionDto, forceNew = false): Promise<string | null> {
    const already = this.opening.get(conn.id);
    if (already && !forceNew) return already;
    const opened = this.openConnectionNow(conn, forceNew);
    this.opening.set(conn.id, opened);
    try {
      return await opened;
    } finally {
      if (this.opening.get(conn.id) === opened) this.opening.delete(conn.id);
    }
  }

  private busyForAssistant = false;

  /** Opens a connection for an AI assistant, and tells it the session or why there is none. */
  async openForAssistant(requestId: string, connectionId: string): Promise<void> {
    let sessionId: string | null = null;
    let error: string | null = null;
    if (this.busyForAssistant) {
      await mcpOpened(requestId, null, "Nook is still opening another connection").catch(() => undefined);
      return;
    }
    this.busyForAssistant = true;
    try {
      sessionId = await this.sessionForAssistant(requestId, connectionId);
    } catch (err) {
      // Another error may quote a command or a script of the user, with what is secret in it.
      error = err instanceof ForAssistant ? err.message : "It was not opened: ask the user to open it in Nook, which shows why";
    } finally {
      this.busyForAssistant = false;
    }
    await mcpOpened(requestId, sessionId, error).catch(() => undefined);
  }

  /** The errors are for the assistant, so they are not translated. */
  private async sessionForAssistant(requestId: string, connectionId: string): Promise<string> {
    if (!this.givesAllToAi) throw new ForAssistant("The user does not give access to every connection");
    if (!this.connections.some((c) => c.id === connectionId)) await this.loadInventory();
    const conn = this.connections.find((c) => c.id === connectionId);
    if (!conn) throw new ForAssistant("This connection is not in Nook's list");
    if (this.windowOfConnection(conn.id)) {
      throw new ForAssistant("It is open in another window of Nook: look for it in list_shared_terminals");
    }
    const own = this.sessionTabs().filter(
      (t) => t.kind === "terminal" && t.connectionId === conn.id && t.launch?.kind === "connection" && !t.launch.logs,
    );
    const running = own.find((t) => t.sessionId && t.status !== "exited");
    const tabId = running?.id ?? (await this.openBehind(requestId, conn, own));
    const tab = this.findTab(tabId);
    if (!tab?.sessionId || tab.status === "exited") throw new Error(tab?.error);
    await this.applyShareMode(tab.id, "none");
    return tab.sessionId;
  }

  /** The tabs that an assistant has opened. */
  private readonly assistantTabs = new Set<string>();

  /**
   * Starts a connection in a tab behind the one in use, or what the user is typing would end up in
   * another server. Of its tabs, `own`, one that an assistant opened and has ended is used again.
   */
  private async openBehind(requestId: string, conn: ConnectionDto, own: AppTab[]): Promise<string> {
    if (this.opening.has(conn.id)) throw new ForAssistant("The user is opening it: look in list_shared_terminals in a moment");
    const container = await this.containerWithoutQuestions(conn);
    // The user may have changed their mind, or Nook may have been locked, while the server answered.
    if (appLock.locked || !this.givesAllToAi || !(await mcpWaits(requestId))) {
      throw new ForAssistant("It took too long, or the user no longer gives access");
    }

    const launch: SessionLaunch = { kind: "connection", connectionId: conn.id, ...(container ? { container } : {}) };
    const inUse = this.focusedTabId();
    const ended = own.find(
      (t) => this.assistantTabs.has(t.id) && t.id !== inUse && this.findTab(t.id)?.status === "exited",
    );
    let tabId = ended?.id;
    let started: boolean;
    if (tabId) {
      if (ended?.sessionId) await closePty(ended.sessionId).catch(() => {});
      started = await this.startSession(tabId, launch);
    } else {
      const title = container ? `${conn.name} · ${container}` : conn.name;
      ({ tabId, started } = await this.openTerminalTab(launch, { title, protocol: conn.protocol }, null, true));
      this.assistantTabs.add(tabId);
    }
    if (started) this.showToast(tr("The AI assistant opened \"{name}\"", { name: conn.name }));
    return tabId;
  }

  /**
   * The container that a connection enters, if it is of one. Throws when the user would have to be
   * asked something first: they would type a password, or accept a key, without knowing who wants it.
   */
  private async containerWithoutQuestions(conn: ConnectionDto): Promise<string | null> {
    const cluster = this.clusterOfPod(conn);
    const refuse = (why: string): never => {
      this.showToast(tr("The AI assistant could not open \"{name}\", because Nook has to ask you something first. Open it yourself.", { name: conn.name }));
      throw new ForAssistant(`${why}. Ask the user to open it in Nook, then look in list_shared_terminals`);
    };
    const logins = cluster ? await this.loginsOfServer(cluster) : await this.loginsOf(conn);
    for (const login of logins) {
      if (await this.isVaultLocked(login)) refuse("The vault with its password is locked");
    }
    const server = cluster ?? conn;
    if (cluster ? logins.length > 0 : usesSsh(conn)) {
      if (NookStore.asksAboutKey(await checkConnectionHostKeys(server.id))) {
        refuse("The user has not accepted the host key of the server");
      }
    }
    if (!cluster) return null;
    const running = (await listPodContainers(conn.id)).filter((c) => c.running);
    if (running.length !== 1) refuse("It does not have exactly one running container");
    return running[0].name;
  }

  /** Runs `check`, and says so when the server takes its time to answer. */
  private async sayConnecting<T>(name: string, check: () => Promise<T>): Promise<T> {
    let shown: typeof this.toast = null;
    const timer = setTimeout(() => {
      shown = { message: tr("Connecting to {title}…", { title: name }), kind: "info" };
      this.toast = shown;
      shown = this.toast;
    }, 600);
    try {
      return await check();
    } finally {
      clearTimeout(timer);
      if (shown && this.toast === shown) this.toast = null;
    }
  }

  private async openConnectionNow(conn: ConnectionDto, forceNew: boolean): Promise<string | null> {
    this.selectedConnectionId = conn.id;

    if (conn.protocol === "web") {
      this.openWebBookmark(conn);
      return null;
    }

    const cluster = this.clusterOfPod(conn);
    if (cluster) return this.openPod(conn, cluster, forceNew);

    if (!forceNew && !this.settings.ui_double_click_opens_new_session && conn.protocol !== "sftp") {
      const existing = this.openTabOf(conn);
      if (existing) {
        this.selectTab(existing.id);
        return existing.id;
      }
      if (await this.showMovedConnection(conn.id)) return null;
    }

    if (conn.protocol === "sftp") {
      await this.openSftpBrowser(conn);
      return null;
    }

    if (!(await this.prepareConnection(conn, tr("connect to \"{name}\"", { name: conn.name })))) return null;

    if (isDesktopProtocol(conn.protocol)) {
      const desktopConfig = this.desktopConfigOf(conn, conn.protocol);
      const tab: AppTab = {
        id: `desktop-${conn.id}-${Date.now()}`,
        kind: "desktop",
        title: conn.name,
        connectionId: conn.id,
        protocol: conn.protocol,
        commandPreview: `${conn.protocol}://${conn.host}:${conn.port}`,
        status: "connecting",
        startedAt: new Date().toISOString(),
        desktopConfig,
      };
      this.activateNewTab(tab);
      return tab.id;
    }

    const opened = await this.openTerminalTab(
      { kind: "connection", connectionId: conn.id },
      { title: conn.name, protocol: conn.protocol },
    );
    return opened.tabId;
  }

  private async openPod(
    conn: ConnectionDto,
    cluster: GroupDto,
    forceNew: boolean,
  ): Promise<string | null> {
    const container = await this.chooseContainer(conn, cluster);
    if (!container) return null;
    const existing =
      !forceNew &&
      !this.settings.ui_double_click_opens_new_session &&
      this.tabs.find(
        (t) => t.launch?.kind === "connection" && t.connectionId === conn.id &&
          t.launch.container === container && !t.launch.logs &&
          t.status !== "exited",
      );
    if (existing) {
      this.selectTab(existing.id);
      return existing.id;
    }
    const opened = await this.openTerminalTab(
      { kind: "connection", connectionId: conn.id, container },
      { title: `${conn.name} · ${container}`, protocol: conn.protocol },
    );
    return opened.tabId;
  }

  /** Shows the log of a Docker container, or of one in a pod, in a tab. */
  async openContainerLogs(conn: ConnectionDto): Promise<string | null> {
    const cluster = this.clusterOfPod(conn);
    if (!cluster) return this.openToolTab(conn, "docker_logs", null);
    const container = await this.chooseContainer(conn, cluster, true);
    if (!container) return null;
    const opened = await this.openTerminalTab(
      { kind: "connection", connectionId: conn.id, container, logs: true },
      { title: trBackend(`Logs: ${conn.name} · ${container}`), protocol: conn.protocol },
    );
    return opened.tabId;
  }

  /** Opens a terminal on the server that an SFTP browser shows. */
  async openSshTerminal(conn: ConnectionDto): Promise<string | null> {
    if (conn.protocol !== "sftp") return this.openConnection(conn);
    const existing = this.tabs.find(
      (t) => t.connectionId === conn.id && t.kind === "terminal" &&
        t.launch?.kind === "connection" &&
        t.status !== "exited",
    );
    if (existing) {
      this.selectTab(existing.id);
      return existing.id;
    }
    if (!(await this.prepareConnection(conn, tr("connect to \"{name}\"", { name: conn.name })))) return null;
    const opened = await this.openTerminalTab(
      { kind: "connection", connectionId: conn.id, asSsh: true },
      { title: conn.name, protocol: "ssh" },
    );
    return opened.tabId;
  }

  private selectSftpBrowser(conn: ConnectionDto): boolean {
    const existing = this.tabs.find((t) => t.kind === "sftp" && t.connectionId === conn.id);
    if (existing) this.selectTab(existing.id);
    return Boolean(existing);
  }

  /** Opens the SFTP browser of a connection, or shows the one that is open. */
  async openSftpBrowser(conn: ConnectionDto): Promise<void> {
    if (this.selectSftpBrowser(conn)) return;
    if (!(await this.prepareConnection(conn, tr("connect to \"{name}\"", { name: conn.name })))) return;
    // It may have been opened from elsewhere in the meantime.
    if (this.selectSftpBrowser(conn)) return;
    const tab: AppTab = {
      id: `sftp-${conn.id}-${Date.now()}`,
      kind: "sftp",
      title: tr("SFTP: {name}", { name: conn.name }),
      connectionId: conn.id,
      protocol: "sftp",
      commandPreview: `sftp://${conn.username ? `${conn.username}@` : ""}${conn.host}:${conn.port}`,
      status: "connecting",
      startedAt: new Date().toISOString(),
    };
    this.activateNewTab(tab);
  }

  openWebBookmark(conn: ConnectionDto): void {
    const existing = this.tabs.find((t) => t.kind === "web" && t.connectionId === conn.id);
    if (existing) {
      this.selectTab(existing.id);
      return;
    }
    const rawHost = conn.host.trim();
    let url: string;
    if (rawHost.startsWith("http://") || rawHost.startsWith("https://")) {
      url = rawHost;
      // The port of the scheme stands for none: it is what the form starts with.
      const hasPort = /^https?:\/\/(\[[^\]]*\]|[^/?#:]*):\d/.test(rawHost);
      if (!hasPort && conn.port > 0 && conn.port !== 80 && conn.port !== 443) {
        url = rawHost.replace(/^https?:\/\/[^/?#]*/, (origin) => `${origin}:${conn.port}`);
      }
    } else {
      const scheme = conn.port === 80 || conn.port === 8080 ? "http" : "https";
      const defaultPort = scheme === "https" ? 443 : 80;
      const hostWithPort =
        rawHost.includes(":") || conn.port === defaultPort ? rawHost : `${rawHost}:${conn.port}`;
      url = `${scheme}://${hostWithPort}`;
    }
    const tab: AppTab = {
      id: `web-${conn.id}-${Date.now()}`,
      kind: "web",
      title: conn.name,
      connectionId: conn.id,
      protocol: "web",
      commandPreview: url,
      status: "connected",
      startedAt: new Date().toISOString(),
      webConfig: {
        url,
        connectionId: conn.id,
      },
    };
    this.activateNewTab(tab);
  }

  consumeDesktopPassword(tabId: string): string | null {
    const pw = this.ephemeralDesktopPasswords.get(tabId) ?? null;
    this.ephemeralDesktopPasswords.delete(tabId);
    return pw;
  }

  openQuickDesktop(
    protocol: DesktopProtocol,
    target: string,
    initialPassword: string | null = null,
  ): boolean {
    const trimmed = target.trim();
    if (!trimmed) {
      this.showToast(tr("Enter a hostname or IP address"), "error");
      return false;
    }

    let username: string | null = null;
    let hostPort = trimmed;
    // At the last one, like `ssh`: a user may be `name@domain`.
    const atIdx = trimmed.lastIndexOf("@");
    if (atIdx > 0 && atIdx < trimmed.length - 1) {
      username = trimmed.slice(0, atIdx);
      hostPort = trimmed.slice(atIdx + 1);
    }

    const defaultPort = protocol === "rdp" ? 3389 : 5900;
    let host = hostPort;
    let port = defaultPort;

    if (hostPort.startsWith("[")) {
      const closeIdx = hostPort.indexOf("]");
      if (closeIdx === -1) {
        this.showToast(tr("Invalid IPv6 host syntax"), "error");
        return false;
      }
      host = hostPort.slice(1, closeIdx);
      const rest = hostPort.slice(closeIdx + 1);
      if (rest.startsWith(":")) {
        const parsed = Number.parseInt(rest.slice(1), 10);
        if (!Number.isNaN(parsed) && parsed > 0 && parsed <= 65535) {
          port = parsed;
        }
      }
    } else {
      const colonIdx = hostPort.lastIndexOf(":");
      // With more than one it is an IPv6 address without a port.
      if (colonIdx > 0 && hostPort.indexOf(":") === colonIdx) {
        const parsed = Number.parseInt(hostPort.slice(colonIdx + 1), 10);
        if (!Number.isNaN(parsed) && parsed > 0 && parsed <= 65535) {
          host = hostPort.slice(0, colonIdx);
          port = parsed;
        }
      }
    }

    if (!host) {
      this.showToast(tr("Host cannot be empty"), "error");
      return false;
    }

    const desktopConfig: DesktopTabConfig = {
      connectionId: null,
      protocol,
      host,
      port,
      username,
      domain: null,
      ignoreCertificate: false,
      nlaEnabled: true,
      viewOnly: false,
      scaleToFit: true,
    };

    const tab: AppTab = {
      id: `desktop-quick-${Date.now()}`,
      kind: "desktop",
      title: host,
      protocol,
      commandPreview: `${protocol}://${host}:${port}`,
      status: "connecting",
      startedAt: new Date().toISOString(),
      desktopConfig,
    };
    if (initialPassword && initialPassword.length > 0) {
      this.ephemeralDesktopPasswords.set(tab.id, initialPassword);
    }
    this.activateNewTab(tab);
    this.quickConnectOpen = false;
    return true;
  }

  updateTabState(
    tabId: string,
    patch: { sessionId?: string | undefined; status?: SessionStatus; commandPreview?: string },
  ): void {
    this.patchTab(tabId, patch);
  }

  async openQuickConnect(
    target: string,
    protocol = "ssh",
    password: string | null = null,
  ): Promise<boolean> {
    try {
      if (
        (protocol === "ssh" || protocol === "mosh") &&
        !(await this.ensureHostKeysTrusted(() => checkQuickConnectHostKey(target)))
      ) {
        return false;
      }
    } catch (err) {
      this.showToast(err instanceof Error ? err.message : String(err), "error");
      return false;
    }
    this.quickConnectOpen = false;
    const { started } = await this.openTerminalTab(
      { kind: "quick", target, protocol, usesPassword: Boolean(password) },
      { title: target, protocol },
      password,
    );
    return started;
  }

  /** Opens what an entry of the history is about, also when its connection was deleted. */
  async openFromHistory(item: HistoryDto): Promise<void> {
    const protocol = item.protocol.toLowerCase();
    if (protocol === "local") {
      await this.openLocalShell();
      return;
    }
    const saved = item.is_quick_connect ? undefined : this.connections.find((c) => c.id === item.connection_id);
    if (saved) {
      await this.openConnection(saved);
      return;
    }
    const usual = { ssh: 22, mosh: 22, telnet: 23, rdp: 3389, vnc: 5900, spice: 5900 }[protocol];
    // The others need settings that were deleted with the connection.
    if (usual === undefined || !item.host.trim()) {
      this.showToast(tr("\"{name}\" no longer exists", { name: item.connection_name }), "error");
      return;
    }
    const target = quickTarget(item.host, item.port === usual ? null : item.port, item.username);
    if (isDesktopProtocol(protocol)) this.openQuickDesktop(protocol, target);
    else await this.openQuickConnect(target, protocol);
  }

  private tabOfSession(sessionId: string): AppTab | undefined {
    return this.sessionTabs().find((t) => t.sessionId === sessionId);
  }

  /** The login of a session is over. */
  markSessionReady(sessionId: string): void {
    const tab = this.tabOfSession(sessionId);
    if (tab?.status !== "connecting") return;
    this.patchTab(tab.id, { status: "connected" });
    void this.loadHistory();
  }

  markSessionExited(sessionId: string): void {
    const tab = this.tabOfSession(sessionId);
    if (!tab) return;
    this.patchTab(tab.id, { status: "exited", recording: false });
    void this.loadHistory();
  }

  /** What must be settled with the user before a terminal session starts again. */
  private async prepareLaunch(
    launch: SessionLaunch,
    action: "connect" | "reconnect",
  ): Promise<{ password: string | null } | null> {
    if (launch.kind === "local" || launch.kind === "bitwarden_login") return { password: null };
    if (launch.kind === "quick") {
      const { target, protocol, usesPassword } = launch;
      if (
        (protocol === "ssh" || protocol === "mosh") &&
        !(await this.ensureHostKeysTrusted(() => checkQuickConnectHostKey(target)).catch((err) => {
          this.showToast(err instanceof Error ? err.message : String(err), "error");
          return false;
        }))
      ) {
        return null;
      }
      if (!usesPassword) return { password: null };
      const values = await dialogs.input({
        title: tr("Password for {target}", { target }),
        message: tr("Nook does not keep the passwords typed in Quick Connect."),
        fields: [{ name: "password", label: tr("Password"), secret: true }],
        confirmLabel: action === "connect" ? tr("Connect") : tr("Reconnect"),
      });
      return values && { password: values.password || null };
    }
    const conn = this.connections.find((c) => c.id === launch.connectionId);
    if (conn && !(await this.prepareConnection(conn, action === "connect" ? tr("connect to \"{name}\"", { name: conn.name }) : tr("reconnect to \"{name}\"", { name: conn.name })))) return null;
    return { password: null };
  }

  private launchOf(tab: AppTab): SessionLaunch {
    if (tab.launch) return tab.launch;
    if (tab.connectionId) return { kind: "connection", connectionId: tab.connectionId };
    if (tab.protocol === "local") return { kind: "local" };
    return {
      kind: "quick",
      target: tab.title,
      protocol: tab.protocol ?? "ssh",
      usesPassword: false,
    };
  }

  async reconnectTab(tabId: string): Promise<boolean> {
    const tab = this.findTab(tabId);
    if (!tab || tab.kind !== "terminal" || this.pendingLaunches.has(tabId)) return false;

    const launch = this.launchOf(tab);
    const prepared = await this.prepareLaunch(launch, "reconnect");
    const current = this.findTab(tabId);
    if (!prepared || !current) return false;

    if (current.sessionId) {
      try {
        await stopMonitoring(current.sessionId);
        await closePty(current.sessionId);
      } catch {
        // Ignore already-closed session.
      }
    }
    // Sharing belongs to the session that has just ended, or to the workspace around it.
    const wasShared =
      !this.givesAllToAi && (current.shareMode ?? "none") !== "none" && this.workspaceOf(tabId) === undefined;
    if (wasShared) this.patchTab(tabId, { shareMode: "none" });
    const started = await this.startSession(tabId, launch, prepared.password);
    if (wasShared) {
      this.showToast(tr("\"{title}\" is no longer shared with the assistant. Share it again if needed.", { title: tab.title }));
    }
    if (!started) return false;
    this.focusTab(tabId);
    return true;
  }

  /** Keeps the password typed after the server refused the stored one, and connects again. */
  async retryWithPassword(tabId: string, conn: ConnectionDto, password: string): Promise<boolean> {
    try {
      const action = tr("save the password of \"{name}\"", { name: conn.name });
      if (!(await this.ensureConnectionVaultUnlocked(conn, action))) return false;
      await storeConnectionSecret(conn.id, conn.username, password, null);
    } catch (err) {
      this.showToast(err instanceof Error ? err.message : String(err), "error");
      return false;
    }
    return this.reconnectTab(tabId);
  }

  /** Copies of files that go on outside a file browser. */
  fileTransfers = $state<FileTransfer[]>([]);

  /** Grows when the button of Activities has to draw the eye. */
  activitiesFlash = $state(0);

  /** Asks for what a connection needs before files go to its server. */
  prepareFileTransfer(conn: ConnectionDto): Promise<boolean> {
    return this.prepareConnection(conn, tr("send files to \"{name}\"", { name: conn.name }));
  }

  /** Tabs of the SFTP browsers that are copying files. */
  sftpTransferTabs = $state<string[]>([]);

  /** Files with unsaved changes in an SFTP editor, by the tab that shows it. */
  unsavedEdits = $state<Record<string, string>>({});

  /** What closing `tabs` would lose, or `null` when there is nothing to ask about. */
  private closingLosses(tabs: AppTab[], windows: TabWindowState[] = [], drafts: string[] = [], copies = 0): string | null {
    const live = this.settings.ui_confirm_close_connected_tab
      ? windows.reduce((sum, w) => sum + w.live, this.liveSessionCount(tabs))
      : 0;
    const files = [...this.unsavedFiles(tabs), ...windows.flatMap((w) => w.unsaved), ...drafts];
    const losses = [
      ...(files.length > 0 ? [tr("Unsaved changes to {files} will be lost.", { files: files.join(", ") })] : []),
      ...(live > 0 ? [trn(live, "{n} active session will be disconnected.", "{n} active sessions will be disconnected.")] : []),
      ...(copies > 0 ? [trn(copies, "{n} copy of files will be interrupted.", "{n} copies of files will be interrupted.")] : []),
    ];
    return losses.length > 0 ? losses.join(" ") : null;
  }

  private unsavedFiles(tabs: AppTab[]): string[] {
    return tabs
      .flatMap((t) => [t, ...(t.workspacePanes ?? []).map((p) => p.tab)])
      .flatMap((t) => this.unsavedEdits[t.id] ?? []);
  }

  private liveSessionCount(tabs: AppTab[]): number {
    const isLive = (t: AppTab): boolean =>
      ((t.kind === "terminal" || t.kind === "desktop") &&
        t.status !== "exited" &&
        Boolean(t.sessionId)) ||
      this.sftpTransferTabs.includes(t.id);
    return tabs
      .flatMap((t) => (t.kind === "workspace" ? (t.workspacePanes ?? []).map((p) => p.tab) : [t]))
      .filter(isLive).length;
  }

  activeSessionCount(): number {
    return this.liveSessionCount(this.tabs);
  }

  /** Asks once before closing tabs that still hold live sessions. */
  private async confirmClosingTabs(tabs: AppTab[], copies = 0): Promise<boolean> {
    const message = this.closingLosses(tabs, [], [], copies);
    if (!message) return true;
    return dialogs.confirm({
      title: tabs.length === 1 ? tr("Close \"{title}\"?", { title: tabs[0].title }) : tr("Close {count} tabs?", { count: tabs.length }),
      message,
      confirmLabel: tr("Close"),
      danger: true,
    });
  }

  private quitConfirmation: Promise<boolean> | null = null;

  /** Asks before quitting with live sessions or unsaved edits; repeated requests share the same question. */
  confirmQuit(): Promise<boolean> {
    if (this.quitConfirmation) return this.quitConfirmation;
    const message = this.closingLosses(this.tabs, Object.values(this.tabWindows), this.libraryDraft?.names, this.fileTransfers.length);
    const question = message
      ? dialogs.confirm({
          title: tr("Quit Nook?"),
          message,
          confirmLabel: tr("Quit"),
          danger: true,
        })
      : Promise.resolve(true);
    this.quitConfirmation = question.finally(() => {
        this.quitConfirmation = null;
      });
    return this.quitConfirmation;
  }

  private async closeTabs(tabs: AppTab[]): Promise<void> {
    if (!(await this.confirmClosingTabs(tabs))) return;
    for (const tab of tabs) {
      await this.closeTab(tab.id, true);
    }
  }

  /** Ends what a tab runs and forgets what was kept for it. */
  private async endSession(tab: AppTab): Promise<void> {
    this.closeBrowserOf(tab.id);
    this.cancelPendingLaunch(tab.id);
    this.settleWaiters(tab.id);
    if (tab.sessionId) {
      try {
        if (tab.kind === "desktop") {
          await closeDesktopSession(tab.sessionId);
        } else {
          await stopMonitoring(tab.sessionId);
          await closePty(tab.sessionId);
        }
      } catch {
        // Ignore already-closed session errors.
      }
    }
    this.terminalHandles.delete(tab.id);
  }

  private async closeWorkspacePane(workspaceTabId: string, paneTab: AppTab): Promise<void> {
    const workspace = this.tabs.find((t) => t.id === workspaceTabId);
    const panes = workspace?.workspacePanes ?? [];
    const idx = panes.findIndex((p) => p.tab.id === paneTab.id);
    if (!workspace || idx === -1) return;
    if (panes.length === 1) {
      await this.closeTab(workspaceTabId, true);
      return;
    }
    const layout = workspace.workspaceCustomLayout;
    const leafId = layout && collectPaneIds(layout)[idx];
    this.patchTab(workspaceTabId, {
      workspacePanes: panes.filter((p) => p.tab.id !== paneTab.id),
      ...(leafId ? { workspaceCustomLayout: deletePaneNode(layout, leafId) } : {}),
    });
    await this.endSession(paneTab);
    void this.loadHistory();
  }

  /** Brings back the sidebar that opening a tab hid, once the last such tab is closed. */
  private revealSidebarAfter(closed: AppTab): void {
    const left = (homes: AppTab["kind"][]) => this.tabs.some((t) => !homes.includes(t.kind));
    if (
      (this.settings.ui_auto_hide_sidebar_on_connect && !left(["welcome"])) ||
      (closed.kind === "workspace" &&
        this.settings.ui_workspace_hide_sidebar_on_open &&
        !left(["welcome", "workspaces_home"]))
    ) {
      this.sidebarOpen = true;
    }
  }

  /** `byUser`: the tab can be reopened. */
  async closeTab(tabId: string, skipConfirm = false, byUser = true): Promise<void> {
    const tab = this.findTab(tabId);
    if (!tab) return;
    if (!skipConfirm && !(await this.confirmClosingTabs([tab]))) return;
    const workspace = this.workspaceOf(tabId);
    if (workspace) {
      await this.closeWorkspacePane(workspace.id, tab);
      return;
    }
    await this.endSession(tab);
    for (const pane of tab.workspacePanes ?? []) await this.endSession(pane.tab);
    void this.loadHistory();
    if (byUser) this.rememberClosedTab(tabId);
    this.removeTab(tab);
  }

  /** The tabs that the user closed, the last one first, with only what opens them again. */
  private closedTabs = $state.raw<ClosedTab[]>([]);
  /** The closed tab that is about to be shown again. */
  private reopening = $state.raw<ClosedTab | null>(null);

  private rememberClosedTab(tabId: string): void {
    const index = this.tabs.findIndex((t) => t.id === tabId);
    // The Welcome tab does not go away when it is the only one.
    if (index === -1 || (this.tabs.length === 1 && this.tabs[index].kind === "welcome")) return;
    const { launch, workspaceId, pinned, tabGroup, renamed } = this.tabs[index];
    const tab = { ...this.freshTab(this.tabs[index]), launch, workspaceId, pinned, tabGroup, renamed };
    this.closedTabs = [{ tab, index }, ...this.closedTabs].slice(0, MAX_CLOSED_TABS);
  }

  /** Whether what a closed tab showed still exists, and is not open in the only tab it can have. */
  private canOpenAgain(tab: AppTab): boolean {
    if (tab.kind === "welcome" || tab.kind === "workspaces_home") {
      return !this.tabs.some((t) => t.kind === tab.kind);
    }
    const exists = (id: string): boolean => this.connections.some((c) => c.id === id);
    if (tab.kind === "workspace") {
      return Boolean(this.workspaces.find((w) => w.id === tab.workspaceId)?.connectionIds.some(exists));
    }
    if (tab.connectionId && !exists(tab.connectionId)) return false;
    return tab.kind !== "sftp" || !this.tabs.some((t) => t.kind === "sftp" && t.connectionId === tab.connectionId);
  }

  private nextClosedTab(): ClosedTab | undefined {
    return this.reopening ? undefined : this.closedTabs.find(({ tab }) => this.canOpenAgain(tab));
  }

  canReopenTab(): boolean {
    return this.nextClosedTab() !== undefined;
  }

  /** Opens again the tab that was closed last, with a new session. */
  async reopenClosedTab(): Promise<void> {
    const closed = this.nextClosedTab();
    if (!closed) return;
    this.closedTabs = this.closedTabs.filter((c) => c !== closed);
    this.reopening = closed;
    try {
      const { tab } = closed;
      const workspace = this.workspaces.find((w) => w.id === tab.workspaceId);
      if (tab.kind === "welcome") this.activateNewTab({ ...this.freshTab(tab), title: tr("Welcome") });
      else if (tab.kind === "workspaces_home") this.openWorkspacesHomeTab();
      else if (workspace) await this.openWorkspace(workspace);
      else await this.duplicateTab(tab);
    } finally {
      // No tab was opened, for example because the user cancelled a question.
      if (this.reopening === closed) {
        this.reopening = null;
        this.closedTabs = [closed, ...this.closedTabs];
      }
    }
  }

  /** Takes a tab off this window. Its session is not touched. */
  private removeTab(tab: AppTab): void {
    const tabId = tab.id;
    const idx = this.tabs.findIndex((t) => t.id === tabId);
    if (idx === -1) return;
    const nextTabs = this.tabs.filter((t) => t.id !== tabId);
    if (nextTabs.length === 0 && this.tabWindow) {
      this.tabs = [];
      return;
    }
    if (nextTabs.length === 0) {
      this.tabs = [
        {
          id: "welcome",
          kind: "welcome",
          title: tr("Welcome"),
          status: "connected",
        },
      ];
      this.activeTabId = "welcome";
      this.closeSplit();
      this.revealSidebarAfter(tab);
      this.persistSessionRestoreSnapshot();
      return;
    }

    this.tabs = nextTabs;
    if (this.activeTabId === tabId) {
      const fallback = nextTabs[Math.max(0, idx - 1)];
      if (this.splitMode === "none" || fallback.id !== this.secondaryTabId) {
        this.activeTabId = fallback.id;
      } else {
        // The other pane already shows it.
        const other = nextTabs.find((t) => t.id !== this.secondaryTabId);
        if (other) this.activeTabId = other.id;
        else this.closePrimarySplitPane();
      }
    }
    if (this.secondaryTabId === tabId) {
      const fallback = nextTabs.find((t) => t.id !== this.activeTabId);
      this.secondaryTabId = fallback ? fallback.id : null;
    }
    this.revealSidebarAfter(tab);
    this.persistSessionRestoreSnapshot();
  }

  /** The tabs that are in other windows. */
  private movedTabs(): TabWindowState["tabs"] {
    return Object.values(this.tabWindows).flatMap((w) => w.tabs);
  }

  /** The other window in which a connection is open. */
  private windowOfConnection(connectionId: string): string | undefined {
    return Object.entries(this.tabWindows).find(([, w]) =>
      w.tabs.some(
        (t) =>
          t.connectionId === connectionId && t.kind !== "sftp" &&
          t.launch?.kind !== "tool" &&
          t.status !== "exited",
      ),
    )?.[0];
  }

  /** Shows the window that has a session of this connection. */
  private async showMovedConnection(connectionId: string): Promise<boolean> {
    const label = this.windowOfConnection(connectionId);
    if (!label) return false;
    return focusWindow(label).then(
      () => true,
      () => false,
    );
  }

  canMoveTab(tab: AppTab): boolean {
    // The window that browses through it asks this one about its tunnel.
    if ([...this.serverBrowsers.values()].some((browser) => browser.tabId === tab.id)) return false;
    return ["terminal", "desktop", "sftp", "web", "workspace"].includes(tab.kind);
  }

  /** A tab as another window needs it; tells the user when it cannot go now. */
  private packTab(tabId: string): MovedTab | null {
    const found = this.tabs.find((t) => t.id === tabId);
    if (!found || !this.canMoveTab(found)) return null;
    const tab = $state.snapshot(found) as AppTab;
    const all = [tab, ...(tab.workspacePanes ?? []).map((p) => p.tab)];
    const reason = all.some((t) => this.pendingLaunches.has(t.id))
      ? tr("Wait until the session has started")
        : all.some((t) => this.sftpTransferTabs.includes(t.id))
          ? tr("Wait for the current operation to finish")
          : this.unsavedFiles([tab]).length > 0
            ? tr("Save or close the file you are editing first")
            : null;
    if (reason) {
      this.showToast(reason, "error");
      return null;
    }
    const views: MovedTab["views"] = {};
    for (const t of all) {
      const view = this.terminalHandles.get(t.id)?.getView?.();
      if (view) views[t.id] = view;
      // It reaches only the terminals of one window.
      t.broadcast = false;
      t.activityAlert = false;
      if (t.kind === "desktop") {
        // The picture belongs to this window, so the other one connects again.
        delete t.sessionId;
        t.status = "connecting";
      }
    }
    return { tab, views };
  }

  /** Gives a tab a window of its own. */
  async moveTabToNewWindow(tabId: string): Promise<void> {
    const moved = this.packTab(tabId);
    if (!moved) return;
    try {
      const label = await openTabWindow(moved);
      const tab = this.findTab(tabId);
      // Until the window tells what it has.
      this.tabWindows[label] ??= { tabs: [moved.tab], live: tab ? this.liveSessionCount([tab]) : 0, unsaved: [] };
      if (tab) this.removeTab(tab);
    } catch (err) {
      this.showToast(err instanceof Error ? err.message : trBackend(String(err)), "error");
    }
  }

  async moveTabToMainWindow(tabId: string): Promise<void> {
    const moved = this.packTab(tabId);
    if (!moved) return;
    try {
      await returnTab(moved);
      const tab = this.findTab(tabId);
      if (tab) this.removeTab(tab);
    } catch (err) {
      this.showToast(err instanceof Error ? err.message : trBackend(String(err)), "error");
    }
  }

  /** Shows a tab that comes from another window. */
  receiveTab(moved: MovedTab): void {
    for (const [id, view] of Object.entries(moved.views)) this.movedViews.set(id, view);
    this.settingsOpen = false;
    this.activateNewTab(moved.tab);
    // The access of assistants may have changed since the tab was sent.
    this.followSharing(false);
  }

  private async showMovedTab(): Promise<void> {
    try {
      const moved = await takeMovedTab();
      if (moved) this.receiveTab(moved);
      this.movedTabShown = true;
    } catch (err) {
      this.showToast(err instanceof Error ? err.message : String(err), "error");
    }
  }

  /** The tab this window was opened for has arrived: from now on, no tabs means that it is over. */
  movedTabShown = $state(false);

  takeMovedView(tabId: string): TerminalViewState | undefined {
    const view = this.movedViews.get(tabId);
    this.movedViews.delete(tabId);
    return view;
  }

  /** What the main window has to know of this one. */
  tabWindowState(): TabWindowState {
    return {
      tabs: this.sessionTabs().map(({ id, kind, connectionId, status, shareMode, launch }) => ({
        id,
        kind,
        connectionId,
        status,
        shareMode,
        launch,
      })),
      live: this.liveSessionCount(this.tabs),
      unsaved: this.unsavedFiles(this.tabs),
    };
  }

  setTabWindow(label: string, state: TabWindowState | null): void {
    if (state) this.tabWindows[label] = state;
    else delete this.tabWindows[label];
    this.persistSessionRestoreSnapshot();
  }

  /** Ends everything in this window, after asking; false when the user keeps it. */
  async endTabWindow(): Promise<boolean> {
    if (!(await this.confirmClosingTabs(this.tabs, this.fileTransfers.length))) return false;
    for (const tab of this.sessionTabs()) await this.endSession(tab);
    this.tabs = [];
    return true;
  }

  /** What a terminal shows now, as output that draws it again. */
  terminalScreen(tabId: string): string {
    return this.terminalHandles.get(tabId)?.getScreen?.() ?? "";
  }

  registerTerminalHandle(
    tabId: string,
    handle: TerminalHandle,
  ): () => void {
    this.terminalHandles.set(tabId, handle);
    return () => {
      this.terminalHandles.delete(tabId);
    };
  }

  /** Opens the bar to find a text in a terminal; false when the tab is not one. */
  findInTerminal(tabId: string | undefined): boolean {
    const open = tabId ? this.terminalHandles.get(tabId)?.openFind : undefined;
    open?.();
    return Boolean(open);
  }

  /** Saves text where the user chooses; the WebView of macOS ignores plain downloads. */
  async saveText(
    dialogTitle: string,
    filename: string,
    content: string,
    what: string,
  ): Promise<boolean> {
    if (!isTauriRuntime()) {
      this.triggerTextDownload(filename, content);
      this.showToast(tr("Saved {what}", { what }));
      return true;
    }
    try {
      const path = await exportTextFile(dialogTitle, filename, content);
      this.showToast(path ? tr("Saved {what} to {path}", { what, path }) : tr("The {what} was not saved", { what }));
      return Boolean(path);
    } catch (err) {
      this.showToast(err instanceof Error ? err.message : String(err), "error");
      return false;
    }
  }

  private triggerTextDownload(filename: string, content: string): void {
    const blob = new Blob([content], { type: "text/plain;charset=utf-8" });
    const url = URL.createObjectURL(blob);
    const a = document.createElement("a");
    a.href = url;
    a.download = filename;
    document.body.appendChild(a);
    a.click();
    document.body.removeChild(a);
    URL.revokeObjectURL(url);
  }

  togglePinTab(tabId: string): void {
    const target = this.tabs.find((t) => t.id === tabId);
    if (!target) return;
    const nextPinned = !target.pinned;
    const updated = this.tabs.map((t) => (t.id === tabId ? { ...t, pinned: nextPinned } : t));
    const pinned = updated.filter((t) => t.pinned);
    const regular = updated.filter((t) => !t.pinned);
    this.tabs = [...pinned, ...regular];
    this.showToast(nextPinned ? tr("Pinned \"{title}\"", { title: target.title }) : tr("Unpinned \"{title}\"", { title: target.title }));
  }

  renameTab(tabId: string, newTitle: string): void {
    const trimmed = newTitle.trim();
    if (!trimmed) return;
    this.tabs = this.tabs.map((t) => (t.id === tabId ? { ...t, title: trimmed, renamed: true } : t));
    this.showToast(tr("Renamed tab to \"{trimmed}\"", { trimmed }));
  }

  setTabGroup(tabId: string, group: { name: string; color: string } | null): void {
    this.tabs = this.tabs.map((t) =>
      t.id === tabId ? { ...t, tabGroup: group ?? undefined } : t,
    );
    this.showToast(group ? tr("Assigned tab to group \"{name}\"", { name: group.name }) : tr("Removed tab group"));
  }

  async toggleTabBroadcast(tabId: string): Promise<void> {
    const target = this.tabs.find((t) => t.id === tabId);
    if (!target) return;
    const next = !target.broadcast;
    const joined =
      target.kind === "workspace"
        ? this.terminalPanes(target)
        : this.tabs.filter((t) => t.kind === "terminal" && (t.broadcast || t.id === tabId));
    if (next && !(await this.confirmBroadcast(joined))) return;
    if (target.kind === "workspace") {
      this.tabs = this.tabs.map((t) => {
        if (t.id !== tabId) return t;
        const nextPanes = (t.workspacePanes ?? []).map((p) =>
          p.tab.kind === "terminal"
            ? { ...p, tab: { ...p.tab, broadcast: next } }
            : p,
        );
        return { ...t, broadcast: next, workspacePanes: nextPanes };
      });
      const paneCount = (target.workspacePanes ?? []).filter(
        (p) => p.tab.kind === "terminal",
      ).length;
      this.showToast(
        next
          ? trn(paneCount, "Broadcast Command enabled across {n} terminal in \"{title}\"", "Broadcast Command enabled across {n} terminals in \"{title}\"", { title: target.title })
          : tr("Broadcast Command disabled for \"{title}\"", { title: target.title }),
      );
      return;
    }
    this.tabs = this.tabs.map((t) => (t.id === tabId ? { ...t, broadcast: next } : t));
    const count = this.tabs.filter((t) => t.broadcast).length;
    this.showToast(
      next
        ? trn(count, "Broadcast Input enabled ({n} tab active)", "Broadcast Input enabled ({n} tabs active)")
        : tr("Removed \"{title}\" from Broadcast Input", { title: target.title }),
    );
  }

  async toggleWorkspacePaneBroadcast(workspaceTabId: string, paneId: string): Promise<void> {
    const panes = this.tabs.find((t) => t.id === workspaceTabId)?.workspacePanes ?? [];
    const joins = panes.some((p) => p.paneId === paneId && !p.tab.broadcast);
    const joined = panes.filter((p) => p.tab.kind === "terminal" && (p.tab.broadcast || p.paneId === paneId));
    if (joins && !(await this.confirmBroadcast(joined.map((p) => p.tab)))) return;
    this.tabs = this.tabs.map((t) => {
      if (t.id !== workspaceTabId || !t.workspacePanes) return t;
      const nextPanes = t.workspacePanes.map((p) =>
        p.paneId === paneId
          ? { ...p, tab: { ...p.tab, broadcast: !p.tab.broadcast } }
          : p,
      );
      const anyOn = nextPanes.some((p) => p.tab.broadcast);
      return { ...t, broadcast: anyOn, workspacePanes: nextPanes };
    });
  }

  /** The other terminals that get what is typed in one: those of its workspace, or the other tabs. */
  private broadcastTargets(sourceTabId: string): AppTab[] {
    const workspace = this.workspaceOf(sourceTabId);
    const terminals = workspace ? this.terminalPanes(workspace) : this.tabs.filter((t) => t.kind === "terminal");
    if (!terminals.find((t) => t.id === sourceTabId)?.broadcast) return [];
    return terminals.filter(
      (t) => t.id !== sourceTabId && t.broadcast && t.sessionId && t.status === "connected",
    );
  }

  broadcastInput(sourceTabId: string, data: string): void {
    for (const tab of this.broadcastTargets(sourceTabId)) {
      void writePty(tab.sessionId!, data).catch(() => {});
    }
  }

  /** Pastes in the other terminals too, each the way its own program expects it. */
  broadcastPaste(sourceTabId: string, text: string): void {
    for (const tab of this.broadcastTargets(sourceTabId)) {
      void writePty(tab.sessionId!, pasted(text, this.marksPaste(tab.id))).catch(() => {});
    }
  }

  private marksPaste(tabId: string): boolean {
    return this.terminalHandles.get(tabId)?.marksPaste?.() ?? false;
  }

  setTabActivityMonitor(
    tabId: string,
    mode: "off" | "activity" | "silence",
  ): void {
    this.tabs = this.tabs.map((t) =>
      t.id === tabId ? { ...t, activityMonitorMode: mode, activityAlert: false } : t,
    );
    const label =
      mode === "off"
        ? tr("Activity Monitor off")
        : mode === "activity"
          ? tr("New output is reported while this tab is not in view")
          : tr("Silence for {activity_silence_timeout_secs} seconds after output is reported while this tab is not in view", { activity_silence_timeout_secs: this.settings.activity_silence_timeout_secs });
    this.showToast(label);
  }

  /** Marks a tab that is not in view, once until the user looks at it. */
  raiseActivityAlert(tab: AppTab): void {
    if (tab.activityAlert) return;
    this.patchTab(tab.id, { activityAlert: true });
    this.showToast(
      tab.activityMonitorMode === "silence"
        ? tr("\"{title}\" has gone quiet", { title: tab.title })
        : tr("New output in \"{title}\"", { title: tab.title }),
    );
  }

  clearActivityAlert(tabId: string): void {
    if (this.findTab(tabId)?.activityAlert) this.patchTab(tabId, { activityAlert: false });
  }

  /** How a tab is shared; for a workspace, the widest access any of its terminals has. */
  shareModeOf(tab: AppTab): ShareMode {
    if (tab.kind !== "workspace") return tab.shareMode ?? "none";
    const modes = this.terminalPanes(tab).map((t) => t.shareMode);
    return (["read_write", "read_only"] as const).find((m) => modes.includes(m)) ?? "none";
  }

  private terminalPanes(workspace: AppTab): AppTab[] {
    return (workspace.workspacePanes ?? []).map((p) => p.tab).filter((t) => t.kind === "terminal");
  }

  /** The name the assistant and the user see; numbered when a workspace has it twice. */
  sharedName(tab: AppTab): string {
    const workspace = this.workspaceOf(tab.id);
    if (!workspace) return tab.title;
    // By id, so that a window keeps its number when it is moved.
    const same = this.terminalPanes(workspace)
      .filter((t) => t.title === tab.title)
      .map((t) => t.id)
      .sort((a, b) => a.localeCompare(b, "en", { numeric: true }));
    return same.length > 1 ? `${tab.title} (${same.indexOf(tab.id) + 1})` : tab.title;
  }

  /** Applies the mode of a tab to its running session; `false` when that failed. */
  private async applyShareMode(tabId: string, previous: ShareMode): Promise<boolean> {
    const tab = this.findTab(tabId);
    if (!tab?.sessionId) return true;
    const mode = tab.shareMode ?? "none";
    try {
      await setSessionShare(
        tab.sessionId, this.sharedName(tab), tab.protocol ?? "ssh", mode, tab.connectionId ?? null, tab.shareAuto ?? false,
      );
      return true;
    } catch (err) {
      // An ended session has nothing left to share.
      if (this.findTab(tabId)?.status === "exited") return true;
      this.patchTab(tabId, { shareMode: previous });
      this.showToast(err instanceof Error ? err.message : String(err), "error");
      return false;
    }
  }

  /** Whether terminals can be shared with AI assistants. */
  get sharesWithAi(): boolean {
    return this.givesAllToAi || (this.settings.sharing_enabled && this.settings.ai_sharing_enabled);
  }

  /** Whether AI assistants reach every terminal and saved connection, not only what is shared. */
  get givesAllToAi(): boolean {
    return this.settings.ai_all_connections;
  }

  /** Whether an administrator decides this setting. */
  isManaged(setting: keyof SettingsDto): boolean {
    return this.settings.policy.managed.includes(setting);
  }

  /** Whether terminals can be shared with people. */
  get sharesWithPeople(): boolean {
    return this.settings.sharing_enabled && this.settings.person_sharing_enabled;
  }

  /**
   * Shares what the settings now share. The backend ended every share when sharing with assistants, or
   * the access to everything (`gaveAll` before), was turned off.
   */
  private followSharing(gaveAll: boolean): void {
    if (this.givesAllToAi) {
      this.shareWithAll(this.sessionTabs());
      return;
    }
    const all = gaveAll || !this.sharesWithAi;
    for (const tab of this.tabs) {
      for (const t of [tab, ...(tab.workspacePanes ?? []).map((p) => p.tab)]) {
        if ((t.shareMode ?? "none") !== "none" && (all || t.shareAuto)) {
          this.patchTab(t.id, { shareMode: "none", shareAuto: false });
        }
      }
    }
  }

  /** Shares these terminals because all are, except one in which a vault is unlocked. */
  private shareWithAll(tabs: (AppTab | undefined)[]): void {
    for (const tab of tabs) {
      if (tab?.kind !== "terminal" || tab.launch?.kind === "bitwarden_login") continue;
      if (!tab.sessionId || tab.status === "exited") continue;
      this.patchTab(tab.id, { shareMode: "read_write", shareAuto: true });
      void this.applyShareMode(tab.id, "none");
    }
  }

  setTabShareMode(tabId: string, mode: ShareMode): void {
    // Every terminal is shared: the settings decide.
    if (this.givesAllToAi) return;
    const target = this.findTab(tabId);
    if (!target) return;
    if (target.kind === "workspace") {
      void this.setWorkspaceShareMode(target, mode);
      return;
    }
    if (!target.sessionId && mode !== "none") {
      this.showToast(tr("This tab has no session to share"), "error");
      return;
    }
    this.patchTab(tabId, { shareMode: mode, shareAuto: false });
    void this.applyShareMode(tabId, target.shareMode ?? "none");
    if (mode === "none") {
      this.showToast(tr("Stopped sharing \"{title}\"", { title: target.title }));
    } else if (mode === "read_only") {
      this.showToast(tr("The AI assistant can now read \"{title}\"", { title: target.title }));
    } else {
      this.showToast(tr("The AI assistant can now read \"{title}\" and type in it", { title: target.title }));
    }
  }

  /** Shares every terminal of a workspace; one still connecting follows when its session starts. */
  private async setWorkspaceShareMode(workspace: AppTab, mode: ShareMode): Promise<void> {
    const terminals = this.terminalPanes(workspace);
    if (terminals.length === 0) {
      this.showToast(tr("\"{title}\" has no terminal to share", { title: workspace.title }), "error");
      return;
    }
    for (const t of terminals) this.patchTab(t.id, { shareMode: mode, shareAuto: false });
    const applied = await Promise.all(
      terminals.map((t) => this.applyShareMode(t.id, t.shareMode ?? "none")),
    );
    if (applied.includes(false)) return;
    if (mode === "none") {
      this.showToast(tr("Stopped sharing \"{title}\"", { title: workspace.title }));
      return;
    }
    const count = terminals.length;
    const others = (workspace.workspacePanes ?? []).length - count;
    this.showToast(
      (mode === "read_only"
        ? trn(count, "The AI assistant can now read {n} terminal of \"{title}\"", "The AI assistant can now read {n} terminals of \"{title}\"", { title: workspace.title })
        : trn(count, "The AI assistant can now read {n} terminal of \"{title}\" and type in it", "The AI assistant can now read {n} terminals of \"{title}\" and type in them", { title: workspace.title })) +
        (others > 0 ? tr("; {others} without a terminal left out", { others }) : ""),
    );
  }

  /** The list of recordings, open at the one with this id or at those with this name. */
  recordingsView = $state<{ id?: string; name?: string } | null>(null);

  /** Records a terminal from now on, or ends its recording and shows it. */
  async toggleTabRecording(tabId: string): Promise<void> {
    const target = this.findTab(tabId);
    if (!target?.sessionId) return;
    try {
      if (target.recording) {
        const id = await stopRecording(target.sessionId);
        this.patchTab(tabId, { recording: false });
        if (id) this.recordingsView = { id };
      } else {
        await startRecording(target.sessionId, target.title);
        this.patchTab(tabId, { recording: true });
        this.showToast(tr("Recording \"{title}\"…", { title: target.title }));
      }
    } catch (err) {
      this.showToast(err instanceof Error ? err.message : String(err), "error");
    }
  }

  /** Makes the shell of a terminal tell where each command begins and how it ends. */
  async markShellCommands(tabId: string): Promise<void> {
    const target = this.findTab(tabId);
    if (!target?.sessionId) return;
    try {
      await writePty(target.sessionId, shellIntegration(this.terminalHandles.get(tabId)?.getPlace?.()));
    } catch (err) {
      this.showToast(err instanceof Error ? err.message : String(err), "error");
    }
  }

  saveTabOutput(tabId: string): void {
    const target = this.tabs.find((t) => t.id === tabId);
    const handle = this.terminalHandles.get(tabId);
    if (!target || !handle) {
      this.showToast(tr("No terminal output available to save"), "error");
      return;
    }
    const text = handle.getOutput();
    const safeName = target.title.replace(/[^a-zA-Z0-9._-]+/g, "_");
    const stamp = new Date().toISOString().replace(/[:.]/g, "-").slice(0, 19);
    void this.saveText(
      tr("Save Output"),
      `${safeName}-output-${stamp}.log`,
      text,
      tr("output for \"{title}\"", { title: target.title }),
    );
  }

  async copyTabSelection(tabId: string): Promise<void> {
    const handle = this.terminalHandles.get(tabId);
    const sel = handle?.getSelection() ?? "";
    if (!sel) {
      this.showToast(tr("No text selected in terminal"), "error");
      return;
    }
    await this.copyText(tr("terminal selection"), sel);
  }

  splitWithTab(tabId: string, mode: "right" | "down", otherTabId?: string): void {
    this.activeTabId = tabId;
    this.splitMode = mode;
    if (otherTabId && otherTabId !== tabId) {
      this.secondaryTabId = otherTabId;
      this.focusedPane = "secondary";
    } else {
      const other = this.tabs.find((t) => t.id !== tabId);
      this.secondaryTabId = other ? other.id : null;
      this.focusedPane = "primary";
    }
  }

  async duplicateTab(tab: AppTab): Promise<void> {
    if (tab.kind === "terminal") {
      const launch = this.launchOf(tab);
      if (launch.kind === "tool" && isProxyTab(tab)) {
        // A second proxy needs a port of its own.
        const conn = this.connections.find((c) => c.id === launch.connectionId);
        if (conn) await this.openConnectionTool(conn, launch.toolKind);
        return;
      }
      const prepared = await this.prepareLaunch(launch, "connect");
      if (!prepared) return;
      await this.openTerminalTab(
        launch,
        { title: tab.title, protocol: tab.protocol ?? "ssh" },
        prepared.password,
      );
      return;
    }
    if (tab.connectionId && tab.kind !== "web") {
      const conn = this.connections.find((c) => c.id === tab.connectionId);
      if (conn) {
        if (tab.kind === "sftp") {
          await this.openSftpBrowser(conn);
          return;
        }
        await this.openConnection(conn, true);
        return;
      }
    }
    if (tab.kind === "desktop" && tab.desktopConfig) {
      this.activateNewTab({
        ...this.freshTab(tab),
        id: `desktop-quick-${this.nextLaunchId()}`,
        status: "connecting",
      });
    } else if (tab.kind === "web" && tab.webConfig) {
      this.activateNewTab({
        ...this.freshTab(tab),
        id: `web-${this.nextLaunchId()}`,
        status: "connecting",
      });
    } else {
      this.showToast(tr("This tab cannot be duplicated"), "error");
    }
  }

  /** A copy of a tab without the state of its session. */
  private freshTab(tab: AppTab): AppTab {
    return {
      id: tab.id,
      kind: tab.kind,
      title: tab.title,
      connectionId: tab.connectionId,
      protocol: tab.protocol,
      commandPreview: tab.commandPreview,
      status: tab.status,
      startedAt: new Date().toISOString(),
      desktopConfig: tab.desktopConfig,
      webConfig: tab.webConfig,
    };
  }

  async closeOtherTabs(keepTabId: string): Promise<void> {
    await this.closeTabs(this.tabs.filter((t) => t.id !== keepTabId && !t.pinned));
  }

  async closeTabsToSide(tabId: string, side: "left" | "right"): Promise<void> {
    const idx = this.tabs.findIndex((t) => t.id === tabId);
    if (idx === -1) return;
    await this.closeTabs(
      this.tabs.filter((t, i) => !t.pinned && (side === "left" ? i < idx : i > idx)),
    );
  }

  async closeAllTabs(): Promise<void> {
    await this.closeTabs(this.tabs.filter((t) => !t.pinned));
  }
}

export const store = new NookStore();
