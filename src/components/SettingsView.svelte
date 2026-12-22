<script lang="ts">
  import { onMount } from "svelte";
  import { getVersion } from "@tauri-apps/api/app";
  import { listTerminalThemes } from "../lib/api";
  import { store } from "../lib/stores.svelte";
  import type { HighlightRuleDto, SettingsDto } from "../lib/types";
  import NumberStepper from "./settings/NumberStepper.svelte";
  import SegmentedControl from "./settings/SegmentedControl.svelte";
  import SettingsClientsTools from "./settings/SettingsClientsTools.svelte";
  import SettingsNavIcon from "./settings/SettingsNavIcon.svelte";
  import SettingsOps from "./settings/SettingsOps.svelte";
  import SettingsSecretsAgent from "./settings/SettingsSecretsAgent.svelte";
  import SettingsShortcuts from "./settings/SettingsShortcuts.svelte";
  import ToggleSwitch from "./settings/ToggleSwitch.svelte";

  type SectionId =
    | "appearance"
    | "window"
    | "shortcuts"
    | "terminal"
    | "behavior"
    | "shell"
    | "clients"
    | "network"
    | "secrets"
    | "monitoring"
    | "sync"
    | "backup";

  interface NavItem {
    id: SectionId;
    label: string;
    keywords: string;
  }

  const NAV_ITEMS: NavItem[] = [
    {
      id: "appearance",
      label: "Appearance",
      keywords:
        "theme light dark system language rendering gpu cairo sidebar width drag row spacing text size compact toolbar hover position",
    },
    {
      id: "window",
      label: "Window & Tabs",
      keywords:
        "window remember size title hierarchy breadcrumb tab management directional close confirm split pane labels hover startup welcome session restore system tray double click auto hide tunnel browser",
    },
    {
      id: "shortcuts",
      label: "Shortcuts",
      keywords:
        "keyboard shortcuts keybindings passthrough capture remote desktop alt tab super application connections navigation terminal split view",
    },
    {
      id: "terminal",
      label: "Terminal",
      keywords:
        "font family monospace size theme colors custom cursor shape block ibeam underline blink scrolling history scrollback reconnect output scrollbar",
    },
    {
      id: "behavior",
      label: "Behavior",
      keywords:
        "mouse selection copy right click paste menu capture wheel pageup pagedown clipboard osc 52 multiline paste hyperlinks hide pointer bell sftp mc clean exit option meta",
    },
    {
      id: "shell",
      label: "Local Shell & Logs",
      keywords:
        "local shell command bash fish zsh session logging retention timestamps diagnostics debug highlight rules regex error warning critical fatal",
    },
    {
      id: "clients",
      label: "Clients & Tools",
      keywords:
        "clients tools binaries ssh rdp vnc spice waypipe telnet sftp mosh zero trust aws ssm tailscale cloudflare gcloud azure teleport boundary hoop kubectl container openh264 codec h264",
    },
    {
      id: "network",
      label: "Network & Proxy",
      keywords: "network proxy jump host proxyjump bastion socks port check timeout pre-connect",
    },
    {
      id: "secrets",
      label: "Secrets & SSH Agent",
      keywords:
        "secrets vault password keychain libsecret encrypted file keepass kdbx bitwarden 1password pass passbolt proton ssh agent socket loaded keys id_ed25519 id_rsa",
    },
    {
      id: "monitoring",
      label: "Monitoring",
      keywords:
        "monitoring metrics cpu memory disk network throughput load average system info polling interval overrides activity monitor quiet silence timeout",
    },
    {
      id: "sync",
      label: "Cloud Sync",
      keywords: "cloud sync directory device name synced groups available simple sync auto import rcn",
    },
    {
      id: "backup",
      label: "Backup & Restore",
      keywords: "backup restore archive zip export import danger zone factory reset defaults",
    },
  ];

  const FONT_PRESETS = [
    "Monospace",
    "SF Mono",
    "JetBrains Mono",
    "Fira Code",
    "Menlo",
    "Consolas",
    "Cascadia Code",
  ];

  let activeSection = $state<SectionId>("appearance");
  let searchQuery = $state("");
  let draft = $state<SettingsDto>({ ...store.settings });
  let saveState = $state<"idle" | "saving" | "saved">("idle");
  let terminalThemes = $state<string[]>(["Follow System", "Dark", "Light"]);
  let appVersion = $state("…");

  // Expandable sub-panels in Local Shell & Logs
  let sessionLoggingOpen = $state(false);
  let debugLoggingOpen = $state(false);
  let addingRule = $state(false);
  let newRuleName = $state("");
  let newRulePattern = $state("");
  let newRuleFg = $state("#f87171");

  let savedBadgeTimer: ReturnType<typeof setTimeout> | null = null;
  let syncedVersion = "";

  $effect(() => {
    const incoming = JSON.stringify(store.settings);
    if (incoming !== syncedVersion) {
      syncedVersion = incoming;
      draft = { ...store.settings, highlight_rules: [...store.settings.highlight_rules] };
    }
  });

  onMount(() => {
    void listTerminalThemes().then((themes) => {
      if (themes.length > 0) terminalThemes = themes;
    });
    void getVersion()
      .then((v) => {
        appVersion = v;
      })
      .catch(() => {
        appVersion = "dev";
      });
  });

  const filteredNav = $derived.by(() => {
    const q = searchQuery.trim().toLowerCase();
    if (!q) return NAV_ITEMS;
    return NAV_ITEMS.filter(
      (item) => item.label.toLowerCase().includes(q) || item.keywords.includes(q),
    );
  });

  $effect(() => {
    if (
      filteredNav.length > 0 &&
      !filteredNav.some((item) => item.id === activeSection)
    ) {
      activeSection = filteredNav[0].id;
    }
  });

  const sshConnections = $derived(
    store.connections.filter((c) => c.protocol.toLowerCase() === "ssh"),
  );

  const fontOptions = $derived.by(() => {
    const current = draft.terminal_font_family.trim();
    if (current && !FONT_PRESETS.includes(current)) {
      return [current, ...FONT_PRESETS];
    }
    return FONT_PRESETS;
  });

  async function commitSettings(): Promise<void> {
    saveState = "saving";
    const payload: SettingsDto = {
      ...draft,
      network_proxy_jump: draft.network_proxy_jump?.trim() || null,
      network_jump_host_id: draft.network_jump_host_id?.trim() || null,
      ssh_agent_socket: draft.ssh_agent_socket?.trim() || null,
      sync_dir: draft.sync_dir?.trim() || null,
    };
    const ok = await store.persistSettings(payload, true);
    if (ok) {
      syncedVersion = JSON.stringify(store.settings);
      saveState = "saved";
      if (savedBadgeTimer) clearTimeout(savedBadgeTimer);
      savedBadgeTimer = setTimeout(() => {
        saveState = "idle";
      }, 1600);
    } else {
      saveState = "idle";
    }
  }

  function addHighlightRule(): void {
    const name = newRuleName.trim();
    const pattern = newRulePattern.trim();
    if (!name || !pattern) return;
    const rule: HighlightRuleDto = {
      id: crypto.randomUUID ? crypto.randomUUID() : String(Date.now()),
      name,
      pattern,
      foreground_color: newRuleFg || null,
      background_color: null,
      enabled: true,
    };
    draft = { ...draft, highlight_rules: [...draft.highlight_rules, rule] };
    newRuleName = "";
    newRulePattern = "";
    addingRule = false;
    void commitSettings();
  }

  function removeHighlightRule(id: string): void {
    draft = {
      ...draft,
      highlight_rules: draft.highlight_rules.filter((r) => r.id !== id),
    };
    void commitSettings();
  }

  function toggleHighlightRule(id: string, enabled: boolean): void {
    draft = {
      ...draft,
      highlight_rules: draft.highlight_rules.map((r) =>
        r.id === id ? { ...r, enabled } : r,
      ),
    };
    void commitSettings();
  }

  async function copyDebugCommand(): Promise<void> {
    const cmd = "RUST_LOG=debug nook";
    try {
      await navigator.clipboard.writeText(cmd);
      store.showToast("Debug launch command copied");
    } catch {
      store.showToast("Unable to copy command", "error");
    }
  }
</script>

<section class="settings-root">
  <aside class="settings-sidebar">
    <div class="sidebar-top">
      <div class="search-box">
        <svg class="search-ico" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.4">
          <circle cx="7.2" cy="7.2" r="4.6" />
          <path d="m10.7 10.7 3 3" stroke-linecap="round" />
        </svg>
        <input
          type="text"
          placeholder="Search settings..."
          bind:value={searchQuery}
          aria-label="Search settings"
        />
        {#if searchQuery}
          <button
            type="button"
            class="clear-search"
            aria-label="Clear search"
            onclick={() => (searchQuery = "")}
          >
            ×
          </button>
        {/if}
      </div>

      <nav class="nav-list" aria-label="Settings sections">
        {#each filteredNav as item (item.id)}
          <button
            type="button"
            class={["nav-item", activeSection === item.id && "active"]}
            onclick={() => (activeSection = item.id)}
          >
            <SettingsNavIcon id={item.id} />
            <span>{item.label}</span>
          </button>
        {/each}
        {#if filteredNav.length === 0}
          <div class="nav-empty">No matching settings</div>
        {/if}
      </nav>
    </div>

    <div class="sidebar-footer">
      <span>Version {appVersion}</span>
    </div>
  </aside>

  <div class="settings-main">
    <div class="settings-inner">
      {#if saveState !== "idle"}
        <div class={["save-indicator", saveState === "saved" && "saved"]}>
          {saveState === "saving" ? "Saving…" : "✓ Saved"}
        </div>
      {/if}

      {#if activeSection === "appearance"}
        <div class="sec-head">
          <div>
            <h3>Appearance</h3>
            <p class="sec-sub">Application theme, language, density, and toolbar behavior</p>
          </div>
        </div>

        <div class="s-card">
          <div class="s-card-title">Theme &amp; Language</div>

          <div class="s-row">
            <div class="s-meta">
              <strong>Theme</strong>
            </div>
            <SegmentedControl
              bind:value={draft.ui_color_scheme}
              options={[
                { value: "system", label: "System" },
                { value: "light", label: "Light" },
                { value: "dark", label: "Dark" },
              ]}
              onchange={() => void commitSettings()}
            />
          </div>

          <div class="s-row">
            <div class="s-meta">
              <strong>Language</strong>
              <span>Restart required to apply</span>
            </div>
            <select
              class="s-select"
              bind:value={draft.ui_language}
              onchange={() => void commitSettings()}
            >
              <option value="system">System Default</option>
              <option value="en">English</option>
              <option value="it">Italiano</option>
              <option value="de">Deutsch</option>
              <option value="fr">Français</option>
              <option value="es">Español</option>
              <option value="uk">Українська</option>
              <option value="pl">Polski</option>
              <option value="pt">Português</option>
            </select>
          </div>

          <div class="s-row">
            <div class="s-meta">
              <strong>Rendering</strong>
              <span>Restart required to apply</span>
            </div>
            <select
              class="s-select"
              bind:value={draft.ui_renderer}
              onchange={() => void commitSettings()}
            >
              <option value="auto">Automatic</option>
              <option value="gpu">Hardware (GPU)</option>
              <option value="software">Software (Cairo)</option>
            </select>
          </div>
        </div>

        <div class="s-card">
          <div class="s-card-title">Sidebar Layout</div>

          <div class="s-row">
            <div class="s-meta">
              <strong>Sidebar width</strong>
              <span>Width of the connection sidebar in pixels</span>
            </div>
            <NumberStepper
              bind:value={draft.ui_sidebar_width}
              min={180}
              max={500}
              step={8}
              onchange={() => void commitSettings()}
            />
          </div>

          <div class="s-row">
            <div class="s-meta">
              <strong>Resize sidebar by dragging</strong>
              <span>Drag the sidebar's edge to change the width above</span>
            </div>
            <ToggleSwitch
              bind:checked={draft.ui_sidebar_drag_resize}
              ariaLabel="Resize sidebar by dragging"
              onchange={() => void commitSettings()}
            />
          </div>

          <div class="s-row">
            <div class="s-meta">
              <strong>Sidebar row spacing</strong>
              <span>Vertical space above and below each connection row</span>
            </div>
            <NumberStepper
              bind:value={draft.ui_sidebar_row_margin}
              min={0}
              max={12}
              onchange={() => void commitSettings()}
            />
          </div>

          <div class="s-row">
            <div class="s-meta">
              <strong>Sidebar text size</strong>
            </div>
            <select
              class="s-select"
              bind:value={draft.ui_sidebar_font_size}
              onchange={() => void commitSettings()}
            >
              <option value="small">Small</option>
              <option value="medium">Medium</option>
              <option value="large">Large</option>
            </select>
          </div>
        </div>

        <div class="s-card">
          <div class="s-card-title">Density &amp; Interface</div>

          <div class="s-row">
            <div class="s-meta">
              <strong>Compact interface</strong>
              <span>Reduce header bar, tab bar, and toolbar height for a denser layout</span>
            </div>
            <ToggleSwitch
              bind:checked={draft.ui_compact_ui}
              ariaLabel="Compact interface"
              onchange={() => void commitSettings()}
            />
          </div>

          <div class="s-row">
            <div class="s-meta">
              <strong>Compact automatically on small windows</strong>
              <span>Engage compact chrome automatically when window size is reduced</span>
            </div>
            <ToggleSwitch
              bind:checked={draft.ui_compact_auto}
              ariaLabel="Compact automatically on small windows"
              onchange={() => void commitSettings()}
            />
          </div>
        </div>

        <div class="s-card">
          <div class="s-card-title">Remote Floating Toolbar</div>

          <div class="s-row">
            <div class="s-meta">
              <strong>Open session toolbar on hover</strong>
              <span>Reveal the floating viewer toolbar from its handle on top</span>
            </div>
            <ToggleSwitch
              bind:checked={draft.ui_reveal_session_toolbar_on_hover}
              ariaLabel="Open session toolbar on hover"
              onchange={() => void commitSettings()}
            />
          </div>

          <div class="s-row">
            <div class="s-meta">
              <strong>Session toolbar position</strong>
            </div>
            <select
              class="s-select"
              bind:value={draft.ui_session_toolbar_position}
              onchange={() => void commitSettings()}
            >
              <option value="top_centre">Top centre</option>
              <option value="top_left">Top left</option>
              <option value="top_right">Top right</option>
              <option value="bottom_centre">Bottom centre</option>
              <option value="bottom_left">Bottom left</option>
              <option value="bottom_right">Bottom right</option>
            </select>
          </div>
        </div>
      {:else if activeSection === "window"}
        <div class="sec-head">
          <div>
            <h3>Window &amp; Tabs</h3>
            <p class="sec-sub">Manage window behavior, tab handling, and startup preferences</p>
          </div>
        </div>

        <div class="s-card">
          <div class="s-card-title">Window Behavior</div>

          <div class="s-row">
            <div class="s-meta">
              <strong>Remember size</strong>
              <span>Restore window geometry on startup</span>
            </div>
            <ToggleSwitch
              bind:checked={draft.ui_remember_window_geometry}
              ariaLabel="Remember size"
              onchange={() => void commitSettings()}
            />
          </div>

          <div class="s-row">
            <div class="s-meta">
              <strong>Show connection in window title</strong>
              <span>Append the active connection name to the window title</span>
            </div>
            <ToggleSwitch
              bind:checked={draft.ui_window_title_shows_connection}
              ariaLabel="Show connection in window title"
              onchange={() => void commitSettings()}
            />
          </div>

          <div class="s-row">
            <div class="s-meta">
              <strong>Show hierarchy path in header</strong>
              <span>Show groups containing the active connection below window title</span>
            </div>
            <ToggleSwitch
              bind:checked={draft.ui_window_title_shows_path}
              ariaLabel="Show hierarchy path in header"
              onchange={() => void commitSettings()}
            />
          </div>

          <div class="s-row">
            <div class="s-meta">
              <strong>Double-click always opens new session</strong>
              <span>Start a second session instead of focusing an already-open tab</span>
            </div>
            <ToggleSwitch
              bind:checked={draft.ui_double_click_opens_new_session}
              ariaLabel="Double-click opens new session"
              onchange={() => void commitSettings()}
            />
          </div>

          <div class="s-row">
            <div class="s-meta">
              <strong>Auto-hide sidebar on connect</strong>
              <span>Collapse the sidebar when opening a session and reveal it when all close</span>
            </div>
            <ToggleSwitch
              bind:checked={draft.ui_auto_hide_sidebar_on_connect}
              ariaLabel="Auto-hide sidebar on connect"
              onchange={() => void commitSettings()}
            />
          </div>
        </div>

        <div class="s-card">
          <div class="s-card-title">Tab Management</div>

          <div class="s-row">
            <div class="s-meta">
              <strong>Tab Title</strong>
              <span>How tabs name a connection</span>
            </div>
            <select
              class="s-select"
              bind:value={draft.ui_tab_title_format}
              onchange={() => void commitSettings()}
            >
              <option value="connection_name">Connection name only</option>
              <option value="parent_folder">Parent folder / Name</option>
              <option value="folder_path">Folder path / Name</option>
              <option value="host">Name / Host</option>
            </select>
          </div>

          <div class="s-row">
            <div class="s-meta">
              <strong>Show directional tab-close items</strong>
              <span>Add 'Close to the Left' and 'Close to the Right' to menu</span>
            </div>
            <ToggleSwitch
              bind:checked={draft.ui_show_directional_tab_close}
              ariaLabel="Show directional tab-close items"
              onchange={() => void commitSettings()}
            />
          </div>

          <div class="s-row">
            <div class="s-meta">
              <strong>Confirm before closing a connected tab</strong>
              <span>Ask first when closing a tab with a live session</span>
            </div>
            <ToggleSwitch
              bind:checked={draft.ui_confirm_close_connected_tab}
              ariaLabel="Confirm before closing a connected tab"
              onchange={() => void commitSettings()}
            />
          </div>
        </div>

        <div class="s-card">
          <div class="s-card-title">Pane Splits</div>

          <div class="s-row">
            <div class="s-meta">
              <strong>Show connection name in split panes</strong>
              <span>Display a compact header with connection name in split-view</span>
            </div>
            <ToggleSwitch
              bind:checked={draft.ui_show_split_pane_labels}
              ariaLabel="Show connection name in split panes"
              onchange={() => void commitSettings()}
            />
          </div>

          <div class="s-row">
            <div class="s-meta">
              <strong>Hide hover controls in split panes</strong>
              <span>Hide the reveal arrow with close/detach/reconnect buttons</span>
            </div>
            <ToggleSwitch
              bind:checked={draft.ui_hide_split_pane_hover_controls}
              ariaLabel="Hide hover controls in split panes"
              onchange={() => void commitSettings()}
            />
          </div>
        </div>

        <div class="s-card">
          <div class="s-card-title">Startup</div>

          <div class="s-row">
            <div class="s-meta">
              <strong>On startup</strong>
              <span>Action to perform when the application starts</span>
            </div>
            <select
              class="s-select"
              bind:value={draft.ui_startup_action}
              onchange={() => void commitSettings()}
            >
              <option value="none">Do Nothing</option>
              <option value="local_shell">Open Local Shell</option>
            </select>
          </div>

          <div class="s-row">
            <div class="s-meta">
              <strong>Show Welcome tab</strong>
              <span>Display Welcome tab when no session opens at startup</span>
            </div>
            <ToggleSwitch
              bind:checked={draft.ui_show_welcome_on_startup}
              ariaLabel="Show Welcome tab"
              onchange={() => void commitSettings()}
            />
          </div>

          <div class="s-row">
            <div class="s-meta">
              <strong>Session Restore</strong>
              <span>Restore previous connections on startup</span>
            </div>
            <ToggleSwitch
              bind:checked={draft.ui_session_restore_enabled}
              ariaLabel="Session Restore"
              onchange={() => void commitSettings()}
            />
          </div>

          <div class="s-row">
            <div class="s-meta">
              <strong>System Tray</strong>
              <span>Restart required to apply</span>
            </div>
            <ToggleSwitch
              bind:checked={draft.ui_enable_tray_icon}
              ariaLabel="System Tray"
              onchange={() => void commitSettings()}
            />
          </div>

          <div class="s-row">
            <div class="s-meta">
              <strong>Minimize to tray on close</strong>
              <span>Keep Nook running in the tray when closing the main window</span>
            </div>
            <ToggleSwitch
              bind:checked={draft.ui_minimize_to_tray}
              ariaLabel="Minimize to tray"
              onchange={() => void commitSettings()}
            />
          </div>
        </div>

        <div class="s-card">
          <div class="s-card-title">Tunnelled Browser</div>

          <div class="s-row">
            <div class="s-meta">
              <strong>Open tunnelled browser embedded</strong>
              <span>Launch SSH-tunnelled browser tabs inside Nook instead of an external browser</span>
            </div>
            <ToggleSwitch
              bind:checked={draft.ui_open_tunnelled_browser_in_embedded}
              ariaLabel="Open tunnelled browser embedded"
              onchange={() => void commitSettings()}
            />
          </div>

          <div class="s-row">
            <div class="s-meta">
              <strong>Start URL</strong>
              <span>Default landing page opened when testing a SOCKS tunnel</span>
            </div>
            <input
              type="text"
              class="s-input"
              bind:value={draft.ui_tunnel_browser_start_url}
              onblur={() => void commitSettings()}
            />
          </div>
        </div>
      {:else if activeSection === "shortcuts"}
        <SettingsShortcuts bind:draft oncommit={() => void commitSettings()} />
      {:else if activeSection === "terminal"}
        <div class="sec-head">
          <div>
            <h3>Terminal</h3>
            <p class="sec-sub">Appearance, cursor behavior, and scrollback history</p>
          </div>
        </div>

        <div class="s-card">
          <div class="s-card-title">Font &amp; Colors</div>

          <div class="s-row">
            <div class="s-meta">
              <strong>Family</strong>
            </div>
            <select
              class="s-select"
              bind:value={draft.terminal_font_family}
              onchange={() => void commitSettings()}
            >
              {#each fontOptions as font (font)}
                <option value={font}>{font}</option>
              {/each}
            </select>
          </div>

          <div class="s-row">
            <div class="s-meta">
              <strong>Size</strong>
            </div>
            <NumberStepper
              bind:value={draft.terminal_font_size}
              min={9}
              max={28}
              onchange={() => void commitSettings()}
            />
          </div>

          <div class="s-row">
            <div class="s-meta">
              <strong>Theme</strong>
            </div>
            <select
              class="s-select"
              bind:value={draft.terminal_color_theme}
              onchange={() => void commitSettings()}
            >
              {#each terminalThemes as theme (theme)}
                <option value={theme}>{theme}</option>
              {/each}
            </select>
          </div>
        </div>

        <div class="s-card">
          <div class="s-card-title">Cursor</div>

          <div class="s-row">
            <div class="s-meta">
              <strong>Shape</strong>
            </div>
            <SegmentedControl
              bind:value={draft.terminal_cursor_shape}
              options={[
                { value: "Block", label: "Block" },
                { value: "IBeam", label: "IBeam" },
                { value: "Underline", label: "Underline" },
              ]}
              onchange={() => void commitSettings()}
            />
          </div>

          <div class="s-row">
            <div class="s-meta">
              <strong>Blink</strong>
            </div>
            <SegmentedControl
              bind:value={draft.terminal_cursor_blink}
              options={[
                { value: "On", label: "On" },
                { value: "Off", label: "Off" },
                { value: "System", label: "System" },
              ]}
              onchange={() => void commitSettings()}
            />
          </div>
        </div>

        <div class="s-card">
          <div class="s-card-title">Scrolling</div>

          <div class="s-row">
            <div class="s-meta">
              <strong>History</strong>
              <span>Number of lines to keep in scrollback</span>
            </div>
            <NumberStepper
              bind:value={draft.terminal_scrollback_lines}
              min={500}
              max={100000}
              step={500}
              formatThousands={true}
              onchange={() => void commitSettings()}
            />
          </div>

          <div class="s-row">
            <div class="s-meta">
              <strong>Keep on reconnect</strong>
              <span>Preserve terminal output when a session reconnects</span>
            </div>
            <ToggleSwitch
              bind:checked={draft.terminal_keep_history_on_reconnect}
              ariaLabel="Keep on reconnect"
              onchange={() => void commitSettings()}
            />
          </div>

          <div class="s-row">
            <div class="s-meta">
              <strong>Scroll on output</strong>
              <span>Scroll to the bottom when new output is received</span>
            </div>
            <ToggleSwitch
              bind:checked={draft.terminal_scroll_on_output}
              ariaLabel="Scroll on output"
              onchange={() => void commitSettings()}
            />
          </div>

          <div class="s-row">
            <div class="s-meta">
              <strong>Scroll on keystroke</strong>
              <span>Jump back to the prompt when typing</span>
            </div>
            <ToggleSwitch
              bind:checked={draft.terminal_scroll_on_keystroke}
              ariaLabel="Scroll on keystroke"
              onchange={() => void commitSettings()}
            />
          </div>

          <div class="s-row">
            <div class="s-meta">
              <strong>Show scrollbar</strong>
              <span>Display a vertical scrollbar alongside terminal sessions</span>
            </div>
            <ToggleSwitch
              bind:checked={draft.terminal_show_scrollbar}
              ariaLabel="Show scrollbar"
              onchange={() => void commitSettings()}
            />
          </div>
        </div>
      {:else if activeSection === "behavior"}
        <div class="sec-head">
          <div>
            <h3>Behavior</h3>
            <p class="sec-sub">Mouse interaction, clipboard, and terminal rules</p>
          </div>
        </div>

        <div class="s-card">
          <div class="s-card-title">Mouse &amp; Selection</div>

          <div class="s-row">
            <div class="s-meta">
              <strong>Copy on select</strong>
              <span>Automatically copy selected text to clipboard</span>
            </div>
            <ToggleSwitch
              bind:checked={draft.terminal_copy_on_select}
              ariaLabel="Copy on select"
              onchange={() => void commitSettings()}
            />
          </div>

          <div class="s-row">
            <div class="s-meta">
              <strong>Right-click pastes</strong>
              <span>Paste the clipboard on right-click instead of showing the menu</span>
            </div>
            <ToggleSwitch
              bind:checked={draft.terminal_right_click_pastes}
              ariaLabel="Right-click pastes"
              onchange={() => void commitSettings()}
            />
          </div>

          <div class="s-row">
            <div class="s-meta">
              <strong>Right-click always shows the menu</strong>
              <span>Open the context menu on right-click even when the program captures mouse events</span>
            </div>
            <ToggleSwitch
              bind:checked={draft.terminal_right_click_menu_when_captured}
              ariaLabel="Right-click always shows the menu"
              onchange={() => void commitSettings()}
            />
          </div>

          <div class="s-row">
            <div class="s-meta">
              <strong>Apps cannot capture the mouse</strong>
              <span>Keep drag selection, right-click and scrolling with the terminal instead of the program</span>
            </div>
            <ToggleSwitch
              bind:checked={draft.terminal_disable_app_mouse_capture}
              ariaLabel="Apps cannot capture the mouse"
              onchange={() => void commitSettings()}
            />
          </div>

          <div class="s-row">
            <div class="s-meta">
              <strong>Wheel sends PageUp/PageDown</strong>
              <span>On full-screen programs, send page keys instead of arrow keys</span>
            </div>
            <ToggleSwitch
              bind:checked={draft.terminal_wheel_pages_on_alt_screen}
              ariaLabel="Wheel sends PageUp/PageDown"
              onchange={() => void commitSettings()}
            />
          </div>
        </div>

        <div class="s-card">
          <div class="s-card-title">Clipboard &amp; Safety</div>

          <div class="s-row">
            <div class="s-meta">
              <strong>Remote clipboard (OSC 52)</strong>
              <span>Let a remote program put text on the local clipboard</span>
            </div>
            <ToggleSwitch
              bind:checked={draft.terminal_allow_osc52_clipboard}
              ariaLabel="Remote clipboard (OSC 52)"
              onchange={() => void commitSettings()}
            />
          </div>

          <div class="s-row">
            <div class="s-meta">
              <strong>Confirm multi-line paste</strong>
              <span>Show a preview and ask before pasting text that spans multiple lines</span>
            </div>
            <ToggleSwitch
              bind:checked={draft.terminal_confirm_multiline_paste}
              ariaLabel="Confirm multi-line paste"
              onchange={() => void commitSettings()}
            />
          </div>
        </div>

        <div class="s-card">
          <div class="s-card-title">Terminal Features</div>

          <div class="s-row">
            <div class="s-meta">
              <strong>Hyperlinks</strong>
              <span>Allow clickable URLs in terminal</span>
            </div>
            <ToggleSwitch
              bind:checked={draft.terminal_allow_hyperlinks}
              ariaLabel="Hyperlinks"
              onchange={() => void commitSettings()}
            />
          </div>

          <div class="s-row">
            <div class="s-meta">
              <strong>Hide pointer</strong>
              <span>Hide mouse cursor when typing</span>
            </div>
            <ToggleSwitch
              bind:checked={draft.terminal_mouse_autohide}
              ariaLabel="Hide pointer"
              onchange={() => void commitSettings()}
            />
          </div>

          <div class="s-row">
            <div class="s-meta">
              <strong>Bell</strong>
              <span>Play sound on terminal bell</span>
            </div>
            <ToggleSwitch
              bind:checked={draft.terminal_audible_bell}
              ariaLabel="Bell"
              onchange={() => void commitSettings()}
            />
          </div>
        </div>

        <div class="s-card">
          <div class="s-card-title">Integration &amp; Session</div>

          <div class="s-row">
            <div class="s-meta">
              <strong>SFTP via mc</strong>
              <span>Open SFTP in Midnight Commander (local shell tab)</span>
            </div>
            <ToggleSwitch
              bind:checked={draft.terminal_sftp_use_mc}
              ariaLabel="SFTP via mc"
              onchange={() => void commitSettings()}
            />
          </div>

          <div class="s-row">
            <div class="s-meta">
              <strong>Close tab on clean exit</strong>
              <span>Automatically close the tab when the session exits normally</span>
            </div>
            <ToggleSwitch
              bind:checked={draft.terminal_close_on_clean_exit}
              ariaLabel="Close tab on clean exit"
              onchange={() => void commitSettings()}
            />
          </div>

          <div class="s-row">
            <div class="s-meta">
              <strong>Option as Meta key</strong>
              <span>Send Escape prefix instead of composed characters (for vim/emacs)</span>
            </div>
            <ToggleSwitch
              bind:checked={draft.terminal_option_is_meta}
              ariaLabel="Option as Meta key"
              onchange={() => void commitSettings()}
            />
          </div>
        </div>
      {:else if activeSection === "shell"}
        <div class="sec-head">
          <div>
            <h3>Local Shell &amp; Logs</h3>
            <p class="sec-sub">Custom shell command, session logging, and regex highlights</p>
          </div>
        </div>

        <div class="s-card">
          <div class="s-card-title">Local Shell</div>
          <p class="s-card-desc">Custom command for the local shell tab</p>

          <div class="s-row">
            <div class="s-meta">
              <strong>Command</strong>
              <span>e.g. fish, bash --norc, neofetch &amp;&amp; bash</span>
            </div>
            <input
              type="text"
              class="s-input"
              placeholder="Default system shell"
              bind:value={draft.terminal_local_shell_command}
              onblur={() => void commitSettings()}
            />
          </div>

          <button
            type="button"
            class="s-row-btn"
            onclick={() => (sessionLoggingOpen = !sessionLoggingOpen)}
          >
            <div class="s-meta">
              <strong>Session Logging</strong>
              <span>Configure session log persistence and content</span>
            </div>
            <span class="chev">{sessionLoggingOpen ? "⌄" : "›"}</span>
          </button>

          {#if sessionLoggingOpen}
            <div class="nested-block">
              <div class="s-row">
                <div class="s-meta">
                  <strong>Enable session logging</strong>
                  <span>Record terminal activity to log files</span>
                </div>
                <ToggleSwitch
                  bind:checked={draft.logging_enabled}
                  ariaLabel="Enable session logging"
                  onchange={() => void commitSettings()}
                />
              </div>

              <div class="s-row">
                <div class="s-meta">
                  <strong>Log directory</strong>
                  <span>Relative to config dir or absolute path</span>
                </div>
                <input
                  type="text"
                  class="s-input"
                  bind:value={draft.logging_directory}
                  onblur={() => void commitSettings()}
                />
              </div>

              <div class="s-row">
                <div class="s-meta">
                  <strong>Retention (days)</strong>
                </div>
                <NumberStepper
                  bind:value={draft.logging_retention_days}
                  min={1}
                  max={365}
                  onchange={() => void commitSettings()}
                />
              </div>

              <div class="s-row">
                <div class="s-meta">
                  <strong>Log timestamps</strong>
                  <span>Prepend ISO timestamps to session log lines</span>
                </div>
                <ToggleSwitch
                  bind:checked={draft.terminal_log_timestamps}
                  ariaLabel="Log timestamps"
                  onchange={() => void commitSettings()}
                />
              </div>

              <div class="s-row">
                <div class="s-meta"><strong>Log user input</strong></div>
                <ToggleSwitch
                  bind:checked={draft.logging_log_input}
                  ariaLabel="Log user input"
                  onchange={() => void commitSettings()}
                />
              </div>

              <div class="s-row">
                <div class="s-meta"><strong>Log full terminal output</strong></div>
                <ToggleSwitch
                  bind:checked={draft.logging_log_output}
                  ariaLabel="Log full terminal output"
                  onchange={() => void commitSettings()}
                />
              </div>
            </div>
          {/if}
        </div>

        <div class="s-card">
          <div class="s-card-title">Diagnostics</div>
          <button
            type="button"
            class="s-row-btn"
            onclick={() => (debugLoggingOpen = !debugLoggingOpen)}
          >
            <div class="s-meta">
              <strong>Debug Logging</strong>
              <span>Shows a command that enables debug logging after a restart</span>
            </div>
            <span class="chev">{debugLoggingOpen ? "⌄" : "›"}</span>
          </button>

          {#if debugLoggingOpen}
            <div class="nested-block diag-block">
              <div class="diag-row">
                <code>RUST_LOG=debug nook</code>
                <button type="button" class="s-btn-subtle" onclick={() => void copyDebugCommand()}>
                  Copy
                </button>
              </div>
              <div class="diag-meta">
                Config dir: <code>{draft.config_dir || "(default)"}</code>
              </div>
            </div>
          {/if}
        </div>

        <div class="s-card">
          <div class="s-card-header-bar">
            <div>
              <div class="s-card-title no-pad">Highlight Rules</div>
              <p class="s-card-desc no-pad">Global regex-based text highlighting rules</p>
            </div>
            <button
              type="button"
              class="s-btn-subtle"
              onclick={() => (addingRule = !addingRule)}
            >
              + Add Rule
            </button>
          </div>

          <div class="s-row">
            <div class="s-meta">
              <strong>Highlight ERROR, WARNING, CRITICAL and FATAL</strong>
              <span>Built-in rules that colour common log levels. Turn off to use only your own rules.</span>
            </div>
            <ToggleSwitch
              bind:checked={draft.highlight_builtin_enabled}
              ariaLabel="Built-in log level highlights"
              onchange={() => void commitSettings()}
            />
          </div>

          {#if addingRule}
            <div class="rule-editor">
              <input
                type="text"
                class="s-input rule-field"
                placeholder="Rule name (e.g. Timeout)"
                bind:value={newRuleName}
              />
              <input
                type="text"
                class="s-input rule-field"
                placeholder="Regex (e.g. (?i)timeout|refused)"
                bind:value={newRulePattern}
              />
              <input type="color" class="color-pick" bind:value={newRuleFg} title="Text color" />
              <button
                type="button"
                class="s-btn-primary"
                disabled={!newRuleName.trim() || !newRulePattern.trim()}
                onclick={addHighlightRule}
              >
                Add
              </button>
            </div>
          {/if}

          {#if draft.highlight_rules.length === 0}
            <div class="rules-empty">No highlight rules</div>
          {:else}
            {#each draft.highlight_rules as rule (rule.id)}
              <div class="s-row">
                <div class="s-meta">
                  <strong class="rule-name">
                    {#if rule.foreground_color}
                      <span class="rule-dot" style="background: {rule.foreground_color}"></span>
                    {/if}
                    {rule.name}
                  </strong>
                  <span class="mono-inline">{rule.pattern}</span>
                </div>
                <div class="rule-actions">
                  <ToggleSwitch
                    checked={rule.enabled}
                    ariaLabel={`Enable ${rule.name}`}
                    onchange={(val) => toggleHighlightRule(rule.id, val)}
                  />
                  <button
                    type="button"
                    class="s-btn-icon"
                    title="Delete rule"
                    onclick={() => removeHighlightRule(rule.id)}
                  >
                    ×
                  </button>
                </div>
              </div>
            {/each}
          {/if}
        </div>
      {:else if activeSection === "clients"}
        <SettingsClientsTools bind:draft oncommit={() => void commitSettings()} />
      {:else if activeSection === "network"}
        <div class="sec-head">
          <div>
            <h3>Network &amp; Proxy</h3>
            <p class="sec-sub">Global jump hosts and routing for inheriting connections</p>
          </div>
        </div>

        <div class="s-card">
          <div class="s-card-title">Network</div>

          <div class="s-row">
            <div class="s-meta">
              <strong>Global Jump Host</strong>
              <span>Reach every inheriting connection through this one</span>
            </div>
            <select
              class="s-select"
              value={draft.network_jump_host_id ?? ""}
              onchange={(e) => {
                draft.network_jump_host_id = e.currentTarget.value || null;
                void commitSettings();
              }}
            >
              <option value="">(None)</option>
              {#each sshConnections as conn (conn.id)}
                <option value={conn.id}>{conn.name} ({conn.host})</option>
              {/each}
            </select>
          </div>

          <div class="s-row">
            <div class="s-meta">
              <strong>Global ProxyJump</strong>
              <span>Direct ProxyJump configuration string or SSH directive</span>
            </div>
            <input
              type="text"
              class="s-input"
              placeholder="bastion@jump.example.com"
              value={draft.network_proxy_jump ?? ""}
              oninput={(e) => (draft.network_proxy_jump = e.currentTarget.value)}
              onblur={() => void commitSettings()}
            />
          </div>
        </div>

        <div class="s-card">
          <div class="s-card-title">Pre-Connect Checks</div>

          <div class="s-row">
            <div class="s-meta">
              <strong>Pre-connect TCP port check</strong>
              <span>Verify target host reachability before spawning remote clients</span>
            </div>
            <ToggleSwitch
              bind:checked={draft.pre_connect_port_check}
              ariaLabel="Pre-connect TCP port check"
              onchange={() => void commitSettings()}
            />
          </div>

          <div class="s-row">
            <div class="s-meta">
              <strong>Port check timeout (seconds)</strong>
              <span>Maximum time to wait for the TCP probe before failing</span>
            </div>
            <NumberStepper
              bind:value={draft.port_check_timeout_secs}
              min={1}
              max={30}
              disabled={!draft.pre_connect_port_check}
              onchange={() => void commitSettings()}
            />
          </div>
        </div>
      {:else if activeSection === "secrets"}
        <SettingsSecretsAgent bind:draft oncommit={() => void commitSettings()} />
      {:else if activeSection === "monitoring"}
        <SettingsOps section="monitoring" bind:draft oncommit={() => void commitSettings()} />
      {:else if activeSection === "sync"}
        <SettingsOps section="sync" bind:draft oncommit={() => void commitSettings()} />
      {:else}
        <SettingsOps section="backup" bind:draft oncommit={() => void commitSettings()} />
      {/if}
    </div>
  </div>
</section>

<style>
  .settings-root {
    flex: 1;
    display: flex;
    min-height: 0;
    background: var(--bg-app);
    color: var(--text-primary);
  }

  .settings-sidebar {
    width: 232px;
    flex-shrink: 0;
    background: var(--bg-sidebar);
    border-right: 1px solid var(--border-subtle);
    display: flex;
    flex-direction: column;
    justify-content: space-between;
  }

  .sidebar-top {
    padding: 14px 10px 10px;
    display: flex;
    flex-direction: column;
    gap: 10px;
    overflow-y: auto;
    min-height: 0;
  }

  .search-box {
    position: relative;
    display: flex;
    align-items: center;
  }

  .search-ico {
    position: absolute;
    left: 10px;
    width: 14px;
    height: 14px;
    color: var(--text-muted);
    pointer-events: none;
  }

  .search-box input {
    width: 100%;
    height: 30px;
    padding: 0 26px 0 30px;
    border-radius: 7px;
    background: var(--bg-app);
    border: 1px solid var(--border-subtle);
    color: var(--text-primary);
    font-size: 12.5px;
    outline: none;
    transition: border-color 120ms ease;
  }

  .search-box input::placeholder {
    color: var(--text-muted);
  }

  .search-box input:focus {
    border-color: var(--accent-blue);
  }

  .clear-search {
    position: absolute;
    right: 6px;
    width: 18px;
    height: 18px;
    border-radius: 4px;
    color: var(--text-muted);
    display: flex;
    align-items: center;
    justify-content: center;
    font-size: 14px;
  }

  .clear-search:hover {
    color: var(--text-primary);
    background: var(--bg-hover);
  }

  .nav-list {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .nav-item {
    position: relative;
    display: flex;
    align-items: center;
    gap: 10px;
    height: 33px;
    padding: 0 11px;
    border-radius: 7px;
    color: var(--text-secondary);
    font-size: 13px;
    font-weight: 500;
    text-align: left;
    transition: background-color 120ms ease, color 120ms ease;
  }

  .nav-item:hover {
    background: var(--bg-hover);
    color: var(--text-primary);
  }

  .nav-item.active {
    background: rgba(47, 109, 246, 0.14);
    color: var(--text-primary);
  }

  .nav-item.active::before {
    content: "";
    position: absolute;
    left: 0;
    top: 5px;
    bottom: 5px;
    width: 3px;
    border-radius: 0 2px 2px 0;
    background: var(--accent-blue);
  }

  .nav-item.active :global(.nav-icon) {
    color: var(--accent-blue-hover);
  }

  .nav-empty {
    padding: 16px 10px;
    font-size: 12px;
    color: var(--text-muted);
    text-align: center;
  }

  .sidebar-footer {
    padding: 11px 14px;
    border-top: 1px solid var(--border-subtle);
    font-size: 11px;
    color: var(--text-muted);
    text-align: center;
  }

  .settings-main {
    flex: 1;
    overflow-y: auto;
    min-width: 0;
    padding: 24px 34px 40px;
  }

  .settings-inner {
    position: relative;
    max-width: 780px;
    margin: 0 auto;
  }

  .save-indicator {
    position: fixed;
    right: 28px;
    bottom: 22px;
    z-index: 30;
    padding: 5px 11px;
    border-radius: 999px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-strong);
    color: var(--text-secondary);
    font-size: 11.5px;
    font-weight: 500;
    pointer-events: none;
  }

  .save-indicator.saved {
    color: var(--status-green);
    border-color: rgba(56, 211, 153, 0.35);
  }

  /* Shared Settings card & row tokens scoped to .settings-root */
  .settings-root :global(.sec-head) {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 16px;
    margin-bottom: 18px;
  }

  .settings-root :global(.sec-head h3) {
    margin: 0;
    font-size: 19px;
    font-weight: 600;
    letter-spacing: -0.015em;
    color: var(--text-primary);
  }

  .settings-root :global(.sec-sub) {
    margin: 4px 0 0;
    font-size: 12.5px;
    color: var(--text-muted);
  }

  .settings-root :global(.s-card) {
    background: var(--bg-card);
    border: 1px solid var(--border-subtle);
    border-radius: 10px;
    margin-bottom: 16px;
    overflow: hidden;
  }

  .settings-root :global(.s-card-title) {
    font-size: 13px;
    font-weight: 600;
    color: var(--text-primary);
    padding: 13px 16px 4px;
  }

  .settings-root :global(.s-card-title.no-pad) {
    padding: 0;
  }

  .settings-root :global(.s-card-desc) {
    margin: 0;
    padding: 0 16px 8px;
    font-size: 11.5px;
    color: var(--text-muted);
  }

  .settings-root :global(.s-card-desc.no-pad) {
    padding: 2px 0 0;
  }

  .settings-root :global(.s-card-header-bar) {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 12px 16px 8px;
  }

  .settings-root :global(.s-card-header-bar .s-card-title) {
    padding: 0;
  }

  .settings-root :global(.s-row),
  .settings-root :global(.s-row-btn) {
    width: 100%;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 18px;
    padding: 12px 16px;
    border-top: 1px solid rgba(255, 255, 255, 0.05);
    text-align: left;
  }

  .settings-root :global(.s-row:first-of-type),
  .settings-root :global(.s-row-btn:first-of-type) {
    border-top: none;
  }

  .settings-root :global(.s-row-btn:hover) {
    background: var(--bg-hover);
  }

  .settings-root :global(.s-meta) {
    flex: 1;
    min-width: 0;
  }

  .settings-root :global(.s-meta strong) {
    display: block;
    font-size: 13px;
    font-weight: 500;
    color: var(--text-primary);
  }

  .settings-root :global(.s-meta span) {
    display: block;
    font-size: 11.5px;
    color: var(--text-muted);
    margin-top: 2px;
    line-height: 1.35;
  }

  .settings-root :global(.s-select),
  .settings-root :global(.s-input) {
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

  .settings-root :global(.s-select) {
    min-width: 150px;
    max-width: 240px;
    cursor: pointer;
  }

  .settings-root :global(.s-input) {
    width: 240px;
  }

  .settings-root :global(.s-select:focus),
  .settings-root :global(.s-input:focus) {
    border-color: var(--accent-blue);
  }

  .settings-root :global(.s-btn-subtle) {
    height: 29px;
    padding: 0 11px;
    border-radius: 6px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-strong);
    color: var(--text-primary);
    font-size: 12px;
    font-weight: 500;
    white-space: nowrap;
    flex-shrink: 0;
    transition: background-color 120ms ease;
  }

  .settings-root :global(.s-btn-subtle:hover:not(:disabled)) {
    background: var(--bg-active-row);
  }

  .settings-root :global(.s-btn-subtle:disabled) {
    opacity: 0.45;
    cursor: not-allowed;
  }

  .settings-root :global(.s-btn-primary) {
    height: 29px;
    padding: 0 12px;
    border-radius: 6px;
    background: var(--accent-blue);
    color: #ffffff;
    font-size: 12px;
    font-weight: 500;
    white-space: nowrap;
    flex-shrink: 0;
  }

  .settings-root :global(.s-btn-primary:hover:not(:disabled)) {
    background: var(--accent-blue-hover);
  }

  .settings-root :global(.s-btn-primary:disabled) {
    opacity: 0.45;
    cursor: not-allowed;
  }

  .settings-root :global(.s-btn-icon) {
    width: 28px;
    height: 28px;
    border-radius: 6px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-strong);
    color: var(--text-secondary);
    font-size: 14px;
    display: flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }

  .settings-root :global(.s-btn-icon:hover:not(:disabled)) {
    color: var(--text-primary);
    background: var(--bg-active-row);
  }

  .settings-root :global(.status-pill) {
    font-size: 11.5px;
    font-weight: 600;
    padding: 3px 9px;
    border-radius: 999px;
    background: var(--bg-elevated);
    color: var(--text-muted);
    white-space: nowrap;
    flex-shrink: 0;
  }

  .settings-root :global(.status-pill.ready) {
    background: rgba(56, 211, 153, 0.16);
    color: var(--status-green);
  }

  .settings-root :global(.s-empty) {
    padding: 18px 16px;
    font-size: 12.5px;
    color: var(--text-muted);
    text-align: center;
  }

  .chev {
    font-size: 16px;
    color: var(--text-muted);
    line-height: 1;
  }

  .nested-block {
    border-top: 1px solid var(--border-subtle);
    background: var(--bg-app);
  }

  .diag-block {
    padding: 12px 16px;
  }

  .diag-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
  }

  .diag-row code,
  .diag-meta code {
    font-family: var(--font-mono);
    font-size: 12px;
    color: var(--text-primary);
    background: var(--bg-elevated);
    padding: 4px 8px;
    border-radius: 5px;
  }

  .diag-meta {
    margin-top: 8px;
    font-size: 11.5px;
    color: var(--text-muted);
  }

  .rule-editor {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 10px 16px;
    border-top: 1px solid var(--border-subtle);
    background: var(--bg-app);
  }

  .rule-field {
    flex: 1;
    width: auto !important;
  }

  .color-pick {
    width: 30px;
    height: 30px;
    padding: 2px;
    border-radius: 6px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-strong);
    cursor: pointer;
  }

  .rules-empty {
    margin: 6px 16px 14px;
    padding: 14px;
    border-radius: 7px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-app);
    text-align: center;
    font-size: 12px;
    color: var(--text-muted);
  }

  .rule-name {
    display: flex !important;
    align-items: center;
    gap: 7px;
  }

  .rule-dot {
    width: 8px;
    height: 8px;
    border-radius: 50%;
    flex-shrink: 0;
  }

  .mono-inline {
    font-family: var(--font-mono);
    font-size: 11px;
  }

  .rule-actions {
    display: flex;
    align-items: center;
    gap: 8px;
  }
</style>
