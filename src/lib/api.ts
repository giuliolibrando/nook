import { Channel } from "@tauri-apps/api/core";
import { invokeWhenOpen } from "./appLock.svelte";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import type {
  ExportedDto,
  ExportRequest,
  NewSshKeyDto,
  NewSshKeyInput,
  GroupInput,
  GroupLoginDto,
  McpCommandDto,
  ClusterDto,
  ClusterProbeDto,
  ContainerDto,
  ReplyTemplateDto,
  SavedFolderDto,
  BackupArchiveResultDto,
  RestoreArchiveResultDto,
  ClientsToolsDto,
  ConnectionChange,
  ConnectionDetailDto,
  ConnectionSecretInfoDto,
  CloudSignIn,
  ConnectionToolKind,
  ContainerAction,
  CopyPasswordResultDto,
  DesktopEvent,
  DesktopStartInput,
  DirListingDto,
  DynamicRefreshSummaryDto,
  FolderDto,
  FolderProbeDto,
  HistoryDto,
  HostOnlineCheckDto,
  ImportAppliedDto,
  ImportedCommands,
  ImportKey,
  DiagnosisFinding,
  ImportPreviewDto,
  ImportSourceDto,
  InventorySnapshot,
  KeybindingGroupDto,
  McpApprovalRequestEvent,
  MonitoringEventDto,
  PtyDataEvent,
  PtyExitEvent,
  RevealedSecretDto,
  SaveConnectionDetailResult,
  SaveConnectionInput,
  SaveScriptInput,
  SaveSnippetInput,
  SaveVaultProfileInput,
  SaveVaultSettingsInput,
  ScriptDto,
  SessionLogsDto,
  SettingsDto,
  SftpBrowserRef,
  SftpDirection,
  SftpItem,
  SftpTransferProgressDto,
  SftpTransferResultDto,
  SnippetDto,
  RecordingDto,
  SessionShare,
  ViewerAccess,
  ShareAddress,
  SpawnedSession,
  SshAgentInfoDto,
  SshHostKeyCheckDto,
  SpiceEvent,
  SpiceStartInput,
  StartedDesktopSession,
  VaultWarning,
  TerminalThemePaletteDto,
  UpdateCheckDto,
  VaultStatusDto,
} from "./types";
import { BackendError, trBackend } from "./i18n.svelte";
import { DEFAULT_KEYBINDINGS } from "./shortcuts";

/** Calls the backend; its errors come in the language of the interface. */
async function invoke<T>(
  command: string,
  args?: Record<string, unknown> | Uint8Array,
  options?: { headers: Record<string, string> },
): Promise<T> {
  try {
    return await invokeWhenOpen<T>(command, args, options);
  } catch (err) {
    throw typeof err === "string" ? new BackendError(trBackend(err), err) : err;
  }
}

export const DEFAULT_SETTINGS: SettingsDto = {
  config_dir: "",
  policy: {
    managed: [],
    update_check: true,
    recording: true,
    saving_passwords: true,
    ignoring_certificates: true,
    vaults: null,
  },
  ui_color_scheme: "dark",
  ui_accent_color: "#2f6df6",
  ui_screenshot_directory: "",
  ui_screenshot_preview: false,
  ui_workspace_show_monitoring_bar: false,
  ui_workspace_hide_sidebar_on_open: false,
  sharing_enabled: true,
  person_sharing_enabled: true,
  ai_sharing_enabled: true,
  ai_all_connections: false,
  ui_language: "system",
  ui_renderer: "auto",
  ui_sidebar_width: 308,
  ui_sidebar_drag_resize: true,
  ui_sidebar_row_margin: 7,
  ui_sidebar_font_size: "medium",
  ui_environment_labels: "short",
  ui_environments: [{ name: "production", protected: true }, { name: "staging" }, { name: "development" }],
  ui_compact_ui: false,
  ui_compact_auto: false,
  ui_reveal_session_toolbar_on_hover: true,
  ui_session_toolbar_position: "top_centre",
  ui_remember_window_geometry: true,
  ui_window_title_shows_connection: false,
  ui_window_title_shows_path: false,
  ui_tab_title_format: "connection_name",
  ui_show_directional_tab_close: false,
  ui_confirm_close_connected_tab: true,
  ui_show_split_pane_labels: true,
  ui_hide_split_pane_hover_controls: false,
  ui_double_click_opens_new_session: false,
  ui_auto_hide_sidebar_on_connect: false,
  ui_startup_action: "none",
  ui_show_welcome_on_startup: true,
  ui_session_restore_enabled: false,
  ui_session_restore_prompt: true,
  ui_enable_tray_icon: true,
  ui_minimize_to_tray: false,
  ui_open_tunnelled_browser_in_embedded: true,
  ui_tunnel_browser_start_url: "https://www.google.com",
  ui_terminal_passthrough_ctrl: true,
  ui_keyboard_passthrough: false,
  ui_remote_desktop_auto_capture_shortcuts: false,
  terminal_font_family: "Monospace",
  terminal_font_size: 12,
  terminal_color_theme: "Follow System",
  terminal_scrollback_lines: 10000,
  terminal_cursor_shape: "Block",
  terminal_cursor_blink: "On",
  terminal_keep_history_on_reconnect: true,
  terminal_scroll_on_output: false,
  terminal_scroll_on_keystroke: true,
  terminal_show_scrollbar: true,
  terminal_copy_on_select: false,
  terminal_right_click_pastes: false,
  terminal_right_click_menu_when_captured: false,
  terminal_disable_app_mouse_capture: false,
  terminal_wheel_pages_on_alt_screen: false,
  terminal_allow_osc52_clipboard: false,
  terminal_confirm_multiline_paste: true,
  terminal_allow_hyperlinks: true,
  terminal_mouse_autohide: true,
  terminal_audible_bell: false,
  terminal_sftp_use_mc: false,
  terminal_close_on_clean_exit: false,
  terminal_option_is_meta: false,
  terminal_local_shell_command: "",
  logging_enabled: false,
  logging_directory: "logs",
  logging_retention_days: 30,
  logging_log_activity: true,
  logging_log_input: false,
  logging_log_output: false,
  terminal_log_timestamps: false,
  highlight_builtin_enabled: true,
  highlight_rules: [],
  connection_use_openh264: true,
  network_jump_host_id: null,
  network_proxy_jump: null,
  pre_connect_port_check: true,
  port_check_timeout_secs: 3,
  ssh_agent_socket: null,
  monitoring_enabled: true,
  monitoring_interval_secs: 3,
  monitoring_show_cpu: true,
  monitoring_show_memory: true,
  monitoring_show_disk: true,
  monitoring_show_network: true,
  monitoring_show_load: true,
  monitoring_show_system_info: true,
  activity_default_mode: "off",
  activity_quiet_period_secs: 10,
  activity_silence_timeout_secs: 30,
};

export function isTauriRuntime(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

export async function getInventory(): Promise<InventorySnapshot> {
  if (!isTauriRuntime()) {
    return {
      config_dir: "(browser preview)",
      platform: "macos",
      groups: [],
      connections: [],
      warnings: [],
    };
  }
  return invoke<InventorySnapshot>("get_inventory");
}

export async function saveConnection(input: SaveConnectionInput): Promise<InventorySnapshot> {
  return invoke<InventorySnapshot>("save_connection_cmd", { input });
}

export async function deleteConnections(
  connectionIds: string[],
): Promise<InventorySnapshot & VaultWarning> {
  return invoke<InventorySnapshot & VaultWarning>("delete_connections_cmd", { connectionIds });
}

export async function createGroup(
  input: GroupInput,
  login: GroupLoginDto,
  password: string | null,
): Promise<InventorySnapshot> {
  return invoke<InventorySnapshot>("create_group_cmd", { input, login, password });
}

/** Whether the vault for the password of a group, maybe a new one, is locked. */
export async function checkGroupVault(
  groupId: string | null,
  parentId: string | null,
): Promise<ConnectionSecretInfoDto> {
  return invoke<ConnectionSecretInfoDto>("check_group_vault_cmd", { groupId, parentId });
}

export async function getSnippets(): Promise<SnippetDto[]> {
  if (!isTauriRuntime()) return [];
  return invoke<SnippetDto[]>("get_snippets");
}

export async function saveSnippet(input: SaveSnippetInput): Promise<SnippetDto[]> {
  return invoke<SnippetDto[]>("save_snippet_cmd", { input });
}

export async function deleteSnippet(snippetId: string): Promise<SnippetDto[]> {
  return invoke<SnippetDto[]>("delete_snippet_cmd", { snippetId });
}

export async function getScripts(): Promise<ScriptDto[]> {
  if (!isTauriRuntime()) return [];
  return invoke<ScriptDto[]>("get_scripts");
}

export async function saveScript(input: SaveScriptInput): Promise<ScriptDto[]> {
  return invoke<ScriptDto[]>("save_script_cmd", { input });
}

export async function deleteScript(scriptId: string): Promise<ScriptDto[]> {
  return invoke<ScriptDto[]>("delete_script_cmd", { scriptId });
}

export async function getHistory(): Promise<HistoryDto[]> {
  if (!isTauriRuntime()) return [];
  return invoke<HistoryDto[]>("get_history");
}

export async function clearHistory(): Promise<void> {
  return invoke<void>("clear_history_cmd");
}

export async function getSettings(): Promise<SettingsDto> {
  if (!isTauriRuntime()) {
    return { ...DEFAULT_SETTINGS, config_dir: "(browser preview)" };
  }
  return invoke<SettingsDto>("get_settings");
}

export async function saveSettings(input: SettingsDto): Promise<SettingsDto> {
  return invoke<SettingsDto>("save_settings_cmd", { input });
}

export async function previewSshConfigImport(): Promise<ImportPreviewDto> {
  return invoke<ImportPreviewDto>("preview_ssh_config_import_cmd");
}

export async function applySshConfigImport(): Promise<ImportAppliedDto> {
  return invoke<ImportAppliedDto>("apply_ssh_config_import_cmd");
}

export async function spawnLocalShell(cols: number, rows: number): Promise<SpawnedSession> {
  return invoke<SpawnedSession>("spawn_local_shell", { cols, rows });
}

export async function spawnConnection(
  connectionId: string,
  cols: number,
  rows: number,
  launchId: string,
  asSsh = false,
  container: string | null = null,
  logs = false,
): Promise<SpawnedSession> {
  return invoke<SpawnedSession>("spawn_connection", {
    connectionId,
    launchId,
    asSsh,
    container,
    logs,
    cols,
    rows,
  });
}

/** Stops a connection that `spawnConnection` is still opening, with its pre-connect task. */
export async function cancelLaunch(launchId: string): Promise<void> {
  if (!isTauriRuntime()) return;
  return invoke<void>("cancel_launch_cmd", { launchId });
}

export async function spawnQuickConnect(
  target: string,
  cols: number,
  rows: number,
  protocol = "ssh",
  password: string | null = null,
): Promise<SpawnedSession> {
  return invoke<SpawnedSession>("spawn_quick_connect", {
    target,
    protocol,
    password,
    cols,
    rows,
  });
}

export async function shareAddresses(): Promise<ShareAddress[]> {
  if (!isTauriRuntime()) return [];
  return invoke<ShareAddress[]>("share_addresses_cmd");
}

export async function startSessionShare(
  sessionId: string,
  options: { title: string; address: string; encrypted: boolean; screen: string | null },
): Promise<SessionShare> {
  return invoke<SessionShare>("start_session_share_cmd", { sessionId, options });
}

export async function stopSessionShare(sessionId: string): Promise<void> {
  return invoke<void>("stop_session_share_cmd", { sessionId });
}

export async function listSessionShares(): Promise<SessionShare[]> {
  if (!isTauriRuntime()) return [];
  return invoke<SessionShare[]>("list_session_shares_cmd");
}

/** Lets a viewer of a session watch, or type too, or sends them away. */
export async function setViewerAccess(sessionId: string, viewer: number, access: ViewerAccess): Promise<void> {
  return invoke<void>("set_viewer_access_cmd", { sessionId, viewer, access });
}

export async function onSessionShare(cb: (share: SessionShare) => void): Promise<() => void> {
  if (!isTauriRuntime()) return () => {};
  return listen<SessionShare>("session-share:changed", (ev) => cb(ev.payload));
}

export async function startRecording(sessionId: string, name: string): Promise<void> {
  return invoke<void>("start_recording_cmd", { sessionId, name });
}

/** Ends a recording and returns its id, if there was one. */
export async function stopRecording(sessionId: string): Promise<string | null> {
  return invoke<string | null>("stop_recording_cmd", { sessionId });
}

export async function listRecordings(): Promise<RecordingDto[]> {
  if (!isTauriRuntime()) return [];
  return invoke<RecordingDto[]>("list_recordings_cmd");
}

export async function readRecordingText(id: string): Promise<string> {
  return invoke<string>("read_recording_cmd", { id });
}

export async function deleteRecording(id: string): Promise<void> {
  return invoke<void>("delete_recording_cmd", { id });
}

export async function writePty(sessionId: string, data: string): Promise<void> {
  return invoke<void>("write_pty", { sessionId, data });
}

export async function resizePty(sessionId: string, cols: number, rows: number): Promise<void> {
  return invoke<void>("resize_pty", { sessionId, cols, rows });
}

export interface PtyAttachSnapshot {
  chunks_b64: string[];
  /** The `seq` of the first output that is not in `chunks_b64`. */
  next_seq: number;
  /** The output has been shown before, in another window. */
  replay: boolean;
  exited: boolean;
  exit_code: number | null;
  ready: boolean;
}

export async function attachPty(sessionId: string): Promise<PtyAttachSnapshot> {
  if (!isTauriRuntime()) {
    return { chunks_b64: [], next_seq: 0, replay: false, exited: false, exit_code: null, ready: true };
  }
  return invoke<PtyAttachSnapshot>("attach_pty", { sessionId });
}

/** The terminal has shown the output before the piece `next`, and can take more. */
export function ptyShown(sessionId: string, next: number): void {
  if (isTauriRuntime()) void invoke("pty_shown", { sessionId, next }).catch(() => {});
}

export async function setSessionShare(
  sessionId: string,
  name: string,
  protocol: string,
  mode: "none" | "read_only" | "read_write",
  connectionId: string | null = null,
  /** It is shared only because every terminal is. */
  automatic = false,
): Promise<void> {
  if (!isTauriRuntime()) return;
  return invoke<void>("set_session_share_cmd", { sessionId, name, protocol, mode, connectionId, automatic });
}

/** Gives AI assistants access to all connections, or ends it. Saving the settings does not change it. */
export async function setAiAllConnections(on: boolean): Promise<SettingsDto> {
  if (!isTauriRuntime()) return { ...DEFAULT_SETTINGS, ai_all_connections: on };
  return invoke<SettingsDto>("set_ai_all_connections_cmd", { on });
}

/** Whether the assistant still waits for a connection it asked for, and may have it. */
export async function mcpWaits(requestId: string): Promise<boolean> {
  if (!isTauriRuntime()) return true;
  return invoke<boolean>("mcp_waits_cmd", { requestId });
}

/** The settings were saved, maybe in another window. */
export async function onSettingsChanged(cb: () => void): Promise<UnlistenFn> {
  if (!isTauriRuntime()) return () => {};
  return listen("settings:changed", () => cb());
}

/** An assistant asks to open a saved connection. */
export async function onMcpOpenConnection(
  cb: (request: { request_id: string; connection_id: string }) => void,
): Promise<UnlistenFn> {
  if (!isTauriRuntime()) return () => {};
  return listen<{ request_id: string; connection_id: string }>("mcp:open-connection", (event) => cb(event.payload));
}

/** Tells the assistant in which session the connection is open, or why it is not. */
export async function mcpOpened(requestId: string, sessionId: string | null, error: string | null): Promise<void> {
  if (!isTauriRuntime()) return;
  return invoke<void>("mcp_opened_cmd", { requestId, sessionId, error });
}

export async function onMcpApprovalRequest(
  cb: (event: McpApprovalRequestEvent) => void,
): Promise<UnlistenFn> {
  if (!isTauriRuntime()) return () => {};
  return listen<McpApprovalRequestEvent>("mcp:approval-request", (event) => cb(event.payload));
}

/** A request nobody answered in time, by its id. */
export async function onMcpApprovalExpired(cb: (requestId: string) => void): Promise<UnlistenFn> {
  if (!isTauriRuntime()) return () => {};
  return listen<string>("mcp:approval-over", (event) => cb(event.payload));
}

export async function resolveMcpApproval(
  requestId: string,
  decision: "allow_once" | "allow_all" | "deny",
): Promise<void> {
  if (!isTauriRuntime()) return;
  return invoke<void>("resolve_mcp_approval_cmd", { requestId, decision });
}

export async function closePty(sessionId: string): Promise<void> {
  return invoke<void>("close_pty", { sessionId });
}

export async function onPtyData(cb: (event: PtyDataEvent) => void): Promise<UnlistenFn> {
  if (!isTauriRuntime()) {
    return () => {};
  }
  return listen<PtyDataEvent>("pty:data", (ev) => cb(ev.payload));
}

/** The login of a session is over. */
export async function onPtyReady(cb: (sessionId: string) => void): Promise<UnlistenFn> {
  if (!isTauriRuntime()) {
    return () => {};
  }
  return listen<string>("pty:ready", (ev) => cb(ev.payload));
}

export async function onPtyExit(cb: (event: PtyExitEvent) => void): Promise<UnlistenFn> {
  if (!isTauriRuntime()) {
    return () => {};
  }
  return listen<PtyExitEvent>("pty:exit", (ev) => cb(ev.payload));
}

export function decodeBase64ToBytes(b64: string): Uint8Array {
  const binary = atob(b64);
  const bytes = new Uint8Array(binary.length);
  for (let i = 0; i < binary.length; i += 1) {
    bytes[i] = binary.charCodeAt(i);
  }
  return bytes;
}

export async function startDesktopSession(
  input: DesktopStartInput,
  onFrame: (buffer: ArrayBuffer) => void,
  onEvent: (event: DesktopEvent) => void,
): Promise<StartedDesktopSession> {
  let sessionId: string | null = null;
  let shown = 0;
  // The backend stops reading from the server while too many pictures wait to be painted.
  const reportShown = () => {
    if (sessionId === null || shown < REPORT_SHOWN_BYTES) return;
    const bytes = shown;
    shown = 0;
    void invoke("desktop_frames_shown", { sessionId, bytes }).catch(() => {});
  };
  const frameChannel = new Channel<ArrayBuffer>((buffer) => {
    try {
      onFrame(buffer);
    } finally {
      shown += framePixelBytes(buffer);
      reportShown();
    }
  });
  const eventChannel = new Channel<DesktopEvent>(onEvent);
  const started = await invoke<StartedDesktopSession>("start_desktop_session", {
    input,
    onFrame: frameChannel,
    onEvent: eventChannel,
  });
  sessionId = started.session_id;
  reportShown();
  return started;
}

/** Well below what the backend lets wait, so that a rest not reported does no harm. */
const REPORT_SHOWN_BYTES = 4 * 1024 * 1024;

/** The bytes of pixels in a packet: only a rectangle (kind 1) has any. */
function framePixelBytes(buffer: ArrayBuffer): number {
  if (buffer.byteLength < 12) return 0;
  const view = new DataView(buffer);
  if (view.getUint8(0) !== 1) return 0;
  return view.getUint16(6, true) * view.getUint16(8, true) * 4;
}

/** Opens a SPICE desktop in the viewer of this computer. `closeDesktopSession` closes it. */
export async function startSpiceSession(
  input: SpiceStartInput,
  onEvent: (event: SpiceEvent) => void,
): Promise<StartedDesktopSession> {
  return invoke<StartedDesktopSession>("start_spice_session", {
    input,
    onEvent: new Channel<SpiceEvent>(onEvent),
  });
}

export async function desktopMouseMove(
  sessionId: string,
  x: number,
  y: number,
  buttons: number,
): Promise<void> {
  return invoke<void>("desktop_mouse_move", { sessionId, x, y, buttons });
}

export async function desktopMouseButton(
  sessionId: string,
  x: number,
  y: number,
  button: number,
  pressed: boolean,
  vncButtonsMask: number,
): Promise<void> {
  return invoke<void>("desktop_mouse_button", {
    sessionId,
    x,
    y,
    button,
    pressed,
    vncButtonsMask,
  });
}

export async function desktopWheel(
  sessionId: string,
  x: number,
  y: number,
  horizontal: number,
  vertical: number,
  vncButtonsMask: number,
): Promise<void> {
  return invoke<void>("desktop_wheel", {
    sessionId,
    x,
    y,
    horizontal,
    vertical,
    vncButtonsMask,
  });
}

/** The server sends (almost) no pictures of a desktop that is not on the screen. */
export async function desktopSetVisible(sessionId: string, visible: boolean): Promise<void> {
  return invoke<void>("desktop_set_visible", { sessionId, visible });
}

export async function desktopKey(
  sessionId: string,
  scancode: number | null,
  extended: boolean,
  unicode: string | null,
  keysym: number | null,
  pressed: boolean,
): Promise<void> {
  return invoke<void>("desktop_key", {
    sessionId,
    scancode,
    extended,
    unicode,
    keysym,
    pressed,
  });
}

export async function desktopCtrlAltDel(sessionId: string): Promise<void> {
  return invoke<void>("desktop_ctrl_alt_del", { sessionId });
}

export async function desktopResize(
  sessionId: string,
  width: number,
  height: number,
  scalePercent: number | null = null,
): Promise<void> {
  return invoke<void>("desktop_resize", { sessionId, width, height, scalePercent });
}

export async function desktopRefresh(sessionId: string): Promise<void> {
  return invoke<void>("desktop_refresh", { sessionId });
}

export async function desktopClipboardSet(sessionId: string, text: string): Promise<void> {
  return invoke<void>("desktop_clipboard_set", { sessionId, text });
}

/** Puts dropped files on the clipboard of the remote computer. It takes care of `folder`. */
export async function desktopOfferFiles(sessionId: string, folder: string): Promise<number> {
  return invoke<number>("desktop_offer_files", { sessionId, folder });
}

/** Saves the files that were copied on the remote computer into `folder`. */
export async function desktopSaveFiles(
  sessionId: string,
  folder: string,
  onProgress: (progress: SftpTransferProgressDto) => void,
): Promise<{ files: number; cancelled: boolean }> {
  return invoke<{ files: number; cancelled: boolean }>("desktop_save_files", {
    sessionId,
    folder,
    onProgress: new Channel<SftpTransferProgressDto>(onProgress),
  });
}

export async function desktopCancelSave(sessionId: string): Promise<void> {
  return invoke<void>("desktop_cancel_save", { sessionId });
}

export async function desktopTypeText(sessionId: string, text: string): Promise<void> {
  return invoke<void>("desktop_type_text", { sessionId, text });
}

export async function desktopSetViewOnly(sessionId: string, enabled: boolean): Promise<void> {
  return invoke<void>("desktop_set_view_only", { sessionId, enabled });
}

export async function closeDesktopSession(sessionId: string): Promise<void> {
  return invoke<void>("close_desktop_session", { sessionId });
}

export async function getVaultStatus(): Promise<VaultStatusDto> {
  if (!isTauriRuntime()) {
    return {
      preferred_backend: "macos_keychain",
      preferred_backend_label: "macOS Keychain",
      enable_fallback: true,
      kdbx_enabled: false,
      kdbx_path: null,
      kdbx_unlocked: false,
      bitwarden_unlocked: false,
      bitwarden_server_url: null,
      onepassword_unlocked: false,
      passbolt_unlocked: false,
      portable_unlocked: false,
      pass_store_dir: null,
      available_backends: [],
      detected_managers: [],
      backend_profiles: [],
    };
  }
  return invoke<VaultStatusDto>("get_vault_status");
}

export async function saveVaultSettings(input: SaveVaultSettingsInput): Promise<VaultStatusDto> {
  return invoke<VaultStatusDto>("save_vault_settings_cmd", { input });
}

export async function unlockVaultBackend(
  backend: string,
  secret: string,
  remember = false,
): Promise<VaultStatusDto> {
  return invoke<VaultStatusDto>("unlock_vault_backend_cmd", { backend, secret, remember });
}

export async function lockVaultBackend(backend: string): Promise<VaultStatusDto> {
  return invoke<VaultStatusDto>("lock_vault_backend_cmd", { backend });
}

export async function saveVaultProfile(input: SaveVaultProfileInput): Promise<VaultStatusDto> {
  return invoke<VaultStatusDto>("save_vault_profile_cmd", { input });
}

export async function deleteVaultProfile(profileId: string): Promise<VaultStatusDto> {
  return invoke<VaultStatusDto>("delete_vault_profile_cmd", { profileId });
}

export async function unlockVaultProfile(
  profileId: string,
  secret: string,
  remember = false,
): Promise<VaultStatusDto> {
  return invoke<VaultStatusDto>("unlock_vault_profile_cmd", { profileId, secret, remember });
}

export async function lockVaultProfile(profileId: string): Promise<VaultStatusDto> {
  return invoke<VaultStatusDto>("lock_vault_profile_cmd", { profileId });
}

export async function checkConnectionSecret(
  connectionId: string,
): Promise<ConnectionSecretInfoDto> {
  return invoke<ConnectionSecretInfoDto>("check_connection_secret_cmd", { connectionId });
}

export async function revealConnectionSecret(
  connectionId: string,
  unlockSecret?: string,
): Promise<RevealedSecretDto> {
  return invoke<RevealedSecretDto>("reveal_connection_secret_cmd", {
    connectionId,
    unlockSecret: unlockSecret && unlockSecret.length > 0 ? unlockSecret : null,
  });
}

export async function storeConnectionSecret(
  connectionId: string,
  username: string | null,
  password: string,
  domain: string | null,
): Promise<string> {
  return invoke<string>("store_connection_secret_cmd", {
    connectionId,
    username,
    password,
    domain,
  });
}

/** Returns a note for the user when the entry had to stay, because another connection uses it. */
export async function deleteConnectionSecret(connectionId: string): Promise<string | null> {
  return invoke<string | null>("delete_connection_secret_cmd", { connectionId });
}

export async function copyTextNative(text: string): Promise<void> {
  return invoke<void>("copy_text_cmd", { text });
}

export async function readTextNative(): Promise<string> {
  if (!isTauriRuntime()) return "";
  return invoke<string>("read_text_cmd");
}

export async function copyConnectionPasswordNative(
  connectionId: string,
): Promise<CopyPasswordResultDto> {
  return invoke<CopyPasswordResultDto>("copy_connection_password_cmd", { connectionId });
}

export async function sftpListLocal(path: string | null = null): Promise<DirListingDto> {
  return invoke<DirListingDto>("sftp_list_local_cmd", { path });
}

export async function sftpMkdirLocal(path: string): Promise<void> {
  return invoke<void>("sftp_mkdir_local_cmd", { path });
}

export async function sftpDeleteLocal(path: string): Promise<void> {
  return invoke<void>("sftp_delete_local_cmd", { path });
}

/** Resolves to `false`, having done nothing, when a file has that name and `overwrite` is not set. */
export async function sftpRenameLocal(
  oldPath: string,
  newPath: string,
  overwrite: boolean,
): Promise<boolean> {
  return invoke<boolean>("sftp_rename_local_cmd", { oldPath, newPath, overwrite });
}

export async function sftpListRemote(
  browser: SftpBrowserRef,
  path: string | null = null,
): Promise<DirListingDto> {
  return invoke<DirListingDto>("sftp_list_remote_cmd", { ...browser, path });
}

/** Which of these links on the server lead to a folder. */
export async function sftpLinkedFolders(browser: SftpBrowserRef, links: string[]): Promise<string[]> {
  return invoke<string[]>("sftp_linked_folders_cmd", { ...browser, links });
}

/**
 * Copies files and folders into `destDir` on the other side, reporting progress. Without
 * `overwrite`, nothing is copied when something is already there, and the result says what.
 */
export async function sftpTransfer(
  browser: SftpBrowserRef,
  transferId: string,
  direction: SftpDirection,
  items: SftpItem[],
  destDir: string,
  overwrite: boolean,
  onProgress: (progress: SftpTransferProgressDto) => void,
): Promise<SftpTransferResultDto> {
  return invoke<SftpTransferResultDto>("sftp_transfer_cmd", {
    ...browser,
    transferId,
    direction,
    items,
    destDir,
    overwrite,
    onProgress: new Channel<SftpTransferProgressDto>(onProgress),
  });
}

/** Stops a running transfer. The files copied until then stay. */
export async function sftpCancelTransfer(transferId: string): Promise<boolean> {
  return invoke<boolean>("sftp_cancel_transfer_cmd", { transferId });
}

/** Ends the connection of an SFTP browser. It cannot be used again. */
export async function sftpClose(browserId: string): Promise<void> {
  return invoke<void>("sftp_close_cmd", { browserId });
}

export async function sftpMkdirRemote(browser: SftpBrowserRef, remotePath: string): Promise<void> {
  return invoke<void>("sftp_mkdir_remote_cmd", { ...browser, remotePath });
}

export async function sftpDeleteRemote(
  browser: SftpBrowserRef,
  items: SftpItem[],
): Promise<void> {
  return invoke<void>("sftp_delete_remote_cmd", { ...browser, items });
}

/** As `sftpRenameLocal`, on the server. */
export async function sftpRenameRemote(
  browser: SftpBrowserRef,
  oldPath: string,
  newPath: string,
  overwrite: boolean,
): Promise<boolean> {
  return invoke<boolean>("sftp_rename_remote_cmd", { ...browser, oldPath, newPath, overwrite });
}

export async function sftpReadLocalFile(path: string): Promise<string> {
  return invoke<string>("sftp_read_local_file_cmd", { path });
}

export async function sftpWriteLocalFile(path: string, content: string): Promise<void> {
  return invoke<void>("sftp_write_local_file_cmd", { path, content });
}

export async function sftpOpenLocal(path: string): Promise<void> {
  return invoke<void>("sftp_open_local_cmd", { path });
}

export async function sftpChmodLocal(path: string, modeOctal: string): Promise<void> {
  return invoke<void>("sftp_chmod_local_cmd", { path, modeOctal });
}

export async function sftpReadRemoteFile(
  browser: SftpBrowserRef,
  remotePath: string,
): Promise<string> {
  return invoke<string>("sftp_read_remote_file_cmd", { ...browser, remotePath });
}

export async function sftpWriteRemoteFile(
  browser: SftpBrowserRef,
  remotePath: string,
  content: string,
): Promise<void> {
  return invoke<void>("sftp_write_remote_file_cmd", { ...browser, remotePath, content });
}

export async function sftpOpenRemote(
  browser: SftpBrowserRef,
  remotePath: string,
): Promise<string> {
  return invoke<string>("sftp_open_remote_cmd", { ...browser, remotePath });
}

export async function sftpChmodRemote(
  browser: SftpBrowserRef,
  remotePath: string,
  modeOctal: string,
): Promise<void> {
  return invoke<void>("sftp_chmod_remote_cmd", { ...browser, remotePath, modeOctal });
}

export async function openExternalUrl(url: string): Promise<void> {
  return invoke<void>("open_external_url_cmd", { url });
}

export async function startMonitoring(
  sessionId: string,
  connectionId: string,
  onEvent: (ev: MonitoringEventDto) => void,
): Promise<void> {
  const channel = new Channel<MonitoringEventDto>(onEvent);
  return invoke<void>("start_monitoring_cmd", { sessionId, connectionId, onEvent: channel });
}

export async function stopMonitoring(sessionId: string): Promise<void> {
  return invoke<void>("stop_monitoring_cmd", { sessionId });
}

export async function refreshDynamicFolder(groupId: string): Promise<DynamicRefreshSummaryDto> {
  return invoke<DynamicRefreshSummaryDto>("refresh_dynamic_folder_cmd", { groupId });
}

/** Opens a device of a private network with another protocol from now on. */
export async function setDeviceProtocol(connectionId: string, protocol: string): Promise<InventorySnapshot> {
  return invoke<InventorySnapshot>("set_device_protocol_cmd", { connectionId, protocol });
}

/** Logs in to a device of a private network with the login of its folder from now on, or not any more. */
export async function setDeviceLogin(connectionId: string, ofFolder: boolean): Promise<InventorySnapshot> {
  return invoke<InventorySnapshot>("set_device_login_cmd", { connectionId, ofFolder });
}

export async function getCluster(groupId: string): Promise<ClusterDto> {
  return invoke<ClusterDto>("get_cluster_cmd", { groupId });
}

export async function saveCluster(
  input: ClusterDto,
  password: string | null,
): Promise<SavedFolderDto> {
  return invoke<SavedFolderDto>("save_cluster_cmd", { input, password });
}

/** Runs `kubectl` for a cluster that may not be saved yet. */
export async function probeCluster(
  input: ClusterDto,
  password: string | null,
  contextsOnly: boolean,
): Promise<ClusterProbeDto> {
  return invoke<ClusterProbeDto>("probe_cluster_cmd", { input, password, contextsOnly });
}

export async function checkClusterHostKeys(input: ClusterDto): Promise<SshHostKeyCheckDto | null> {
  return invoke<SshHostKeyCheckDto | null>("check_cluster_host_keys_cmd", { input });
}

export async function getFolder(groupId: string): Promise<FolderDto> {
  return invoke<FolderDto>("get_folder_cmd", { groupId });
}

export async function saveFolder(
  input: FolderDto,
  password: string | null,
): Promise<SavedFolderDto> {
  return invoke<SavedFolderDto>("save_folder_cmd", { input, password });
}

/** Lists what a folder that may not be saved yet would hold. */
export async function probeFolder(
  input: FolderDto,
  password: string | null,
): Promise<FolderProbeDto> {
  return invoke<FolderProbeDto>("probe_folder_cmd", { input, password });
}

export async function checkFolderHostKeys(input: FolderDto): Promise<SshHostKeyCheckDto | null> {
  return invoke<SshHostKeyCheckDto | null>("check_folder_host_keys_cmd", { input });
}

export function createEmptyFolder(
  kind: FolderDto["kind"],
  parentId: string | null = null,
): FolderDto {
  return {
    id: null,
    kind,
    name: "",
    icon: null,
    parent_id: parentId,
    description: null,
    environment: null,
    timeout_secs: 30,
    host: "",
    port: 22,
    username: kind === "proxmox" ? "root" : null,
    auth: "key",
    key_path: null,
    jump_host_id: null,
    ssh_through_host: true,
    serial_fallback: true,
    include_stopped: true,
    network: "tailscale",
    rdp_username: null,
    show_offline: true,
    session: kind === "script" ? null : createEmptyConnectionDetail("ssh"),
    script: "",
    working_directory: null,
  };
}

export async function listPodContainers(connectionId: string): Promise<ContainerDto[]> {
  return invoke<ContainerDto[]>("list_pod_containers_cmd", { connectionId });
}

export function createEmptyCluster(parentId: string | null = null): ClusterDto {
  return {
    id: null,
    name: "",
    icon: null,
    parent_id: parentId,
    remote: true,
    host: "",
    port: 22,
    username: null,
    auth: "key",
    key_path: null,
    jump_host_id: null,
    kubectl: null,
    kubeconfig: null,
    context: null,
    run_as: null,
    namespaces: [],
    shell: null,
    show_finished: false,
    environment: null,
    timeout_secs: 30,
    retry_interval_secs: 10,
    refresh_interval_secs: null,
    session: createEmptyConnectionDetail("kubernetes", 0),
  };
}

export async function setGroupExpanded(groupId: string, expanded: boolean): Promise<void> {
  if (!isTauriRuntime()) return;
  return invoke<void>("set_group_expanded_cmd", { groupId, expanded });
}

export async function updateGroup(
  groupId: string,
  input: GroupInput,
  login: GroupLoginDto,
  password: string | null,
  force = false,
): Promise<InventorySnapshot & VaultWarning> {
  return invoke<InventorySnapshot & VaultWarning>("update_group_cmd", {
    groupId,
    input,
    login,
    password,
    force,
  });
}

export async function deleteGroup(
  groupId: string,
  force = false,
): Promise<InventorySnapshot & VaultWarning> {
  return invoke<InventorySnapshot & VaultWarning>("delete_group_cmd", { groupId, force });
}

export async function moveConnections(
  connectionIds: string[],
  targetGroupId: string | null,
  beforeConnectionId: string | null = null,
  force = false,
): Promise<InventorySnapshot & VaultWarning> {
  return invoke<InventorySnapshot & VaultWarning>("move_connections_cmd", {
    connectionIds,
    targetGroupId,
    beforeConnectionId,
    force,
  });
}

/** Makes the same change to several connections, all or none. */
export async function changeConnections(
  connectionIds: string[],
  change: ConnectionChange,
): Promise<InventorySnapshot> {
  const { username, port, addTags, removeTags, ssh } = change;
  return invoke<InventorySnapshot>("change_connections_cmd", {
    connectionIds,
    change: { username, port, add_tags: addTags, remove_tags: removeTags, ...ssh },
  });
}

/** Gives another environment, or none, to all the connections and groups that have `from`. */
export async function replaceEnvironment(from: string, to: string | null): Promise<InventorySnapshot> {
  return invoke<InventorySnapshot>("replace_environment_cmd", { from, to });
}

export async function detectClientsTools(): Promise<ClientsToolsDto> {
  if (!isTauriRuntime()) {
    return {
      core_clients: [],
      container_clients: [],
      openh264_available: false,
    };
  }
  return invoke<ClientsToolsDto>("detect_clients_tools_cmd");
}

export async function getSshAgentInfo(): Promise<SshAgentInfoDto> {
  if (!isTauriRuntime()) {
    return {
      running: false,
      socket_path: null,
      loaded_keys: [],
      available_keys: [],
      error: null,
    };
  }
  return invoke<SshAgentInfoDto>("get_ssh_agent_info_cmd");
}

export async function startSshAgent(): Promise<SshAgentInfoDto> {
  return invoke<SshAgentInfoDto>("start_ssh_agent_cmd");
}

export async function addSshAgentKey(path: string): Promise<SshAgentInfoDto> {
  return invoke<SshAgentInfoDto>("add_ssh_agent_key_cmd", { path });
}

/** Makes a new key in `~/.ssh`. */
export async function createSshKey(key: NewSshKeyInput, passphrase: string | null): Promise<NewSshKeyDto> {
  return invoke<NewSshKeyDto>("create_ssh_key_cmd", { key, passphrase });
}

/** Makes the temporary folder for files dragged into the window, and returns its path. */
export async function beginDrop(): Promise<string> {
  return invoke<string>("begin_drop_cmd");
}

export async function addDroppedFolder(folder: string, path: string): Promise<void> {
  await invoke("add_dropped_folder_cmd", { folder, path });
}

export async function addDroppedPart(folder: string, path: string, part: Uint8Array): Promise<void> {
  await invoke("add_dropped_part_cmd", part, {
    headers: { "nook-folder": encodeURIComponent(folder), "nook-path": encodeURIComponent(path) },
  });
}

export async function endDrop(folder: string): Promise<void> {
  await invoke("end_drop_cmd", { folder });
}

export async function removeSshAgentKey(path: string): Promise<SshAgentInfoDto> {
  return invoke<SshAgentInfoDto>("remove_ssh_agent_key_cmd", { path });
}

export async function listKeybindings(): Promise<KeybindingGroupDto[]> {
  if (!isTauriRuntime()) return DEFAULT_KEYBINDINGS;
  return invoke<KeybindingGroupDto[]>("list_keybindings_cmd");
}

/** Translates the native menu of macOS; the keys are its English texts. */
export async function translateMenu(texts: Record<string, string>): Promise<void> {
  if (isTauriRuntime()) await invoke<void>("translate_menu_cmd", { texts });
}

export async function setKeybindingOverride(
  action: string,
  accel: string | null,
): Promise<KeybindingGroupDto[]> {
  return invoke<KeybindingGroupDto[]>("set_keybinding_override_cmd", { action, accel });
}

export async function resetAllKeybindings(): Promise<KeybindingGroupDto[]> {
  return invoke<KeybindingGroupDto[]>("reset_all_keybindings_cmd");
}

export async function resetMonitoringOverrides(): Promise<number> {
  return invoke<number>("reset_monitoring_overrides_cmd");
}

/** Asks where to save the backup; `null` when the user cancels. */
export async function backupSettingsArchive(title: string): Promise<BackupArchiveResultDto | null> {
  return invoke<BackupArchiveResultDto | null>("backup_settings_archive_cmd", { title });
}

export async function restoreSettingsArchive(
  srcPath: string,
  allowed: ImportedCommands[] = [],
): Promise<RestoreArchiveResultDto> {
  return invoke<RestoreArchiveResultDto>("restore_settings_archive_cmd", { srcPath, allowed });
}

export async function resetAllSettings(): Promise<SettingsDto> {
  return invoke<SettingsDto>("reset_all_settings_cmd");
}

export async function getWorkspacesJson(): Promise<string | null> {
  if (!isTauriRuntime()) return null;
  return invoke<string | null>("get_workspaces_cmd");
}

export async function saveWorkspacesJson(json: string): Promise<void> {
  if (!isTauriRuntime()) return;
  return invoke<void>("save_workspaces_cmd", { json });
}

export async function listTerminalThemes(): Promise<string[]> {
  if (!isTauriRuntime()) return ["Follow System", "Dark", "Light"];
  return invoke<string[]>("list_terminal_themes_cmd");
}

export async function resolveTerminalTheme(
  name: string,
  systemDark: boolean,
): Promise<TerminalThemePaletteDto | null> {
  if (!isTauriRuntime()) return null;
  return invoke<TerminalThemePaletteDto>("resolve_terminal_theme_cmd", { name, systemDark });
}

export async function toggleConnectionFavorite(connectionId: string): Promise<InventorySnapshot> {
  return invoke<InventorySnapshot>("toggle_connection_favorite_cmd", { connectionId });
}

export async function addConnectionsToFavorites(connectionIds: string[]): Promise<InventorySnapshot> {
  return invoke<InventorySnapshot>("add_connections_to_favorites_cmd", { connectionIds });
}

export async function renameConnection(
  connectionId: string,
  newName: string,
  force = false,
): Promise<InventorySnapshot & VaultWarning> {
  return invoke<InventorySnapshot & VaultWarning>("rename_connection_cmd", {
    connectionId,
    newName,
    force,
  });
}

export async function duplicateConnection(connectionId: string, name: string): Promise<InventorySnapshot> {
  return invoke<InventorySnapshot>("duplicate_connection_cmd", { connectionId, name });
}

export async function duplicateConnectionRange(
  connectionId: string,
  nameTemplate: string,
  hostTemplate: string,
  start: number,
  end: number,
): Promise<InventorySnapshot> {
  return invoke<InventorySnapshot>("duplicate_connection_range_cmd", {
    connectionId,
    nameTemplate,
    hostTemplate,
    start,
    end,
  });
}

export async function getConnectionCommandPreview(connectionId: string): Promise<string> {
  return invoke<string>("connection_command_preview_cmd", { connectionId });
}

export async function checkConnectionOnline(connectionId: string): Promise<HostOnlineCheckDto> {
  return invoke<HostOnlineCheckDto>("check_connection_online_cmd", { connectionId });
}

/** Looks at what a connection needs, and tells each thing it finds. */
export async function diagnoseConnection(
  connectionId: string,
  onFinding: (finding: DiagnosisFinding) => void,
): Promise<void> {
  await invoke<void>("diagnose_connection_cmd", { connectionId, onFinding: new Channel<DiagnosisFinding>(onFinding) });
}

/** Starts, stops or restarts the Docker container that a connection opens. */
export async function containerAction(connectionId: string, action: ContainerAction): Promise<void> {
  await invoke("container_action_cmd", { connectionId, action });
}

export async function wakeConnection(connectionId: string): Promise<void> {
  await invoke("wake_connection_cmd", { connectionId });
}

export async function readConnectionSessionLogs(connectionId: string): Promise<SessionLogsDto> {
  return invoke<SessionLogsDto>("read_connection_session_logs_cmd", { connectionId });
}

/** The sign-in that a cloud connection asks for in the last lines of its terminal. */
export async function cloudSignIn(connectionId: string, output: string): Promise<CloudSignIn | null> {
  return invoke<CloudSignIn | null>("cloud_sign_in_cmd", { connectionId, output });
}

export async function spawnBitwardenLogin(
  profileId: string | null,
  cols: number,
  rows: number,
): Promise<SpawnedSession> {
  return invoke<SpawnedSession>("spawn_bitwarden_login_cmd", { profileId, cols, rows });
}

export async function spawnConnectionTool(
  connectionId: string,
  toolKind: ConnectionToolKind,
  arg: string | null,
  cols: number,
  rows: number,
): Promise<SpawnedSession> {
  return invoke<SpawnedSession>("spawn_connection_tool_cmd", {
    connectionId,
    toolKind,
    arg,
    cols,
    rows,
  });
}

export function createEmptyConnectionDetail(
  protocol = "ssh",
  port = 22,
): ConnectionDetailDto {
  return {
    id: null,
    name: "",
    icon: null,
    protocol,
    host: "",
    port,
    network_mode: "inherit",
    offer_as_jump_host: true,
    username: null,
    domain: null,
    password_source: "prompt",
    secret_backend: null,
    secret_backend_off: false,
    tags: [],
    group_id: null,
    description: null,
    environment: null,
    ssh_auth_method: "password",
    ssh_key_path: null,
    ssh_jump_host_id: null,
    ssh_proxy_jump: null,
    ssh_proxy_command: null,
    ssh_identities_only: false,
    ssh_use_control_master: false,
    ssh_keep_alive_interval: 0,
    ssh_keep_alive_count_max: 3,
    ssh_agent_forwarding: false,
    ssh_waypipe: false,
    ssh_x11_forwarding: false,
    ssh_compression: false,
    ssh_verbose: false,
    ssh_mptcp: false,
    ssh_startup_command: null,
    ssh_port_forwards: [],
    rdp_audio: false,
    rdp_shared_folders: [],
    rdp_performance: "quality",
    rdp_clipboard: "both",
    rdp_admin_session: false,
    serial_line: {
      baud_rate: "b115200",
      data_bits: "eight",
      stop_bits: "one",
      parity: "none",
      flow_control: "none",
    },
    spice: {
      tls: false,
      ca_cert: "",
      skip_cert_verify: false,
      host_subject: "",
      proxy: "",
      unix_socket: "",
      usb_redirection: false,
      shared_folder: "",
      compression: "auto",
      through_ssh: false,
    },
    cloud: {
      region: "",
      profile: "",
      resource_group: "",
      bastion_name: "",
      auth: "aad",
      ssh_key: "",
      zone: "",
      project: "",
    },
    winrm_use_ssl: false,
    winrm_ignore_cert: false,
    rdp_ignore_cert: false,
    rdp_disable_nla: false,
    rdp_keyboard_layout: null,
    view_only: false,
    vnc_scaling: true,
    local_variables: [],
    custom_properties: [],
    log_enabled: false,
    log_path_template: "${connection_name}_${date}.log",
    log_timestamp_format: "%Y-%m-%d %H:%M:%S",
    log_max_size_mb: 10,
    log_retention_days: 30,
    log_max_files: 0,
    log_activity: true,
    log_input: false,
    log_output: true,
    log_timestamps: false,
    auto_username_prompt: null,
    auto_password_prompt: null,
    auto_login_timeout_secs: 0,
    expect_rules: [],
    auto_scripts: [],
    command_macros: [],
    pre_connect_command: null,
    post_disconnect_command: null,
    output_filter_command: null,
    output_filter_enabled: true,
    theme_bg: null,
    theme_fg: null,
    theme_cursor: null,
    monitoring_override: "inherit",
    session_recording_enabled: false,
    activity_mode: "inherit",
    retry_enabled: false,
    retry_max_attempts: 3,
    skip_port_check: false,
    port_knock_sequence: null,
    port_knock_delay_ms: 100,
    port_knock_settle_ms: 200,
    wol_mac_address: null,
    wol_broadcast_address: "255.255.255.255",
    wol_port: 9,
    highlight_rules: [],
  };
}

export async function getConnectionDetail(connectionId: string): Promise<ConnectionDetailDto> {
  return invoke<ConnectionDetailDto>("get_connection_detail_cmd", { connectionId });
}

export async function saveConnectionDetail(
  input: ConnectionDetailDto,
  copyOf: string | null = null,
  force = false,
): Promise<SaveConnectionDetailResult> {
  return invoke<SaveConnectionDetailResult>("save_connection_detail_cmd", { input, copyOf, force });
}

/** `knock` goes first, for a server that opens its port only after it. */
export async function testHostPort(
  host: string,
  port: number,
  knock: { sequence: string; delay_ms: number; settle_ms: number } | null = null,
): Promise<HostOnlineCheckDto> {
  return invoke<HostOnlineCheckDto>("test_host_port_cmd", { host, port, knock });
}

const KNOWN_HOST_KEY: SshHostKeyCheckDto = {
  status: "known",
  host: "",
  port: 22,
  is_jump_host: false,
  known_hosts_name: "",
  known_hosts_file: null,
  key_type: null,
  fingerprint: null,
  expected_fingerprint: null,
  detail: null,
};

/** The saved connections that are jump hosts on the way to a connection, the first hop first. */
export async function jumpHostConnectionIds(connectionId: string): Promise<string[]> {
  if (!isTauriRuntime()) return [];
  return invoke<string[]>("jump_host_connection_ids_cmd", { connectionId });
}

/** The first host key on the way to a connection that needs the user, jump hosts included. */
export async function checkConnectionHostKeys(connectionId: string): Promise<SshHostKeyCheckDto> {
  if (!isTauriRuntime()) return KNOWN_HOST_KEY;
  return invoke<SshHostKeyCheckDto>("check_connection_host_keys_cmd", { connectionId });
}

export async function checkQuickConnectHostKey(target: string): Promise<SshHostKeyCheckDto> {
  if (!isTauriRuntime()) return KNOWN_HOST_KEY;
  return invoke<SshHostKeyCheckDto>("check_quick_connect_host_key_cmd", { target });
}

export async function acceptSshHostKey(knownHostsName: string, fingerprint: string): Promise<void> {
  if (!isTauriRuntime()) return;
  return invoke<void>("accept_ssh_host_key_cmd", { knownHostsName, fingerprint });
}

export async function listImportSources(): Promise<ImportSourceDto[]> {
  if (!isTauriRuntime()) return [];
  return invoke<ImportSourceDto[]>("list_import_sources_cmd");
}

export async function pickImportFile(
  title: string,
  extensions: string[],
): Promise<string | null> {
  if (!isTauriRuntime()) return null;
  return invoke<string | null>("pick_import_file_cmd", { title, extensions });
}

export async function exportTextFile(
  title: string,
  defaultName: string,
  content: string,
): Promise<string | null> {
  if (!isTauriRuntime()) return null;
  return invoke<string | null>("export_text_file_cmd", { title, defaultName, content });
}

export async function runImportSource(
  sourceId: string,
  filePath: string | null = null,
  passphrase: string | null = null,
  chosen: ImportKey[] | null = null,
  allowed: ImportedCommands[] = [],
): Promise<ImportAppliedDto> {
  return invoke<ImportAppliedDto>("run_import_source_cmd", { sourceId, filePath, passphrase, chosen, allowed });
}

/** Asks where to save and exports there; `null` when the user cancelled. */
export async function exportConnections(
  title: string,
  request: ExportRequest,
  passphrase: string | null,
): Promise<ExportedDto | null> {
  return invoke<ExportedDto | null>("export_connections_cmd", { title, request, passphrase });
}

export async function checkAppUpdate(includePrereleases: boolean): Promise<UpdateCheckDto> {
  return invoke<UpdateCheckDto>("check_app_update_cmd", { includePrereleases });
}

export async function saveTerminalScreenshot(
  filename: string,
  pngBase64: string,
): Promise<string> {
  return invoke<string>("save_terminal_screenshot_cmd", { filename, pngBase64 });
}

/** Puts a screenshot of this session on the clipboard, by the path it was saved to. */
export async function copyScreenshot(path: string): Promise<void> {
  return invoke<void>("copy_screenshot_cmd", { path });
}

export async function deleteScreenshot(path: string): Promise<void> {
  return invoke<void>("delete_screenshot_cmd", { path });
}

/** How an AI assistant starts Nook's MCP server. */
export async function getMcpCommand(): Promise<McpCommandDto> {
  if (!isTauriRuntime()) return { program: "nook", args: ["mcp"] };
  return invoke<McpCommandDto>("mcp_command_cmd");
}

/** The ready-made automatic replies for a protocol. */
export async function listReplyTemplates(protocol: string): Promise<ReplyTemplateDto[]> {
  if (!isTauriRuntime()) return [];
  return invoke<ReplyTemplateDto[]>("list_reply_templates_cmd", { protocol });
}

export async function pickDirectory(title: string): Promise<string | null> {
  if (!isTauriRuntime()) return null;
  return invoke<string | null>("pick_directory_cmd", { title });
}

/** Sets the colour of the title bar of this window; `null` follows the system. */
export async function setTitleBarTheme(theme: "light" | "dark" | null): Promise<void> {
  if (!isTauriRuntime()) return;
  await getCurrentWindow().setTheme(theme);
}

/** The colour that the system asks of this window. */
export async function systemTheme(): Promise<"light" | "dark" | null> {
  if (!isTauriRuntime()) return null;
  return getCurrentWindow().theme();
}

export async function onSystemThemeChanged(handler: () => void): Promise<void> {
  if (isTauriRuntime()) await getCurrentWindow().onThemeChanged(handler);
}

/** Listens for Quit from the application menu, which must ask before dropping sessions. */
// These two are sent to one window: `listen` would hear those for the others too.
export function onQuitRequested(handler: () => void): Promise<UnlistenFn> {
  return getCurrentWindow().listen("app:quit-requested", handler);
}

/** Actions of the macOS File menu. */
export type MenuAction =
  | "new-connection"
  | "quick-connect"
  | "new-shell"
  | "import"
  | "export"
  | "close-tab";

export function onMenuAction(handler: (action: MenuAction) => void): Promise<UnlistenFn> {
  return getCurrentWindow().listen<MenuAction>("app:menu-action", (event) => handler(event.payload));
}

/** Tells the backend that quit requests can now be answered by the frontend. */
export async function markFrontendReady(): Promise<void> {
  await invoke("frontend_ready_cmd");
}

/** Rejects with the reason when a page cannot be reached or refuses to be embedded. */
export async function probeWebPage(url: string): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke("probe_web_page_cmd", { url });
}

/** What went wrong before the window opened, such as a failed import from RustConn. */
export async function getStartupProblem(): Promise<string | null> {
  if (!isTauriRuntime()) return null;
  return invoke<string | null>("startup_problem_cmd");
}

export async function quitApp(): Promise<void> {
  await invoke("quit_app_cmd");
}
