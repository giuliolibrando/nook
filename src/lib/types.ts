import type { AutomaticCommand } from "./cloudSync.svelte";
export interface GroupDto {
  id: string;
  name: string;
  parent_id: string | null;
  expanded: boolean;
  sort_order: number;
  icon: string | null;
  description: string | null;
  /** Its own environment label. Without one it has that of the group above. */
  environment?: string | null;
  /** Its own terminal colors, not those of the group above. */
  theme?: TerminalColorsDto | null;
  is_dynamic: boolean;
  is_proxmox: boolean;
  is_docker?: boolean;
  /** The private network whose devices a dynamic folder lists. */
  mesh?: MeshNetwork | null;
  /** Whether the devices that are offline there are not shown. */
  hides_offline?: boolean;
  /** Whether the login of a dynamic folder has its password in the vault. */
  uses_vault?: boolean;
  /** What its connections inherit where they have none of their own. */
  login?: GroupLoginDto;
  /** Set for a Kubernetes cluster. */
  cluster?: ClusterSummaryDto | null;
  dynamic_last_error: string | null;
}

export type SshKeyKind = "ed25519" | "rsa4096";

export interface NewSshKeyInput {
  name: string;
  kind: SshKeyKind;
  comment: string;
  load: boolean;
}

export interface NewSshKeyDto {
  path: string;
  public_key: string;
  load_error: string | null;
}

export type ExportFormat =
  | "ansible"
  | "ssh_config"
  | "remmina"
  | "asbru"
  | "native"
  | "royal_ts"
  | "moba_xterm"
  | "csv"
  | "secure_crt"
  | "rdp_file";

/** With neither a group nor connections it is all of them. */
export interface ExportRequest {
  format: ExportFormat;
  group_id: string | null;
  connection_ids: string[] | null;
}

export interface ExportedDto {
  path: string;
  exported: number;
  skipped: number;
  issues: string[];
}

export interface GroupLoginDto {
  username: string | null;
  domain: string | null;
  has_password: boolean;
  ssh_key_path: string | null;
  ssh_jump_host_id: string | null;
}

/** The fields of the group editor, besides the login. */
export interface GroupInput {
  name: string;
  parent_id: string | null;
  description: string | null;
  /** Its own environment label. Without one it has that of the group above. */
  environment?: string | null;
  icon: string | null;
  theme?: TerminalColorsDto | null;
}

/** Terminal colors, written like `#1e1e2e`. */
export interface TerminalColorsDto {
  background: string | null;
  foreground: string | null;
  cursor: string | null;
}

export interface ClusterSummaryDto {
  is_remote: boolean;
  uses_vault: boolean;
  environment: string | null;
  refresh_interval_secs: number | null;
  retry_interval_secs: number | null;
}

/** A Kubernetes cluster in the wizard. */
export interface ClusterDto {
  id: string | null;
  name: string;
  icon: string | null;
  parent_id: string | null;
  /** Whether `kubectl` runs on `host` and not on this computer. */
  remote: boolean;
  host: string;
  port: number;
  username: string | null;
  auth: "key" | "password" | "agent";
  key_path: string | null;
  jump_host_id: string | null;
  kubectl: string | null;
  kubeconfig: string | null;
  context: string | null;
  run_as: string | null;
  /** All of them when empty. */
  namespaces: string[];
  shell: string | null;
  show_finished: boolean;
  environment: string | null;
  timeout_secs: number;
  retry_interval_secs: number | null;
  refresh_interval_secs: number | null;
  /** Logging, automation, variables and the like of the sessions in the pods. */
  session: ConnectionDetailDto;
}

export interface ClusterProbeDto {
  contexts: string[];
  current_context: string | null;
  namespaces: string[];
  error: string | null;
}

export type MeshNetwork = "tailscale" | "netbird";

/** A Proxmox VE, Docker, private network or script folder in its wizard. */
export interface FolderDto {
  id: string | null;
  kind: "proxmox" | "docker" | "mesh" | "script";
  name: string;
  icon: string | null;
  parent_id: string | null;
  description: string | null;
  /** Its own environment label. Without one it has that of the group above. */
  environment?: string | null;
  timeout_secs: number;
  host: string;
  port: number;
  username: string | null;
  auth: "key" | "password" | "agent";
  key_path: string | null;
  jump_host_id: string | null;
  /** Whether a VM without an address of its own is reached through the Proxmox host. */
  ssh_through_host: boolean;
  /** Whether a VM without SSH opens its serial console. */
  serial_fallback: boolean;
  /** Whether a Docker folder lists the containers that are not running. */
  include_stopped: boolean;
  /** The private network, the user for RDP there, and whether offline devices are listed. */
  network: MeshNetwork;
  rdp_username: string | null;
  show_offline: boolean;
  /** Logging, automation and the like for the sessions in the guests; a script has none. */
  session: ConnectionDetailDto | null;
  script: string;
  working_directory: string | null;
}

export interface FolderProbeDto {
  names: string[];
  warnings: string[];
}

export interface SavedFolderDto {
  group_id: string;
  /** Why the password was not stored, although the folder was. */
  password_refused?: string | null;
  inventory: InventorySnapshot;
  vault_warning?: string | null;
}

export interface ContainerDto {
  name: string;
  image: string;
  running: boolean;
  state: string;
}

export interface ConnectionDto {
  id: string;
  name: string;
  host: string;
  port: number;
  username: string | null;
  domain: string | null;
  protocol: string;
  group_id: string | null;
  tags: string[];
  is_pinned: boolean;
  sort_order: number;
  icon: string | null;
  description: string | null;
  /** Its own environment label. Without one it has that of the group above. */
  environment?: string | null;
  is_dynamic: boolean;
  ssh_key_path: string | null;
  ssh_proxy_jump: string | null;
  ssh_startup_command: string | null;
  rdp_ignore_cert: boolean;
  rdp_disable_nla: boolean;
  view_only: boolean;
  vnc_scaling: boolean;
  password_source: string;
  /** Whether its computer can be woken up over the network. */
  can_wake?: boolean;
  /** It opens a Docker container of its host. */
  docker_container?: string | null;
}

export interface SaveConnectionInput {
  id: string | null;
  name: string;
  host: string;
  port: number;
  username: string | null;
  domain: string | null;
  protocol: string;
  group_id: string | null;
  tags: string[];
  description: string | null;
  ssh_key_path: string | null;
  ssh_proxy_jump: string | null;
  ssh_startup_command: string | null;
  rdp_ignore_cert: boolean;
  rdp_disable_nla: boolean;
  view_only: boolean;
  vnc_scaling: boolean;
  password_source?: string | null;
}

export interface InventorySnapshot {
  config_dir: string;
  platform: "macos" | "linux" | "windows" | string;
  groups: GroupDto[];
  connections: ConnectionDto[];
  warnings: string[];
}

export interface SnippetDto {
  id: string;
  name: string;
  description: string | null;
  command: string;
  category: string | null;
  tags: string[];
  confirm_before_run: boolean;
}

export interface SaveSnippetInput {
  id: string | null;
  name: string;
  description: string | null;
  command: string;
  category: string | null;
  tags: string[];
  confirm_before_run: boolean;
}

export interface ScriptDto {
  id: string;
  kind: "bash" | "python" | "ansible" | "script" | string;
  content: string;
  path: string;
}

export interface SaveScriptInput {
  id: string;
  content: string;
  /** The script is new: one that has this name already is not replaced. */
  create?: boolean;
}

export interface HistoryDto {
  id: string;
  connection_id: string;
  connection_name: string;
  host: string;
  port: number;
  protocol: string;
  username: string | null;
  started_at: string;
  successful: boolean;
  is_quick_connect: boolean;
  /** Missing while the session is open. */
  ended_at: string | null;
  exit_code: number | null;
  error_message: string | null;
}

export interface HighlightRuleDto {
  id: string;
  name: string;
  pattern: string;
  foreground_color: string | null;
  background_color: string | null;
  enabled: boolean;
}

/** The rules an administrator set, which the user cannot change. */
export interface PolicyDto {
  /** The fields of the settings that a rule decides. */
  managed: string[];
  update_check: boolean;
  recording: boolean;
  saving_passwords: boolean;
  ignoring_certificates: boolean;
  /** The vaults that may get passwords, or `null` for all. */
  vaults: string[] | null;
}

export interface EnvironmentEntry {
  /** As a connection stores it. */
  name: string;
  /** What the user chose, or else what Nook has for it. */
  short?: string | null;
  color?: string | null;
  /** Nook asks before risky actions there, and it cannot be deleted. */
  protected?: boolean;
}

export interface SettingsDto {
  config_dir: string;
  policy: PolicyDto;

  // 1. Appearance
  ui_color_scheme: "system" | "light" | "dark" | "light_dark" | string;
  ui_accent_color: string;
  ui_screenshot_directory: string;
  /** Show a screenshot after it is taken, to copy or delete it. */
  ui_screenshot_preview: boolean;
  ui_workspace_show_monitoring_bar: boolean;
  ui_workspace_hide_sidebar_on_open: boolean;
  /** Whether terminals can be shared at all. The next two count only then. */
  sharing_enabled: boolean;
  /** Whether terminals can be shared with people, who watch in their browser. */
  person_sharing_enabled: boolean;
  /** Whether terminals can be shared with AI assistants over MCP. */
  ai_sharing_enabled: boolean;
  /** Whether assistants reach every terminal and saved connection. It turns the two above on. */
  ai_all_connections: boolean;
  ui_language: string;
  ui_renderer: "auto" | "gpu" | "software" | string;
  ui_sidebar_width: number;
  ui_sidebar_drag_resize: boolean;
  ui_sidebar_row_margin: number;
  ui_sidebar_font_size: "small" | "medium" | "large" | string;
  ui_environment_labels: "full" | "short" | "letter" | "bar" | "hidden";
  /** The environments to choose from, in the order of the user. At least one is protected. */
  ui_environments: EnvironmentEntry[];
  ui_compact_ui: boolean;
  ui_compact_auto: boolean;
  ui_reveal_session_toolbar_on_hover: boolean;
  ui_session_toolbar_position: string;

  // 2. Window & Tabs
  ui_remember_window_geometry: boolean;
  ui_window_title_shows_connection: boolean;
  ui_window_title_shows_path: boolean;
  ui_tab_title_format: string;
  ui_show_directional_tab_close: boolean;
  ui_confirm_close_connected_tab: boolean;
  ui_show_split_pane_labels: boolean;
  ui_hide_split_pane_hover_controls: boolean;
  ui_double_click_opens_new_session: boolean;
  ui_auto_hide_sidebar_on_connect: boolean;
  ui_startup_action: string;
  ui_show_welcome_on_startup: boolean;
  ui_session_restore_enabled: boolean;
  ui_session_restore_prompt: boolean;
  ui_enable_tray_icon: boolean;
  ui_minimize_to_tray: boolean;
  ui_open_tunnelled_browser_in_embedded: boolean;
  ui_tunnel_browser_start_url: string;

  // 3. Shortcuts (Passthrough)
  ui_terminal_passthrough_ctrl: boolean;
  ui_keyboard_passthrough: boolean;
  ui_remote_desktop_auto_capture_shortcuts: boolean;

  // 4. Terminal
  terminal_font_family: string;
  terminal_font_size: number;
  terminal_color_theme: string;
  terminal_scrollback_lines: number;
  terminal_cursor_shape: string;
  terminal_cursor_blink: string;
  terminal_keep_history_on_reconnect: boolean;
  terminal_scroll_on_output: boolean;
  terminal_scroll_on_keystroke: boolean;
  terminal_show_scrollbar: boolean;

  // 5. Behavior
  terminal_copy_on_select: boolean;
  terminal_right_click_pastes: boolean;
  terminal_right_click_menu_when_captured: boolean;
  terminal_disable_app_mouse_capture: boolean;
  terminal_wheel_pages_on_alt_screen: boolean;
  terminal_allow_osc52_clipboard: boolean;
  terminal_confirm_multiline_paste: boolean;
  terminal_allow_hyperlinks: boolean;
  terminal_mouse_autohide: boolean;
  terminal_audible_bell: boolean;
  terminal_sftp_use_mc: boolean;
  terminal_close_on_clean_exit: boolean;
  terminal_option_is_meta: boolean;

  // 6. Local Shell & Logs
  terminal_local_shell_command: string;
  logging_enabled: boolean;
  logging_directory: string;
  logging_retention_days: number;
  logging_log_activity: boolean;
  logging_log_input: boolean;
  logging_log_output: boolean;
  terminal_log_timestamps: boolean;
  highlight_builtin_enabled: boolean;
  highlight_rules: HighlightRuleDto[];

  // 7. Clients & Tools
  connection_use_openh264: boolean;

  // 8. Network & Proxy
  network_jump_host_id: string | null;
  network_proxy_jump: string | null;
  pre_connect_port_check: boolean;
  port_check_timeout_secs: number;

  // 9. Secrets & SSH Agent
  ssh_agent_socket: string | null;

  // 10. Monitoring & Activity Monitor
  monitoring_enabled: boolean;
  monitoring_interval_secs: number;
  monitoring_show_cpu: boolean;
  monitoring_show_memory: boolean;
  monitoring_show_disk: boolean;
  monitoring_show_network: boolean;
  monitoring_show_load: boolean;
  monitoring_show_system_info: boolean;
  activity_default_mode: string;
  activity_quiet_period_secs: number;
  activity_silence_timeout_secs: number;
}

export interface DetectedToolDto {
  id: string;
  label: string;
  installed: boolean;
  path: string | null;
  version: string | null;
  source: string;
  install_hint: string | null;
  install_commands: string[];
  install_page: string | null;
}

export interface ClientsToolsDto {
  core_clients: DetectedToolDto[];
  container_clients: DetectedToolDto[];
  openh264_available: boolean;
}

export interface AgentKeyDto {
  fingerprint: string;
  bits: number;
  key_type: string;
  comment: string;
}

export interface AvailableKeyFileDto {
  name: string;
  path: string;
}

export interface SshAgentInfoDto {
  running: boolean;
  socket_path: string | null;
  loaded_keys: AgentKeyDto[];
  available_keys: AvailableKeyFileDto[];
  error: string | null;
}

export interface KeybindingItemDto {
  action: string;
  label: string;
  default_accel: string;
  current_accel: string;
  is_overridden: boolean;
}

export interface KeybindingGroupDto {
  id: string;
  label: string;
  subtitle: string;
  items: KeybindingItemDto[];
}

export interface BackupArchiveResultDto {
  path: string;
  files_count: number;
}

export interface RestoreArchiveResultDto {
  files_count: number;
  /** The archive with the files as they were before, unless there were none. */
  previous_path: string | null;
  /** Commands that the user has to allow first; nothing was restored if there are some. */
  waiting: ImportedCommands[];
}

export interface HostOnlineCheckDto {
  online: boolean;
  latency_ms: number;
  host: string;
  port: number;
  message: string;
}

export interface SessionLogFileDto {
  filename: string;
  path: string;
  size_bytes: number;
  tail: string;
}

export interface SessionLogsDto {
  logging_enabled: boolean;
  log_dir: string;
  files: SessionLogFileDto[];
}

export interface LocalVarDto {
  name: string;
  value: string;
  is_secret: boolean;
  description: string | null;
}

export interface CustomPropDto {
  name: string;
  value: string;
  property_type: "text" | "url" | "protected" | string;
}

export interface ExpectRuleDto {
  id: string;
  pattern: string;
  response: string;
  priority: number;
  enabled: boolean;
  /** Answers only the first time in a session. */
  one_shot: boolean;
}

export interface McpCommandDto {
  program: string;
  args: string[];
}

export interface ReplyTemplateDto {
  id: string;
  rules: ExpectRuleDto[];
}

export interface PortForwardDto {
  direction: "local" | "remote" | "dynamic";
  local_port: number;
  remote_host: string;
  remote_port: number;
}

export interface SpiceOptionsDto {
  tls: boolean;
  ca_cert: string;
  skip_cert_verify: boolean;
  /** Subject the certificate must have, instead of the host name. */
  host_subject: string;
  proxy: string;
  unix_socket: string;
  usb_redirection: boolean;
  shared_folder: string;
  compression: "auto" | "off" | "glz" | "lz" | "quic";
  /** Set by an import; the form can only turn it off. */
  through_ssh: boolean;
}

export interface SerialLineDto {
  /** `b` and the speed, such as `b9600`. */
  baud_rate: string;
  data_bits: "five" | "six" | "seven" | "eight";
  stop_bits: "one" | "two";
  parity: "none" | "odd" | "even";
  flow_control: "none" | "hardware" | "software";
}

export interface SharedFolderDto {
  path: string;
  /** The name of the drive in the session. */
  name: string;
}

export interface CommandMacroDto {
  name: string;
  command: string;
  keybind: string | null;
  send_newline: boolean;
}

/** SSH options that several connections get at once. */
export type SshFlags = Partial<
  Pick<ConnectionDetailDto, "ssh_agent_forwarding" | "ssh_x11_forwarding" | "ssh_compression">
>;

/** The same change for several connections; `null` leaves a field as it is. */
export interface ConnectionChange {
  username: string | null;
  port: number | null;
  addTags: string[];
  removeTags: string[];
  /** For the SSH and SFTP connections among them. */
  ssh?: SshFlags;
}

export interface ConnectionDetailDto {
  id: string | null;
  name: string;
  icon: string | null;
  protocol: string;
  host: string;
  port: number;
  network_mode: "inherit" | "direct" | string;
  offer_as_jump_host: boolean;
  username: string | null;
  domain: string | null;
  password_source: string;
  secret_backend: string | null;
  secret_backend_off: boolean;
  tags: string[];
  group_id: string | null;
  description: string | null;
  /** Its own environment label. Without one it has that of the group above. */
  environment?: string | null;
  ssh_auth_method: string;
  ssh_key_path: string | null;
  ssh_jump_host_id: string | null;
  ssh_proxy_jump: string | null;
  ssh_proxy_command: string | null;
  ssh_identities_only: boolean;
  ssh_use_control_master: boolean;
  ssh_keep_alive_interval: number;
  ssh_keep_alive_count_max: number;
  ssh_agent_forwarding: boolean;
  ssh_waypipe: boolean;
  ssh_x11_forwarding: boolean;
  ssh_compression: boolean;
  ssh_verbose: boolean;
  ssh_mptcp: boolean;
  ssh_startup_command: string | null;
  ssh_port_forwards: PortForwardDto[];
  rdp_audio: boolean;
  rdp_shared_folders: SharedFolderDto[];
  rdp_performance: "quality" | "balanced" | "speed";
  rdp_clipboard: "off" | "remote_to_local" | "local_to_remote" | "both";
  /** Asks for the console session, as `mstsc /admin` does. */
  rdp_admin_session: boolean;
  serial_line: SerialLineDto;
  spice: SpiceOptionsDto;
  cloud: CloudDto;
  winrm_use_ssl: boolean;
  winrm_ignore_cert: boolean;
  rdp_ignore_cert: boolean;
  rdp_disable_nla: boolean;
  /** Windows keyboard layout id; `null` means US English. */
  rdp_keyboard_layout: number | null;
  view_only: boolean;
  vnc_scaling: boolean;
  local_variables: LocalVarDto[];
  custom_properties: CustomPropDto[];
  log_enabled: boolean;
  log_path_template: string;
  log_timestamp_format: string;
  log_max_size_mb: number;
  log_retention_days: number;
  log_max_files: number;
  log_activity: boolean;
  log_input: boolean;
  log_output: boolean;
  log_timestamps: boolean;
  auto_username_prompt: string | null;
  auto_password_prompt: string | null;
  auto_login_timeout_secs: number;
  expect_rules: ExpectRuleDto[];
  auto_scripts: string[];
  command_macros: CommandMacroDto[];
  pre_connect_command: string | null;
  post_disconnect_command: string | null;
  output_filter_command: string | null;
  output_filter_enabled: boolean;
  theme_bg: string | null;
  theme_fg: string | null;
  theme_cursor: string | null;
  monitoring_override: "inherit" | "enabled" | "disabled" | string;
  session_recording_enabled: boolean;
  activity_mode: "inherit" | "off" | "activity" | "silence" | "command" | string;
  retry_enabled: boolean;
  retry_max_attempts: number;
  skip_port_check: boolean;
  port_knock_sequence: string | null;
  port_knock_delay_ms: number;
  port_knock_settle_ms: number;
  wol_mac_address: string | null;
  wol_broadcast_address: string;
  wol_port: number;
  highlight_rules: HighlightRuleDto[];
}

/** What an edit could not do with the stored passwords it affects. */
export interface VaultWarning {
  vault_warning?: string | null;
}

export interface SaveConnectionDetailResult extends VaultWarning {
  connection_id: string;
  inventory: InventorySnapshot;
}

export interface ImportCandidateDto {
  name: string;
  host: string;
  port: number;
  username: string | null;
  already_exists: boolean;
}

export interface ImportPreviewDto {
  source: string;
  candidates: ImportCandidateDto[];
  skipped_count: number;
}

export interface ImportAppliedDto {
  imported_count: number;
  /** Saved connections that got the settings of the source. */
  updated_count?: number;
  skipped_duplicates: number;
  /** Passwords found in the source. They are not stored: those connections ask for theirs. */
  passwords_not_imported: number;
  skipped_entries: number;
  warning_count: number;
  error_count: number;
  /** One line for each thing that was left out or needs attention. */
  issues: string[];
  /** What runs commands by itself. Unless empty, nothing was imported: the user has to allow them. */
  waiting: ImportedCommands[];
  /** What the source has, when only that was asked for. Then nothing was imported. */
  preview?: SourcePreviewDto | null;
  inventory: InventorySnapshot;
}

/** Tells a connection of a source from the others, each time the source is read. */
export interface ImportKey {
  name: string;
  host: string;
  port: number;
  protocol: string;
  /** The folders it is in, from the top. */
  folder: string;
  /** How many like it come before it in the source. */
  nth: number;
}

/** Two values that look the same differ in what is not shown. */
export interface PlannedChange {
  field: string;
  before: string | null;
  after: string | null;
}

export interface PlannedConnection {
  /** Why an update leaves the saved one as it is. */
  kept?: string | null;
  key: ImportKey;
  username: string | null;
  /** The jump host it goes through. */
  via: string | null;
  /** The name under which it is already here. */
  existing: string | null;
  /** What an update of that one changes. Without any it cannot be updated. */
  changes?: PlannedChange[];
  /** Why it cannot be imported. */
  refused: string | null;
}

/** One thing that the diagnosis of a connection looked at. `code` says what was found. */
export interface DiagnosisFinding {
  status: "ok" | "note" | "failed";
  code: string;
  subject: string;
  value: string;
  output: string;
}

export interface SourcePreviewDto {
  connections: PlannedConnection[];
  /** The folders of the source that are not here yet. */
  new_folders: number;
  /** What cannot be read in the source, or is not imported from it. */
  issues: string[];
}

/** A connection or a folder of an import, with the commands that it runs by itself. */
export interface ImportedCommands {
  name: string;
  commands: AutomaticCommand[];
}

export interface ImportSourceDto {
  id: string;
  name: string;
  description: string;
  icon: string;
  available: boolean;
  requires_file: boolean;
  extensions: string[];
}

export interface SpawnedSession {
  session_id: string;
  title: string;
  command_preview: string;
  /** The login is not over yet; `pty:ready` follows. */
  connecting?: boolean;
  warning?: string | null;
  /** The connection has its sessions recorded. */
  recording?: boolean;
}

/** Someone who watches a shared session in their browser, or waits to be let in. */
export interface SessionViewer {
  id: number;
  /** As they call themselves. */
  name: string;
  address: string;
  allowed: boolean;
  can_type: boolean;
}

/** What the user lets a viewer do. */
export type ViewerAccess = "none" | "watch" | "type";

/** A session shared with other people. */
export interface SessionShare {
  session_id: string;
  title: string;
  url: string;
  /** Of the certificate, when the link is encrypted. */
  fingerprint: string | null;
  viewers: SessionViewer[];
  ended: boolean;
}

export interface ShareAddress {
  address: string;
  interface: string;
}

/** A recorded session, in a file of its own. */
export interface RecordingDto {
  id: string;
  title: string;
  /** In seconds since 1970. */
  started_at: number;
  size_bytes: number;
}

/** What can be done to a Docker container from its menu. */
export type ContainerAction = "start" | "stop" | "restart";

export type ConnectionToolKind =
  | "edit_remote_file"
  | "setup_key_auth"
  | "browser_tunnel"
  | "run_local_script"
  | "cloud_sign_in"
  | "docker_logs";

/** A machine behind AWS Session Manager, Azure Bastion or Google Cloud IAP. */
export interface CloudDto {
  region: string;
  profile: string;
  resource_group: string;
  bastion_name: string;
  auth: "aad" | "password" | "ssh_key";
  ssh_key: string;
  zone: string;
  project: string;
}

/** How to sign in again to a cloud. */
export interface CloudSignIn {
  provider: string;
  command: string;
}

/** What a terminal tab runs, so that Reconnect and Duplicate start the same thing again. */
export type SessionLaunch =
  | { kind: "local" }
  /** The sign-in of the Bitwarden CLI, for the default vault or a profile. */
  | { kind: "bitwarden_login"; profileId: string | null }
  /** `asSsh`: a shell on the server of an SFTP connection. */
  /** `container`: the one to enter, in a pod of a cluster. `logs`: to show its log instead. */
  | { kind: "connection"; connectionId: string; asSsh?: boolean; container?: string; logs?: boolean }
  | { kind: "quick"; target: string; protocol: string; usesPassword: boolean }
  | { kind: "tool"; connectionId: string; toolKind: ConnectionToolKind; arg: string | null };

export interface PtyDataEvent {
  session_id: string;
  data_b64: string;
  /** The place of this output in the session. */
  seq: number;
}

export interface PtyExitEvent {
  session_id: string;
  exit_code: number | null;
}

export type ShareMode = "none" | "read_only" | "read_write";

export interface McpApprovalRequestEvent {
  request_id: string;
  kind: "send" | "open" | "run" | string;
  title: string;
  detail: string;
  allow_all_supported: boolean;
  /** The terminal the request is about, if it is about one. */
  session_id?: string | null;
  /** The name of the protected system it is about, when that is not a terminal yet. */
  production?: string | null;
}

export type TabKind =
  | "welcome"
  | "terminal"
  | "desktop"
  | "sftp"
  | "web"
  | "settings"
  | "workspaces_home"
  | "workspace";

export type WorkspaceLayout =
  | "dual_horizontal"
  | "triple_horizontal"
  | "grid_2x2"
  | "split_stack"
  | "custom";

export type CustomLayoutNode =
  | { type: "pane"; id: string }
  | {
      type: "split";
      id: string;
      direction: "horizontal" | "vertical";
      ratio: number;
      first: CustomLayoutNode;
      second: CustomLayoutNode;
    };

export interface WorkspaceDto {
  id: string;
  name: string;
  layout: WorkspaceLayout;
  customLayout?: CustomLayoutNode;
  connectionIds: string[];
  favorite: boolean;
}

export interface WorkspacePaneItem {
  paneId: string;
  connectionId: string;
  tab: AppTab;
}
export type SessionStatus = "connecting" | "connected" | "exited";
export type SplitMode = "none" | "right" | "down";

export interface FileEntryDto {
  name: string;
  path: string;
  is_dir: boolean;
  is_symlink: boolean;
  /** A link on the server that leads to a folder, which its listing does not say. */
  links_to_folder?: boolean;
  size: number;
  modified: string;
  modified_ts?: number;
  permissions: string;
  owner?: string;
  group?: string;
}

export interface DirListingDto {
  path: string;
  parent: string | null;
  entries: FileEntryDto[];
  /** The server does not tell what is inside, though files may be left there. */
  unreadable?: boolean;
}

/** An open SFTP browser, which has one connection of its own. */
export interface SftpBrowserRef {
  browserId: string;
  connectionId: string;
}

export type SftpDirection = "upload" | "download";

export interface SftpItem {
  path: string;
  is_dir: boolean;
  size: number;
}

export interface SftpTransferProgressDto {
  files_done: number;
  files_total: number;
  bytes_done: number;
  bytes_total: number;
  current: string;
  rate: string;
}

export interface SftpTransferResultDto {
  files_done: number;
  files_total: number;
  skipped: number;
  cancelled: boolean;
  /** What is already at the destination. Unless empty, nothing was copied. */
  conflicts: string[];
}

export interface WebTabConfig {
  url: string;
  connectionId: string | null;
}

export type MonitoringEventDto =
  | {
      type: "update";
      cpu_percent: number;
      mem_used_kib: number;
      mem_total_kib: number;
      mem_percent: number;
      disk_used_kib: number;
      disk_total_kib: number;
      disk_percent: number;
      disk_mount: string;
      net_rx_bps: number;
      net_tx_bps: number;
      load_1: number;
      load_5: number;
      load_15: number;
      has_load: boolean;
      os_type: string;
    }
  | {
      type: "system_info";
      hostname: string;
      distro: string;
      kernel: string;
      uptime_secs: number;
      cpu_cores: number;
      arch: string;
    }
  | { type: "error"; message: string }
  | { type: "stopped" };

export interface DynamicRefreshSummaryDto {
  group_name: string;
  discovered_count: number;
  removed_count: number;
  duration_ms: number;
  warnings: string[];
  /** Which connections lead to a device that is online now, where the source says it; `null` is not known. */
  online?: Record<string, boolean | null>;
  inventory: InventorySnapshot;
}

/** The protocols that show a desktop. SPICE does so in a program of its own. */
export type DesktopProtocol = "rdp" | "vnc" | "spice";

export interface DesktopStartInput {
  connection_id: string | null;
  protocol: DesktopProtocol;
  host: string;
  port: number;
  username: string | null;
  password: string | null;
  domain: string | null;
  width: number;
  height: number;
  ignore_certificate: boolean;
  /** The certificate that the user has accepted, by its fingerprint. */
  accepted_fingerprint?: string | null;
  nla_enabled: boolean;
  view_only: boolean;
  use_vault_credentials?: boolean;
  save_password_to_vault?: boolean;
}

export interface SpiceStartInput {
  connection_id: string | null;
  host: string;
  port: number;
  password: string | null;
  use_vault_credentials: boolean;
  save_password_to_vault: boolean;
}

/** The viewer is closed; `error` says why when it was not the user. */
export interface SpiceEvent {
  type: "ended";
  error: string | null;
}

export interface DetectedManagerDto {
  id: string;
  name: string;
  version: string | null;
  installed: boolean;
  running: boolean;
  status_message: string | null;
}

export interface SecretBackendProfileDto {
  id: string;
  name: string;
  backend_type: string;
  backend_label: string;
  kdbx_path?: string | null;
  bitwarden_server_url?: string | null;
  pass_store_dir?: string | null;
  portable_file_path?: string | null;
  unlocked?: boolean;
}

export interface SaveVaultProfileInput {
  id: string | null;
  name: string;
  backend_type: string;
  kdbx_path: string | null;
  bitwarden_server_url: string | null;
  pass_store_dir: string | null;
  portable_file_path?: string | null;
}

export interface VaultStatusDto {
  preferred_backend: string;
  preferred_backend_label: string;
  enable_fallback: boolean;
  kdbx_enabled: boolean;
  kdbx_path: string | null;
  kdbx_unlocked: boolean;
  bitwarden_unlocked: boolean;
  bitwarden_server_url: string | null;
  onepassword_unlocked: boolean;
  passbolt_unlocked: boolean;
  portable_unlocked: boolean;
  pass_store_dir: string | null;
  available_backends: string[];
  detected_managers: DetectedManagerDto[];
  backend_profiles: SecretBackendProfileDto[];
}

export interface SaveVaultSettingsInput {
  preferred_backend: string;
  enable_fallback: boolean;
  kdbx_enabled: boolean;
  kdbx_path: string | null;
  bitwarden_server_url: string | null;
  pass_store_dir: string | null;
}

export interface ConnectionSecretInfoDto {
  has_password: boolean;
  username: string | null;
  domain: string | null;
  password_source: string;
  backend_id: string;
  backend_label: string;
  profile_id?: string | null;
  needs_unlock: boolean;
  account_hint?: string | null;
  keyring_label?: string;
}

export interface RevealedSecretDto {
  needs_unlock: boolean;
  found: boolean;
  password: string | null;
  backend_id: string;
  backend_label: string;
  account_hint?: string | null;
}

export interface CopyPasswordResultDto {
  copied: boolean;
  needs_unlock: boolean;
  message: string;
}

export interface TerminalThemePaletteDto {
  name: string;
  background: string;
  foreground: string;
  cursor: string;
  black: string;
  red: string;
  green: string;
  yellow: string;
  blue: string;
  magenta: string;
  cyan: string;
  white: string;
  brightBlack: string;
  brightRed: string;
  brightGreen: string;
  brightYellow: string;
  brightBlue: string;
  brightMagenta: string;
  brightCyan: string;
  brightWhite: string;
}

export interface StartedDesktopSession {
  session_id: string;
  title: string;
  protocol: "rdp" | "vnc" | string;
  target_preview: string;
  /** Why the typed password was not saved, when that was asked for. */
  vault_warning?: string | null;
}

export type DesktopEvent =
  | { type: "connected"; width: number; height: number; protocol: string }
  | { type: "resolution_changed"; width: number; height: number }
  | { type: "clipboard_text"; text: string }
  | { type: "rtt"; rtt_ms: number }
  | { type: "display_control_ready" }
  | { type: "display_control_unavailable"; width: number; height: number; layout_ignored: boolean }
  | {
      type: "certificate_changed";
      host: string;
      port: number;
      new_fingerprint: string;
      /** `null` when no certificate of this server was accepted before. */
      old_fingerprint: string | null;
    }
  | { type: "error"; message: string }
  | { type: "disconnected"; reason: string | null }
  | { type: "audio_volume"; left: number; right: number }
  | { type: "shared_folder_rejected"; name: string }
  /** Files were copied on the remote computer; none when something else was. */
  | { type: "remote_files"; count: number; bytes: number };

export interface DesktopTabConfig {
  connectionId: string | null;
  protocol: DesktopProtocol;
  host: string;
  port: number;
  username: string | null;
  domain: string | null;
  ignoreCertificate: boolean;
  nlaEnabled: boolean;
  viewOnly: boolean;
  scaleToFit: boolean;
}

export interface TabVisualGroup {
  name: string;
  color: string;
}

export interface AppTab {
  id: string;
  kind: TabKind;
  title: string;
  /** The user chose the title. */
  renamed?: boolean;
  connectionId?: string;
  sessionId?: string;
  protocol?: string;
  commandPreview?: string;
  status: SessionStatus;
  /** Why the last attempt to connect failed. */
  error?: string;
  startedAt?: string;
  launch?: SessionLaunch;
  desktopConfig?: DesktopTabConfig;
  webConfig?: WebTabConfig;
  pinned?: boolean;
  tabGroup?: TabVisualGroup;
  broadcast?: boolean;
  activityMonitorMode?: "off" | "activity" | "silence";
  /** The activity monitor noticed something while the tab was not in view. */
  activityAlert?: boolean;
  /** How the assistant may use the session. A workspace has none of its own: its terminals do. */
  shareMode?: ShareMode;
  /** It is shared with assistants only because every terminal is. */
  shareAuto?: boolean;
  recording?: boolean;
  workspaceId?: string;
  workspaceLayout?: WorkspaceLayout;
  workspaceCustomLayout?: CustomLayoutNode;
  workspacePanes?: WorkspacePaneItem[];
  activePaneId?: string;
}

export type RailSection =
  | "connections"
  | "workspaces"
  | "quick-connect"
  | "snippets"
  | "local-shell"
  | "activities"
  | "settings"
  | "help";

export interface SshHostKeyCheckDto {
  /** `unverified`: the key cannot be read without the user, so `ssh` asks in the terminal. */
  status: "known" | "unknown" | "changed" | "revoked" | "unreachable" | "unverified";
  host: string;
  port: number;
  is_jump_host: boolean;
  known_hosts_name: string;
  known_hosts_file: string | null;
  key_type: string | null;
  fingerprint: string | null;
  expected_fingerprint: string | null;
  detail: string | null;
}

export type SortMode = "order" | "name-asc" | "name-desc";
export type ProtocolFilter = "all" | "ssh" | DesktopProtocol | "other";

export interface GroupTreeNode {
  group: GroupDto;
  children: GroupTreeNode[];
  connections: ConnectionDto[];
}

export interface UpdateCheckDto {
  current_version: string;
  latest_version: string;
  update_available: boolean;
  release_url: string;
  release_name: string | null;
  current_notes: string | null;
}

/** The unsaved text of the snippet and script editors of the sidebar. */
export interface LibraryDraft {
  names: string[];
  tab: "snippets" | "scripts";
  script: {
    id: string | null;
    type: "bash" | "python" | "ansible";
    name: string;
    category: string;
    content: string;
    saved: string;
  } | null;
  snippet: {
    id: string | null;
    name: string;
    category: string;
    command: string;
    description: string;
    tags: string;
    confirmBeforeRun: boolean;
    saved: string;
  } | null;
}

/** The draft of the script editor of the sidebar, for the large editor. */
export interface ExpandedScript {
  name: string;
  content: string;
  readonly isNew: boolean;
  readonly busy: boolean;
  readonly placeholder: string;
  readonly namePlaceholder: string;
  save: () => void;
  cancel: () => void;
}
