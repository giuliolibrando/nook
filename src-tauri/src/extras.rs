//! Snippets, Connection History, Settings, and SSH Config Import backed by `rustconn-core`.

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use chrono::Utc;
use rustconn_core::activity_monitor::MonitorMode;
use rustconn_core::config::{
    AppSettings, ColorScheme, ConfigManager, EnvironmentLabels, RendererPreference,
    SIDEBAR_ROW_MARGIN_MAX, SIDEBAR_ROW_MARGIN_MIN, SessionToolbarHandlePosition, SidebarFontSize,
    StartupAction, TabTitleFormat, clamp_sidebar_width,
};
use rustconn_core::import::{ImportSource, SshConfigImporter};
use rustconn_core::models::{HighlightRule, Snippet};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::cloud_sync::AutomaticCommand;
use crate::config_write::config_write_lock;
use crate::inventory::InventorySnapshot;

/// Serializable snippet DTO for the Snippets & Scripts sidebar panel.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct SnippetDto {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) description: Option<String>,
    pub(crate) command: String,
    pub(crate) category: Option<String>,
    pub(crate) tags: Vec<String>,
    pub(crate) confirm_before_run: bool,
}

/// Payload to create or update a snippet.
#[derive(Debug, Clone, Deserialize)]
pub(crate) struct SaveSnippetInput {
    pub(crate) id: Option<String>,
    pub(crate) name: String,
    pub(crate) description: Option<String>,
    pub(crate) command: String,
    pub(crate) category: Option<String>,
    pub(crate) tags: Vec<String>,
    pub(crate) confirm_before_run: bool,
}

/// Connection history entry DTO for the Activities panel.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct HistoryDto {
    pub(crate) id: String,
    pub(crate) connection_id: String,
    pub(crate) connection_name: String,
    pub(crate) host: String,
    pub(crate) port: u16,
    pub(crate) protocol: String,
    pub(crate) username: Option<String>,
    pub(crate) started_at: String,
    pub(crate) successful: bool,
    pub(crate) is_quick_connect: bool,
    pub(crate) ended_at: Option<String>,
    pub(crate) exit_code: Option<u32>,
    pub(crate) error_message: Option<String>,
}

/// Serializable highlight rule DTO for Local Shell & Logs settings.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct HighlightRuleDto {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) pattern: String,
    pub(crate) foreground_color: Option<String>,
    pub(crate) background_color: Option<String>,
    pub(crate) enabled: bool,
}

/// Complete subset of RustConn `AppSettings` exposed across Nook's 12 Settings sections.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "SettingsDto mirrors RustConn AppSettings 1:1 across 12 Settings sections"
)]
pub(crate) struct SettingsDto {
    /// The rules of an administrator, already put over the other fields.
    #[serde(default)]
    pub(crate) policy: crate::policy::PolicyDto,
    pub(crate) config_dir: String,

    // 1. Appearance
    #[serde(default = "default_color_scheme")]
    pub(crate) ui_color_scheme: String,
    #[serde(default = "default_accent_color")]
    pub(crate) ui_accent_color: String,
    #[serde(default)]
    pub(crate) ui_screenshot_directory: String,
    #[serde(default)]
    pub(crate) ui_screenshot_preview: bool,
    #[serde(default)]
    pub(crate) ui_workspace_show_monitoring_bar: bool,
    #[serde(default)]
    pub(crate) ui_workspace_hide_sidebar_on_open: bool,
    #[serde(default = "default_true")]
    pub(crate) sharing_enabled: bool,
    #[serde(default = "default_true")]
    pub(crate) person_sharing_enabled: bool,
    #[serde(default = "default_true")]
    pub(crate) ai_sharing_enabled: bool,
    /// Saving the settings does not change it, or a window with old ones would turn it on without
    /// the warning: see [`set_ai_all_connections`].
    #[serde(default)]
    pub(crate) ai_all_connections: bool,
    #[serde(default = "default_language")]
    pub(crate) ui_language: String,
    #[serde(default = "default_renderer")]
    pub(crate) ui_renderer: String,
    #[serde(default = "default_sidebar_width")]
    pub(crate) ui_sidebar_width: i32,
    #[serde(default = "default_true")]
    pub(crate) ui_sidebar_drag_resize: bool,
    #[serde(default = "default_sidebar_row_margin")]
    pub(crate) ui_sidebar_row_margin: u32,
    #[serde(default = "default_sidebar_font_size")]
    pub(crate) ui_sidebar_font_size: String,
    #[serde(default)]
    pub(crate) ui_environment_labels: EnvironmentLabels,
    #[serde(default)]
    pub(crate) ui_environment_colors: BTreeMap<String, String>,
    #[serde(default)]
    pub(crate) ui_compact_ui: bool,
    #[serde(default)]
    pub(crate) ui_compact_auto: bool,
    #[serde(default = "default_true")]
    pub(crate) ui_reveal_session_toolbar_on_hover: bool,
    #[serde(default = "default_toolbar_position")]
    pub(crate) ui_session_toolbar_position: String,

    // 2. Window & Tabs
    #[serde(default = "default_true")]
    pub(crate) ui_remember_window_geometry: bool,
    #[serde(default)]
    pub(crate) ui_window_title_shows_connection: bool,
    #[serde(default)]
    pub(crate) ui_window_title_shows_path: bool,
    #[serde(default = "default_tab_title_format")]
    pub(crate) ui_tab_title_format: String,
    #[serde(default)]
    pub(crate) ui_show_directional_tab_close: bool,
    #[serde(default = "default_true")]
    pub(crate) ui_confirm_close_connected_tab: bool,
    #[serde(default = "default_true")]
    pub(crate) ui_show_split_pane_labels: bool,
    #[serde(default)]
    pub(crate) ui_hide_split_pane_hover_controls: bool,
    #[serde(default)]
    pub(crate) ui_double_click_opens_new_session: bool,
    #[serde(default)]
    pub(crate) ui_auto_hide_sidebar_on_connect: bool,
    #[serde(default = "default_startup_action")]
    pub(crate) ui_startup_action: String,
    #[serde(default = "default_true")]
    pub(crate) ui_show_welcome_on_startup: bool,
    #[serde(default)]
    pub(crate) ui_session_restore_enabled: bool,
    #[serde(default = "default_true")]
    pub(crate) ui_session_restore_prompt: bool,
    #[serde(default = "default_true")]
    pub(crate) ui_enable_tray_icon: bool,
    #[serde(default)]
    pub(crate) ui_minimize_to_tray: bool,
    #[serde(default = "default_true")]
    pub(crate) ui_open_tunnelled_browser_in_embedded: bool,
    #[serde(default = "default_tunnel_url")]
    pub(crate) ui_tunnel_browser_start_url: String,

    // 3. Shortcuts (Passthrough)
    #[serde(default = "default_true")]
    pub(crate) ui_terminal_passthrough_ctrl: bool,
    #[serde(default)]
    pub(crate) ui_keyboard_passthrough: bool,
    #[serde(default)]
    pub(crate) ui_remote_desktop_auto_capture_shortcuts: bool,

    // 4. Terminal
    pub(crate) terminal_font_family: String,
    pub(crate) terminal_font_size: u32,
    #[serde(default = "default_terminal_theme")]
    pub(crate) terminal_color_theme: String,
    pub(crate) terminal_scrollback_lines: u32,
    pub(crate) terminal_cursor_shape: String,
    pub(crate) terminal_cursor_blink: String,
    #[serde(default = "default_true")]
    pub(crate) terminal_keep_history_on_reconnect: bool,
    #[serde(default)]
    pub(crate) terminal_scroll_on_output: bool,
    #[serde(default = "default_true")]
    pub(crate) terminal_scroll_on_keystroke: bool,
    #[serde(default = "default_true")]
    pub(crate) terminal_show_scrollbar: bool,

    // 5. Behavior
    pub(crate) terminal_copy_on_select: bool,
    #[serde(default)]
    pub(crate) terminal_right_click_pastes: bool,
    #[serde(default)]
    pub(crate) terminal_right_click_menu_when_captured: bool,
    #[serde(default)]
    pub(crate) terminal_disable_app_mouse_capture: bool,
    #[serde(default)]
    pub(crate) terminal_wheel_pages_on_alt_screen: bool,
    #[serde(default)]
    pub(crate) terminal_allow_osc52_clipboard: bool,
    #[serde(default = "default_true")]
    pub(crate) terminal_confirm_multiline_paste: bool,
    #[serde(default = "default_true")]
    pub(crate) terminal_allow_hyperlinks: bool,
    #[serde(default = "default_true")]
    pub(crate) terminal_mouse_autohide: bool,
    #[serde(default)]
    pub(crate) terminal_audible_bell: bool,
    #[serde(default)]
    pub(crate) terminal_sftp_use_mc: bool,
    #[serde(default)]
    pub(crate) terminal_close_on_clean_exit: bool,
    #[serde(default)]
    pub(crate) terminal_option_is_meta: bool,

    // 6. Local Shell & Logs
    #[serde(default)]
    pub(crate) terminal_local_shell_command: String,
    #[serde(default)]
    pub(crate) logging_enabled: bool,
    #[serde(default = "default_log_dir")]
    pub(crate) logging_directory: String,
    #[serde(default = "default_retention_days")]
    pub(crate) logging_retention_days: u32,
    #[serde(default = "default_true")]
    pub(crate) logging_log_activity: bool,
    #[serde(default)]
    pub(crate) logging_log_input: bool,
    #[serde(default)]
    pub(crate) logging_log_output: bool,
    #[serde(default)]
    pub(crate) terminal_log_timestamps: bool,
    #[serde(default = "default_true")]
    pub(crate) highlight_builtin_enabled: bool,
    #[serde(default)]
    pub(crate) highlight_rules: Vec<HighlightRuleDto>,

    // 7. Clients & Tools
    #[serde(default = "default_true")]
    pub(crate) connection_use_openh264: bool,

    // 8. Network & Proxy
    #[serde(default)]
    pub(crate) network_jump_host_id: Option<String>,
    pub(crate) network_proxy_jump: Option<String>,
    pub(crate) pre_connect_port_check: bool,
    pub(crate) port_check_timeout_secs: u32,

    // 9. Secrets & SSH Agent
    pub(crate) ssh_agent_socket: Option<String>,

    // 10. Monitoring & Activity Monitor
    #[serde(default)]
    pub(crate) monitoring_enabled: bool,
    #[serde(default = "default_monitoring_interval")]
    pub(crate) monitoring_interval_secs: u8,
    #[serde(default = "default_true")]
    pub(crate) monitoring_show_cpu: bool,
    #[serde(default = "default_true")]
    pub(crate) monitoring_show_memory: bool,
    #[serde(default = "default_true")]
    pub(crate) monitoring_show_disk: bool,
    #[serde(default = "default_true")]
    pub(crate) monitoring_show_network: bool,
    #[serde(default = "default_true")]
    pub(crate) monitoring_show_load: bool,
    #[serde(default = "default_true")]
    pub(crate) monitoring_show_system_info: bool,
    #[serde(default = "default_activity_mode")]
    pub(crate) activity_default_mode: String,
    #[serde(default = "default_quiet_period")]
    pub(crate) activity_quiet_period_secs: u32,
    #[serde(default = "default_silence_timeout")]
    pub(crate) activity_silence_timeout_secs: u32,
}

const fn default_true() -> bool {
    true
}

const fn default_monitoring_interval() -> u8 {
    3
}

const fn default_sidebar_width() -> i32 {
    308
}

const fn default_sidebar_row_margin() -> u32 {
    7
}

const fn default_retention_days() -> u32 {
    30
}

const fn default_quiet_period() -> u32 {
    10
}

const fn default_silence_timeout() -> u32 {
    30
}

fn default_color_scheme() -> String {
    "dark".to_string()
}

fn default_accent_color() -> String {
    "#2f6df6".to_string()
}

fn default_language() -> String {
    "system".to_string()
}

fn default_renderer() -> String {
    "auto".to_string()
}

fn default_sidebar_font_size() -> String {
    "medium".to_string()
}

fn default_toolbar_position() -> String {
    "top_centre".to_string()
}

fn default_tab_title_format() -> String {
    "connection_name".to_string()
}

fn default_startup_action() -> String {
    "none".to_string()
}

fn default_tunnel_url() -> String {
    "https://www.google.com".to_string()
}

fn default_terminal_theme() -> String {
    rustconn_core::terminal_themes::FOLLOW_SYSTEM_THEME.to_string()
}

fn default_log_dir() -> String {
    "logs".to_string()
}

fn default_activity_mode() -> String {
    "off".to_string()
}

/// One candidate host discovered during `~/.ssh/config` import preview.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct ImportCandidateDto {
    pub(crate) name: String,
    pub(crate) host: String,
    pub(crate) port: u16,
    pub(crate) username: Option<String>,
    pub(crate) already_exists: bool,
}

/// Summary returned before committing an SSH config import.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct ImportPreviewDto {
    pub(crate) source: String,
    pub(crate) candidates: Vec<ImportCandidateDto>,
    pub(crate) skipped_count: usize,
}

/// Result after applying an SSH config import.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct ImportAppliedDto {
    pub(crate) imported_count: usize,
    /// Saved connections that got the settings of the source.
    pub(crate) updated_count: usize,
    pub(crate) skipped_duplicates: usize,
    /// Passwords found in the source. They are not stored: those connections ask for theirs.
    pub(crate) passwords_not_imported: usize,
    /// Entries of the source that could not be read as a connection.
    pub(crate) skipped_entries: usize,
    pub(crate) warning_count: usize,
    pub(crate) error_count: usize,
    /// One line for each thing that was left out or needs attention.
    pub(crate) issues: Vec<String>,
    /// What would run commands by itself. Unless empty, nothing was imported: the user has to
    /// allow them first.
    pub(crate) waiting: Vec<ImportedCommands>,
    /// What the source has, when only that was asked for. Then nothing was imported.
    pub(crate) preview: Option<SourcePreviewDto>,
    pub(crate) inventory: InventorySnapshot,
}

/// Tells a connection of a source from the others. Most sources have no ids of their own, and
/// each reading makes new ones.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub(crate) struct ImportKey {
    pub(crate) name: String,
    pub(crate) host: String,
    pub(crate) port: u16,
    pub(crate) protocol: String,
    /// The folders it is in, from the top.
    pub(crate) folder: String,
    /// How many like it come before it in the source.
    pub(crate) nth: usize,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct PlannedConnection {
    pub(crate) key: ImportKey,
    pub(crate) username: Option<String>,
    /// The jump host it goes through.
    pub(crate) via: Option<String>,
    /// The name under which it is already here.
    pub(crate) existing: Option<String>,
    /// What an update of that one changes. Empty when it cannot be updated.
    pub(crate) changes: Vec<PlannedChange>,
    /// Why an update leaves that one as it is.
    pub(crate) kept: Option<String>,
    /// Why it cannot be imported.
    pub(crate) refused: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct PlannedChange {
    pub(crate) field: String,
    pub(crate) before: Option<String>,
    pub(crate) after: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct SourcePreviewDto {
    pub(crate) connections: Vec<PlannedConnection>,
    pub(crate) new_folders: usize,
    pub(crate) issues: Vec<String>,
}

/// A connection or a folder in a source, with the commands that it runs by itself.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct ImportedCommands {
    pub(crate) name: String,
    pub(crate) commands: Vec<AutomaticCommand>,
}

fn non_empty(value: Option<String>) -> Option<String> {
    value
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn snippet_to_dto(s: Snippet) -> SnippetDto {
    SnippetDto {
        id: s.id.to_string(),
        name: s.name,
        description: s.description,
        command: s.command,
        category: s.category,
        tags: s.tags,
        confirm_before_run: s.confirm_before_run,
    }
}

/// Loads all saved snippets from `snippets.toml`.
pub(crate) fn load_snippets() -> Result<Vec<SnippetDto>, String> {
    let cm = ConfigManager::new().map_err(|e| format!("Config error: {e}"))?;
    load_snippets_with_cm(&cm)
}

pub(crate) fn load_snippets_with_cm(cm: &ConfigManager) -> Result<Vec<SnippetDto>, String> {
    let mut snippets = cm
        .load_snippets()
        .map_err(|e| format!("Failed to load snippets: {e}"))?;
    snippets.sort_by_key(|a| a.name.to_lowercase());
    Ok(snippets.into_iter().map(snippet_to_dto).collect())
}

/// Creates or updates a snippet and persists `snippets.toml`.
pub(crate) fn save_snippet(input: SaveSnippetInput) -> Result<Vec<SnippetDto>, String> {
    let cm = ConfigManager::new().map_err(|e| format!("Config error: {e}"))?;
    save_snippet_with_cm(&cm, input)
}

pub(crate) fn save_snippet_with_cm(
    cm: &ConfigManager,
    input: SaveSnippetInput,
) -> Result<Vec<SnippetDto>, String> {
    let name = input.name.trim().to_string();
    let command = input.command.trim().to_string();
    if name.is_empty() {
        return Err("Snippet name cannot be empty".to_string());
    }
    if command.is_empty() {
        return Err("Snippet command cannot be empty".to_string());
    }

    let mut snippets = cm
        .load_snippets()
        .map_err(|e| format!("Failed to load snippets: {e}"))?;
    let tags: Vec<String> = input
        .tags
        .iter()
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
        .collect();

    if let Some(raw_id) = non_empty(input.id) {
        let target_id = Uuid::parse_str(&raw_id).map_err(|e| format!("Invalid snippet ID: {e}"))?;
        let existing = snippets
            .iter_mut()
            .find(|s| s.id == target_id)
            .ok_or_else(|| format!("Snippet not found: {raw_id}"))?;
        existing.name = name;
        existing.command = command;
        existing.description = non_empty(input.description);
        existing.category = non_empty(input.category);
        existing.tags = tags;
        existing.confirm_before_run = input.confirm_before_run;
        existing.updated_at = Utc::now();
    } else {
        let mut snippet = Snippet::new(name, command);
        snippet.description = non_empty(input.description);
        snippet.category = non_empty(input.category);
        snippet.tags = tags;
        snippet.confirm_before_run = input.confirm_before_run;
        snippets.push(snippet);
    }

    cm.save_snippets(&snippets)
        .map_err(|e| format!("Failed to save snippets: {e}"))?;
    load_snippets_with_cm(cm)
}

/// Deletes a snippet by ID and persists `snippets.toml`.
pub(crate) fn delete_snippet(snippet_id: &str) -> Result<Vec<SnippetDto>, String> {
    let cm = ConfigManager::new().map_err(|e| format!("Config error: {e}"))?;
    delete_snippet_with_cm(&cm, snippet_id)
}

pub(crate) fn delete_snippet_with_cm(
    cm: &ConfigManager,
    snippet_id: &str,
) -> Result<Vec<SnippetDto>, String> {
    let target_id = Uuid::parse_str(snippet_id).map_err(|e| format!("Invalid snippet ID: {e}"))?;
    let mut snippets = cm
        .load_snippets()
        .map_err(|e| format!("Failed to load snippets: {e}"))?;
    snippets.retain(|s| s.id != target_id);
    cm.save_snippets(&snippets)
        .map_err(|e| format!("Failed to save snippets: {e}"))?;
    load_snippets_with_cm(cm)
}

/// Loads recent connection history entries (newest first).
pub(crate) fn load_history() -> Result<Vec<HistoryDto>, String> {
    let cm = ConfigManager::new().map_err(|e| format!("Config error: {e}"))?;
    load_history_with_cm(&cm)
}

pub(crate) fn load_history_with_cm(cm: &ConfigManager) -> Result<Vec<HistoryDto>, String> {
    let mut entries = cm.load_history().unwrap_or_default();
    entries.sort_by_key(|a| std::cmp::Reverse(a.started_at));
    entries.truncate(80);
    Ok(entries
        .into_iter()
        .map(|h| HistoryDto {
            id: h.id.to_string(),
            connection_id: h.connection_id.to_string(),
            connection_name: h.connection_name,
            host: h.host,
            port: h.port,
            protocol: h.protocol,
            username: h.username,
            started_at: h.started_at.to_rfc3339(),
            successful: h.successful,
            is_quick_connect: h.connection_id.is_nil(),
            ended_at: h.ended_at.map(|t| t.to_rfc3339()),
            exit_code: h.exit_code,
            error_message: h.error_message,
        })
        .collect())
}

/// Clears saved connection history.
pub(crate) fn clear_history() -> Result<(), String> {
    let cm = ConfigManager::new().map_err(|e| format!("Config error: {e}"))?;
    clear_history_with_cm(&cm)
}

pub(crate) fn clear_history_with_cm(cm: &ConfigManager) -> Result<(), String> {
    cm.save_history(&[])
        .map_err(|e| format!("Failed to clear history: {e}"))
}

const fn color_scheme_to_str(cs: ColorScheme) -> &'static str {
    match cs {
        ColorScheme::Light => "light",
        ColorScheme::System => "system",
        ColorScheme::Dark => "dark",
        ColorScheme::LightDark => "light_dark",
    }
}

fn str_to_color_scheme(s: &str) -> ColorScheme {
    match s.trim().to_ascii_lowercase().as_str() {
        "light" => ColorScheme::Light,
        "system" => ColorScheme::System,
        "light_dark" | "light-dark" | "dim" => ColorScheme::LightDark,
        _ => ColorScheme::Dark,
    }
}

const fn renderer_to_str(r: RendererPreference) -> &'static str {
    match r {
        RendererPreference::Auto => "auto",
        RendererPreference::Gpu => "gpu",
        RendererPreference::Software => "software",
    }
}

fn str_to_renderer(s: &str) -> RendererPreference {
    match s.trim().to_ascii_lowercase().as_str() {
        "gpu" => RendererPreference::Gpu,
        "software" => RendererPreference::Software,
        _ => RendererPreference::Auto,
    }
}

const fn sidebar_font_to_str(f: SidebarFontSize) -> &'static str {
    match f {
        SidebarFontSize::Small => "small",
        SidebarFontSize::Medium => "medium",
        SidebarFontSize::Large => "large",
    }
}

fn str_to_sidebar_font(s: &str) -> SidebarFontSize {
    match s.trim().to_ascii_lowercase().as_str() {
        "small" => SidebarFontSize::Small,
        "large" => SidebarFontSize::Large,
        _ => SidebarFontSize::Medium,
    }
}

const fn toolbar_pos_to_str(pos: SessionToolbarHandlePosition) -> &'static str {
    match pos {
        SessionToolbarHandlePosition::TopCentre => "top_centre",
        SessionToolbarHandlePosition::TopLeft => "top_left",
        SessionToolbarHandlePosition::TopRight => "top_right",
        SessionToolbarHandlePosition::BottomCentre => "bottom_centre",
        SessionToolbarHandlePosition::BottomLeft => "bottom_left",
        SessionToolbarHandlePosition::BottomRight => "bottom_right",
    }
}

fn str_to_toolbar_pos(s: &str) -> SessionToolbarHandlePosition {
    match s.trim().to_ascii_lowercase().as_str() {
        "top_left" => SessionToolbarHandlePosition::TopLeft,
        "top_right" => SessionToolbarHandlePosition::TopRight,
        "bottom_centre" => SessionToolbarHandlePosition::BottomCentre,
        "bottom_left" => SessionToolbarHandlePosition::BottomLeft,
        "bottom_right" => SessionToolbarHandlePosition::BottomRight,
        _ => SessionToolbarHandlePosition::TopCentre,
    }
}

const fn tab_title_to_str(fmt: TabTitleFormat) -> &'static str {
    match fmt {
        TabTitleFormat::ConnectionName => "connection_name",
        TabTitleFormat::ParentFolder => "parent_folder",
        TabTitleFormat::FolderPath => "folder_path",
        TabTitleFormat::Host => "host",
    }
}

fn str_to_tab_title(s: &str) -> TabTitleFormat {
    match s.trim().to_ascii_lowercase().as_str() {
        "parent_folder" => TabTitleFormat::ParentFolder,
        "folder_path" => TabTitleFormat::FolderPath,
        "host" => TabTitleFormat::Host,
        _ => TabTitleFormat::ConnectionName,
    }
}

const fn monitor_mode_to_str(m: MonitorMode) -> &'static str {
    match m {
        MonitorMode::Off => "off",
        MonitorMode::Activity => "activity",
        MonitorMode::Silence => "silence",
        MonitorMode::Command => "command",
    }
}

fn str_to_monitor_mode(s: &str) -> MonitorMode {
    match s.trim().to_ascii_lowercase().as_str() {
        "activity" => MonitorMode::Activity,
        "silence" => MonitorMode::Silence,
        "command" => MonitorMode::Command,
        _ => MonitorMode::Off,
    }
}

/// Loads Nook settings from RustConn's `config.toml`.
pub(crate) fn load_settings() -> Result<SettingsDto, String> {
    let cm = ConfigManager::new().map_err(|e| format!("Config error: {e}"))?;
    // Reported instead of replaced with defaults, so the user learns the file needs repair.
    cm.load_settings().map_err(|e| e.to_string())?;
    Ok(load_settings_with_cm(&cm))
}

#[expect(
    clippy::too_many_lines,
    reason = "1:1 field projection from AppSettings into flat SettingsDto"
)]
pub(crate) fn load_settings_with_cm(cm: &ConfigManager) -> SettingsDto {
    let config_dir = cm.config_dir().display().to_string();
    let mut s = cm
        .load_settings()
        .unwrap_or_else(|_| AppSettings::default());
    let policy = crate::policy::current();
    policy.apply(&mut s);

    let ui_startup_action = match s.ui.startup_action {
        StartupAction::LocalShell => "local_shell".to_string(),
        _ => "none".to_string(),
    };

    let highlight_rules = s
        .highlight_rules
        .into_iter()
        .map(|r| HighlightRuleDto {
            id: r.id.to_string(),
            name: r.name,
            pattern: r.pattern,
            foreground_color: r.foreground_color,
            background_color: r.background_color,
            enabled: r.enabled,
        })
        .collect();

    let ui_sidebar_width = s.ui.effective_sidebar_width();

    SettingsDto {
        config_dir,
        policy: policy.dto(),
        ui_color_scheme: color_scheme_to_str(s.ui.color_scheme).to_string(),
        ui_accent_color: s
            .ui
            .accent_color
            .filter(|c| is_valid_hex_color(c))
            .unwrap_or_else(default_accent_color),
        ui_screenshot_directory: s.ui.screenshot_directory.unwrap_or_default(),
        ui_screenshot_preview: s.ui.screenshot_preview,
        ui_workspace_show_monitoring_bar: s.ui.workspace_show_monitoring_bar,
        ui_workspace_hide_sidebar_on_open: s.ui.workspace_hide_sidebar_on_open,
        sharing_enabled: s.ui.sharing_enabled,
        person_sharing_enabled: s.ui.person_sharing_enabled,
        ai_sharing_enabled: s.ui.ai_sharing_enabled,
        ai_all_connections: s.ui.ai_all_connections,
        ui_language: s.ui.language,
        ui_renderer: renderer_to_str(s.ui.renderer).to_string(),
        ui_sidebar_width,
        ui_sidebar_drag_resize: s.ui.sidebar_drag_resize,
        ui_sidebar_row_margin: s.ui.sidebar_row_margin,
        ui_sidebar_font_size: sidebar_font_to_str(s.ui.sidebar_font_size).to_string(),
        ui_environment_labels: s.ui.environment_labels,
        ui_environment_colors: environment_colors(&s.ui.environment_colors),
        ui_compact_ui: s.ui.compact_ui,
        ui_compact_auto: s.ui.compact_auto,
        ui_reveal_session_toolbar_on_hover: s.ui.reveal_session_toolbar_on_hover,
        ui_session_toolbar_position: toolbar_pos_to_str(s.ui.session_toolbar_handle_position)
            .to_string(),
        ui_remember_window_geometry: s.ui.remember_window_geometry,
        ui_window_title_shows_connection: s.ui.window_title_shows_connection,
        ui_window_title_shows_path: s.ui.window_title_shows_path,
        ui_tab_title_format: tab_title_to_str(s.ui.tab_title_format).to_string(),
        ui_show_directional_tab_close: s.ui.show_directional_tab_close,
        ui_confirm_close_connected_tab: s.ui.confirm_close_connected_tab,
        ui_show_split_pane_labels: s.ui.show_split_pane_labels,
        ui_hide_split_pane_hover_controls: s.ui.hide_split_pane_hover_controls,
        ui_double_click_opens_new_session: s.ui.double_click_opens_new_session,
        ui_auto_hide_sidebar_on_connect: s.ui.auto_hide_sidebar_on_connect,
        ui_startup_action,
        ui_show_welcome_on_startup: s.ui.show_welcome_on_startup,
        ui_session_restore_enabled: s.ui.session_restore.enabled,
        ui_session_restore_prompt: s.ui.session_restore.prompt_on_restore,
        ui_enable_tray_icon: s.ui.enable_tray_icon,
        ui_minimize_to_tray: s.ui.minimize_to_tray,
        ui_open_tunnelled_browser_in_embedded: s.ui.open_tunnelled_browser_in_embedded,
        ui_tunnel_browser_start_url: s.ui.tunnel_browser_start_url,
        ui_terminal_passthrough_ctrl: s.ui.terminal_passthrough_ctrl,
        ui_keyboard_passthrough: s.ui.keyboard_passthrough,
        ui_remote_desktop_auto_capture_shortcuts: s.ui.remote_desktop_auto_capture_shortcuts,
        terminal_font_family: s.terminal.font_family,
        terminal_font_size: s.terminal.font_size,
        terminal_color_theme: s.terminal.color_theme,
        terminal_scrollback_lines: s.terminal.scrollback_lines,
        terminal_cursor_shape: s.terminal.cursor_shape,
        terminal_cursor_blink: s.terminal.cursor_blink,
        terminal_keep_history_on_reconnect: s.terminal.keep_history_on_reconnect,
        terminal_scroll_on_output: s.terminal.scroll_on_output,
        terminal_scroll_on_keystroke: s.terminal.scroll_on_keystroke,
        terminal_show_scrollbar: s.terminal.show_scrollbar,
        terminal_copy_on_select: s.terminal.copy_on_select,
        terminal_right_click_pastes: s.terminal.right_click_pastes,
        terminal_right_click_menu_when_captured: s.terminal.right_click_menu_when_captured,
        terminal_disable_app_mouse_capture: s.terminal.disable_app_mouse_capture,
        terminal_wheel_pages_on_alt_screen: s.terminal.wheel_pages_on_alt_screen,
        terminal_allow_osc52_clipboard: s.terminal.allow_osc52_clipboard,
        terminal_confirm_multiline_paste: s.terminal.confirm_multiline_paste,
        terminal_allow_hyperlinks: s.terminal.allow_hyperlinks,
        terminal_mouse_autohide: s.terminal.mouse_autohide,
        terminal_audible_bell: s.terminal.audible_bell,
        terminal_sftp_use_mc: s.terminal.sftp_use_mc,
        terminal_close_on_clean_exit: s.terminal.close_on_clean_exit,
        terminal_option_is_meta: s.terminal.option_is_meta,
        terminal_local_shell_command: s.terminal.local_shell_command,
        logging_enabled: s.logging.enabled,
        logging_directory: s.logging.log_directory.display().to_string(),
        logging_retention_days: s.logging.retention_days,
        logging_log_activity: s.logging.log_activity,
        logging_log_input: s.logging.log_input,
        logging_log_output: s.logging.log_output,
        terminal_log_timestamps: s.terminal.log_timestamps,
        highlight_builtin_enabled: !s.highlight_builtin_defaults_disabled,
        highlight_rules,
        connection_use_openh264: s.connection.use_openh264,
        network_jump_host_id: s.network.jump_host_id.map(|id| id.to_string()),
        network_proxy_jump: s.network.proxy_jump,
        pre_connect_port_check: s.connection.pre_connect_port_check,
        port_check_timeout_secs: s.connection.port_check_timeout_secs,
        ssh_agent_socket: s.ssh_agent_socket,
        monitoring_enabled: s.monitoring.enabled,
        monitoring_interval_secs: s.monitoring.effective_interval_secs(),
        monitoring_show_cpu: s.monitoring.show_cpu,
        monitoring_show_memory: s.monitoring.show_memory,
        monitoring_show_disk: s.monitoring.show_disk,
        monitoring_show_network: s.monitoring.show_network,
        monitoring_show_load: s.monitoring.show_load,
        monitoring_show_system_info: s.monitoring.show_system_info,
        activity_default_mode: monitor_mode_to_str(s.activity_monitor.mode).to_string(),
        activity_quiet_period_secs: s.activity_monitor.quiet_period_secs,
        activity_silence_timeout_secs: s.activity_monitor.silence_timeout_secs,
    }
}

impl SettingsDto {
    /// Whether AI assistants may reach shared terminals.
    pub(crate) const fn shares_with_ai(&self) -> bool {
        self.ai_all_connections || (self.sharing_enabled && self.ai_sharing_enabled)
    }

    /// Whether terminals may be shared with people.
    pub(crate) const fn shares_with_people(&self) -> bool {
        self.sharing_enabled && self.person_sharing_enabled
    }
}

fn is_valid_hex_color(raw: &str) -> bool {
    let trimmed = raw.trim();
    trimmed.len() == 7
        && trimmed.starts_with('#')
        && trimmed[1..].bytes().all(|b| b.is_ascii_hexdigit())
}

/// The colors that can be shown. They may come from another computer, or from an edited file.
fn environment_colors(colors: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    const MOST: usize = 200;
    colors
        .iter()
        .map(|(name, color)| (name.trim().to_lowercase(), color.trim().to_lowercase()))
        .filter(|(name, color)| {
            (1..=64).contains(&name.chars().count()) && is_valid_hex_color(color)
        })
        .take(MOST)
        .collect()
}

#[cfg(test)]
#[test]
fn only_real_colors_of_environments_are_kept() {
    let given = [
        ("Production ", "#AA00FF"),
        ("qa", "url(https://example.com)"),
        ("lab", "red"),
        ("", "#ffffff"),
    ];
    let given = given.map(|(name, color)| (name.to_string(), color.to_string()));
    let kept = environment_colors(&given.into());
    assert_eq!(
        kept,
        [("production".to_string(), "#aa00ff".to_string())].into()
    );
}

fn apply_ui_settings(current: &mut AppSettings, input: &SettingsDto) {
    current.ui.color_scheme = str_to_color_scheme(&input.ui_color_scheme);
    let accent = input.ui_accent_color.trim();
    current.ui.accent_color = if is_valid_hex_color(accent) {
        Some(accent.to_ascii_lowercase())
    } else {
        None
    };
    let shot_dir = input.ui_screenshot_directory.trim();
    current.ui.screenshot_directory = if shot_dir.is_empty() {
        None
    } else {
        Some(shot_dir.to_string())
    };
    current.ui.workspace_show_monitoring_bar = input.ui_workspace_show_monitoring_bar;
    current.ui.workspace_hide_sidebar_on_open = input.ui_workspace_hide_sidebar_on_open;
    current.ui.screenshot_preview = input.ui_screenshot_preview;
    current.ui.sharing_enabled = input.sharing_enabled;
    current.ui.person_sharing_enabled = input.person_sharing_enabled;
    current.ui.ai_sharing_enabled = input.ai_sharing_enabled;
    let lang = input.ui_language.trim();
    if !lang.is_empty() {
        current.ui.language = lang.to_string();
    }
    current.ui.renderer = str_to_renderer(&input.ui_renderer);
    current.ui.sidebar_width = Some(clamp_sidebar_width(input.ui_sidebar_width));
    current.ui.sidebar_drag_resize = input.ui_sidebar_drag_resize;
    current.ui.sidebar_row_margin = input
        .ui_sidebar_row_margin
        .clamp(SIDEBAR_ROW_MARGIN_MIN, SIDEBAR_ROW_MARGIN_MAX);
    current.ui.sidebar_font_size = str_to_sidebar_font(&input.ui_sidebar_font_size);
    current.ui.environment_labels = input.ui_environment_labels;
    current.ui.environment_colors = environment_colors(&input.ui_environment_colors);
    current.ui.compact_ui = input.ui_compact_ui;
    current.ui.compact_auto = input.ui_compact_auto;
    current.ui.reveal_session_toolbar_on_hover = input.ui_reveal_session_toolbar_on_hover;
    current.ui.session_toolbar_handle_position =
        str_to_toolbar_pos(&input.ui_session_toolbar_position);
    current.ui.remember_window_geometry = input.ui_remember_window_geometry;
    current.ui.window_title_shows_connection = input.ui_window_title_shows_connection;
    current.ui.window_title_shows_path = input.ui_window_title_shows_path;
    current.ui.tab_title_format = str_to_tab_title(&input.ui_tab_title_format);
    current.ui.show_directional_tab_close = input.ui_show_directional_tab_close;
    current.ui.confirm_close_connected_tab = input.ui_confirm_close_connected_tab;
    current.ui.show_split_pane_labels = input.ui_show_split_pane_labels;
    current.ui.hide_split_pane_hover_controls = input.ui_hide_split_pane_hover_controls;
    current.ui.double_click_opens_new_session = input.ui_double_click_opens_new_session;
    current.ui.auto_hide_sidebar_on_connect = input.ui_auto_hide_sidebar_on_connect;
    current.ui.startup_action = match input.ui_startup_action.trim() {
        "local_shell" => StartupAction::LocalShell,
        _ => StartupAction::None,
    };
    current.ui.show_welcome_on_startup = input.ui_show_welcome_on_startup;
    current.ui.session_restore.enabled = input.ui_session_restore_enabled;
    current.ui.session_restore.prompt_on_restore = input.ui_session_restore_prompt;
    current.ui.enable_tray_icon = input.ui_enable_tray_icon;
    current.ui.minimize_to_tray = input.ui_minimize_to_tray;
    current.ui.open_tunnelled_browser_in_embedded = input.ui_open_tunnelled_browser_in_embedded;
    let start_url = input.ui_tunnel_browser_start_url.trim();
    if !start_url.is_empty() {
        current.ui.tunnel_browser_start_url = start_url.to_string();
    }
    current.ui.terminal_passthrough_ctrl = input.ui_terminal_passthrough_ctrl;
    current.ui.keyboard_passthrough = input.ui_keyboard_passthrough;
    current.ui.remote_desktop_auto_capture_shortcuts =
        input.ui_remote_desktop_auto_capture_shortcuts;
}

fn apply_terminal_and_logs(current: &mut AppSettings, input: &SettingsDto) -> Result<(), String> {
    let font_family = input.terminal_font_family.trim();
    if !font_family.is_empty() {
        current.terminal.font_family = font_family.to_string();
    }
    current.terminal.font_size = input.terminal_font_size.clamp(9, 28);
    let theme = input.terminal_color_theme.trim();
    if !theme.is_empty() {
        current.terminal.color_theme = theme.to_string();
    }
    current.terminal.scrollback_lines = input.terminal_scrollback_lines.clamp(500, 100_000);
    current.terminal.cursor_shape = input.terminal_cursor_shape.clone();
    current.terminal.cursor_blink = input.terminal_cursor_blink.clone();
    current.terminal.keep_history_on_reconnect = input.terminal_keep_history_on_reconnect;
    current.terminal.scroll_on_output = input.terminal_scroll_on_output;
    current.terminal.scroll_on_keystroke = input.terminal_scroll_on_keystroke;
    current.terminal.show_scrollbar = input.terminal_show_scrollbar;
    current.terminal.copy_on_select = input.terminal_copy_on_select;
    current.terminal.right_click_pastes = input.terminal_right_click_pastes;
    current.terminal.right_click_menu_when_captured = input.terminal_right_click_menu_when_captured;
    current.terminal.disable_app_mouse_capture = input.terminal_disable_app_mouse_capture;
    current.terminal.wheel_pages_on_alt_screen = input.terminal_wheel_pages_on_alt_screen;
    current.terminal.allow_osc52_clipboard = input.terminal_allow_osc52_clipboard;
    current.terminal.confirm_multiline_paste = input.terminal_confirm_multiline_paste;
    current.terminal.allow_hyperlinks = input.terminal_allow_hyperlinks;
    current.terminal.mouse_autohide = input.terminal_mouse_autohide;
    current.terminal.audible_bell = input.terminal_audible_bell;
    current.terminal.sftp_use_mc = input.terminal_sftp_use_mc;
    current.terminal.close_on_clean_exit = input.terminal_close_on_clean_exit;
    current.terminal.option_is_meta = input.terminal_option_is_meta;
    current.terminal.local_shell_command = input.terminal_local_shell_command.trim().to_string();
    current.terminal.log_timestamps = input.terminal_log_timestamps;

    current.logging.enabled = input.logging_enabled;
    let log_dir = input.logging_directory.trim();
    if !log_dir.is_empty() {
        current.logging.log_directory = PathBuf::from(log_dir);
    }
    current.logging.retention_days = input.logging_retention_days.clamp(1, 3650);
    current.logging.log_activity = input.logging_log_activity;
    current.logging.log_input = input.logging_log_input;
    current.logging.log_output = input.logging_log_output;

    current.highlight_builtin_defaults_disabled = !input.highlight_builtin_enabled;
    let mut parsed_rules = Vec::with_capacity(input.highlight_rules.len());
    for dto in &input.highlight_rules {
        let id = Uuid::parse_str(&dto.id).unwrap_or_else(|_| Uuid::new_v4());
        let rule = HighlightRule {
            id,
            name: dto.name.trim().to_string(),
            pattern: dto.pattern.clone(),
            foreground_color: non_empty(dto.foreground_color.clone()),
            background_color: non_empty(dto.background_color.clone()),
            enabled: dto.enabled,
        };
        rule.validate_pattern()
            .map_err(|e| format!("Highlight rule '{}': {e}", rule.name))?;
        parsed_rules.push(rule);
    }
    current.highlight_rules = parsed_rules;
    Ok(())
}

/// Updates settings inside RustConn's `config.toml` while preserving all other fields.
/// Gives AI assistants access to all connections, or ends it.
pub(crate) fn set_ai_all_connections(on: bool) -> Result<SettingsDto, String> {
    let cm = ConfigManager::new().map_err(|e| format!("Config error: {e}"))?;
    set_ai_all_connections_with_cm(&cm, on)
}

pub(crate) fn set_ai_all_connections_with_cm(
    cm: &ConfigManager,
    on: bool,
) -> Result<SettingsDto, String> {
    {
        let _lock = config_write_lock();
        cm.set_access_for_assistants(on)
            .map_err(|e| format!("Failed to save settings: {e}"))?;
    }
    Ok(load_settings_with_cm(cm))
}

pub(crate) fn save_settings(input: SettingsDto) -> Result<SettingsDto, String> {
    let cm = ConfigManager::new().map_err(|e| format!("Config error: {e}"))?;
    save_settings_with_cm(&cm, input)
}

pub(crate) fn save_settings_with_cm(
    cm: &ConfigManager,
    input: SettingsDto,
) -> Result<SettingsDto, String> {
    let _lock = config_write_lock();
    let mut current = cm
        .load_settings()
        .map_err(|e| format!("Settings could not be read: {e}"))?;

    let own = current.clone();
    apply_ui_settings(&mut current, &input);
    apply_terminal_and_logs(&mut current, &input)?;
    // What a rule decides came back from the interface as if the user had chosen it.
    crate::policy::current().keep_own(&mut current, &own);

    current.connection.use_openh264 = input.connection_use_openh264;
    rustconn_core::rdp_client::openh264_download::set_openh264_enabled(
        input.connection_use_openh264,
    );
    current.connection.pre_connect_port_check = input.pre_connect_port_check;
    current.connection.port_check_timeout_secs = input.port_check_timeout_secs.clamp(1, 30);

    current.network.proxy_jump = non_empty(input.network_proxy_jump);
    current.network.jump_host_id = non_empty(input.network_jump_host_id)
        .map(|s| Uuid::parse_str(&s))
        .transpose()
        .map_err(|e| format!("Invalid global jump host ID: {e}"))?;

    current.ssh_agent_socket = non_empty(input.ssh_agent_socket);

    current.monitoring.enabled = input.monitoring_enabled;
    current.monitoring.interval_secs = input.monitoring_interval_secs.clamp(1, 60);
    current.monitoring.show_cpu = input.monitoring_show_cpu;
    current.monitoring.show_memory = input.monitoring_show_memory;
    current.monitoring.show_disk = input.monitoring_show_disk;
    current.monitoring.show_network = input.monitoring_show_network;
    current.monitoring.show_load = input.monitoring_show_load;
    current.monitoring.show_system_info = input.monitoring_show_system_info;

    current.activity_monitor.mode = str_to_monitor_mode(&input.activity_default_mode);
    current.activity_monitor.quiet_period_secs = input.activity_quiet_period_secs.clamp(1, 300);
    current.activity_monitor.silence_timeout_secs =
        input.activity_silence_timeout_secs.clamp(1, 600);

    cm.save_settings(&current)
        .map_err(|e| format!("Failed to save settings: {e}"))?;
    Ok(load_settings_with_cm(cm))
}

/// Previews hosts found in `~/.ssh/config` via `rustconn-core`'s importer.
pub(crate) fn preview_ssh_config_import() -> Result<ImportPreviewDto, String> {
    let cm = ConfigManager::new().map_err(|e| format!("Config error: {e}"))?;
    let existing = cm.load_connections().unwrap_or_default();
    let existing_keys: HashSet<(String, String, u16)> = existing
        .iter()
        .map(|c| (c.name.to_lowercase(), c.host.to_lowercase(), c.port))
        .collect();

    let importer = SshConfigImporter::new();
    let result = importer
        .import()
        .map_err(|e| format!("SSH config import error: {e}"))?;

    let candidates = result
        .connections
        .into_iter()
        .map(|c| {
            let already_exists =
                existing_keys.contains(&(c.name.to_lowercase(), c.host.to_lowercase(), c.port));
            ImportCandidateDto {
                name: c.name,
                host: c.host,
                port: c.port,
                username: c.username,
                already_exists,
            }
        })
        .collect();

    Ok(ImportPreviewDto {
        source: "~/.ssh/config".to_string(),
        candidates,
        skipped_count: result.skipped.len(),
    })
}

/// Imports non-duplicate SSH hosts from `~/.ssh/config` into an "SSH Config Import" group.
pub(crate) fn apply_ssh_config_import() -> Result<ImportAppliedDto, String> {
    crate::importers::run_import_source("ssh_config_auto", None)
}

/// Serializable script DTO for the Snippets & Scripts sidebar panel
/// (`.sh`, `.py`, `.yml`/`.yaml` Ansible playbooks, etc.).
#[derive(Debug, Clone, Serialize)]
pub(crate) struct ScriptDto {
    pub(crate) id: String,
    pub(crate) kind: String,
    pub(crate) content: String,
    pub(crate) path: String,
}

/// Payload to create or update a user script in `<config_dir>/scripts/`.
#[derive(Debug, Clone, Deserialize)]
pub(crate) struct SaveScriptInput {
    pub(crate) id: String,
    pub(crate) content: String,
    /// The script is new: one that has this name already is not replaced.
    #[serde(default)]
    pub(crate) create: bool,
}

const BYTE_ORDER_MARK: char = '\u{feff}';

/// The text of a script as its file holds it.
///
/// The PowerShell of Windows takes a file without a byte-order mark for one in the code page of
/// the system, and garbles its accents. Elsewhere the mark would hide the first line of a script.
fn script_text(filename: &str, content: String, windows: bool) -> String {
    let powershell = Path::new(filename)
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("ps1"));
    if windows && powershell && !content.is_ascii() && !content.starts_with(BYTE_ORDER_MARK) {
        format!("{BYTE_ORDER_MARK}{content}")
    } else {
        content
    }
}

#[test]
fn powershell_scripts_with_accents_get_a_byte_order_mark_on_windows() {
    let text = |name, content: &str, windows| script_text(name, content.to_string(), windows);
    assert_eq!(text("a.ps1", "è", true), "\u{feff}è");
    assert_eq!(text("a.ps1", "\u{feff}è", true), "\u{feff}è");
    assert_eq!(text("a.ps1", "e", true), "e");
    assert_eq!(text("a.ps1", "è", false), "è");
    assert_eq!(text("a.py", "è", true), "è");
}

fn script_kind_for_path(path: &Path) -> Option<&'static str> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)?;
    match ext.as_str() {
        "sh" | "bash" | "zsh" => Some("bash"),
        "py" => Some("python"),
        "yml" | "yaml" => Some("ansible"),
        "ps1" | "rb" | "pl" => Some("script"),
        // Intentionally ignore internal rustconn `.rsc` automation files here.
        _ => None,
    }
}

pub(crate) fn validate_script_filename(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Script name cannot be empty".to_string());
    }
    if trimmed.starts_with('.')
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.contains("..")
    {
        return Err(
            "Invalid script name: must be a plain filename without path separators".to_string(),
        );
    }
    if !trimmed
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
    {
        return Err(
            "Invalid script name: use letters, digits, underscores, hyphens, and dots only"
                .to_string(),
        );
    }

    let filename = if Path::new(trimmed).extension().is_some() {
        trimmed.to_string()
    } else {
        format!("{trimmed}.sh")
    };

    if script_kind_for_path(Path::new(&filename)).is_none() {
        return Err(
            "Unsupported script extension (supported: .sh, .bash, .zsh, .py, .yml, .yaml, .ps1, .rb, .pl)"
                .to_string(),
        );
    }

    Ok(filename)
}

/// Lists all user scripts (`.sh`, `.py`, `.yml`/`.yaml`, etc.) from `<config_dir>/scripts/`.
pub(crate) fn load_scripts() -> Result<Vec<ScriptDto>, String> {
    let cm = ConfigManager::new().map_err(|e| format!("Config error: {e}"))?;
    Ok(load_scripts_with_cm(&cm))
}

pub(crate) fn load_scripts_with_cm(cm: &ConfigManager) -> Vec<ScriptDto> {
    let dir = cm.config_dir().join("scripts");
    let Ok(entries) = fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut scripts: Vec<ScriptDto> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let path = entry.path();
            if !path.is_file() {
                return None;
            }
            let name = path.file_name()?.to_str()?;
            if name.starts_with('.') {
                return None;
            }
            let kind = script_kind_for_path(&path)?;
            let content = fs::read_to_string(&path).ok()?;
            let content = content.trim_start_matches(BYTE_ORDER_MARK).to_string();
            Some(ScriptDto {
                id: name.to_string(),
                kind: kind.to_string(),
                content,
                path: path.display().to_string(),
            })
        })
        .collect();
    scripts.sort_by_key(|a| a.id.to_lowercase());
    scripts
}

/// Saves a user script (`.sh`, `.py`, `.yml`/`.yaml`, etc.) under `<config_dir>/scripts/`.
pub(crate) fn save_script(input: SaveScriptInput) -> Result<Vec<ScriptDto>, String> {
    let cm = ConfigManager::new().map_err(|e| format!("Config error: {e}"))?;
    save_script_with_cm(&cm, input)
}

pub(crate) fn save_script_with_cm(
    cm: &ConfigManager,
    input: SaveScriptInput,
) -> Result<Vec<ScriptDto>, String> {
    let filename = validate_script_filename(&input.id)?;
    let dir = cm.config_dir().join("scripts");
    fs::create_dir_all(&dir).map_err(|e| format!("Failed to create scripts directory: {e}"))?;
    let path = dir.join(&filename);
    let content = script_text(&filename, input.content, cfg!(windows));
    let mut options = fs::OpenOptions::new();
    if input.create {
        options.write(true).create_new(true);
    } else {
        options.write(true).create(true).truncate(true);
    }
    options
        .open(&path)
        .and_then(|mut file| std::io::Write::write_all(&mut file, content.as_bytes()))
        .map_err(|e| {
            if e.kind() == std::io::ErrorKind::AlreadyExists {
                format!("A script named '{filename}' already exists. Choose another name")
            } else {
                format!("Failed to save script '{filename}': {e}")
            }
        })?;

    #[cfg(unix)]
    if matches!(
        script_kind_for_path(&path),
        Some("bash" | "python" | "script")
    ) {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o755));
    }

    Ok(load_scripts_with_cm(cm))
}

/// Deletes a user script by filename.
pub(crate) fn delete_script(script_id: &str) -> Result<Vec<ScriptDto>, String> {
    let cm = ConfigManager::new().map_err(|e| format!("Config error: {e}"))?;
    delete_script_with_cm(&cm, script_id)
}

pub(crate) fn delete_script_with_cm(
    cm: &ConfigManager,
    script_id: &str,
) -> Result<Vec<ScriptDto>, String> {
    let filename = validate_script_filename(script_id)?;
    let path = cm.config_dir().join("scripts").join(&filename);
    if path.is_file() {
        fs::remove_file(&path).map_err(|e| format!("Failed to delete script '{filename}': {e}"))?;
    }
    Ok(load_scripts_with_cm(cm))
}
