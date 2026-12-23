<script lang="ts">
  import { onMount } from "svelte";
  import { getVersion } from "@tauri-apps/api/app";
  import { listTerminalThemes, pickDirectory } from "../lib/api";
  import { store } from "../lib/stores.svelte";
  import type { HighlightRuleDto, SettingsDto } from "../lib/types";
  import AccentColorPicker from "./settings/AccentColorPicker.svelte";
  import FontFamilySelect from "./settings/FontFamilySelect.svelte";
  import NumberStepper from "./settings/NumberStepper.svelte";
  import SegmentedControl from "./settings/SegmentedControl.svelte";
  import SettingsClientsTools from "./settings/SettingsClientsTools.svelte";
  import SettingsNavIcon from "./settings/SettingsNavIcon.svelte";
  import SettingsOps from "./settings/SettingsOps.svelte";
  import SettingsSecretsAgent from "./settings/SettingsSecretsAgent.svelte";
  import ToggleSwitch from "./settings/ToggleSwitch.svelte";

  type SectionId =
    | "general"
    | "terminal"
    | "logging"
    | "network"
    | "secrets"
    | "monitoring"
    | "backup";

  interface NavItem {
    id: SectionId;
    label: string;
    keywords: string;
  }

  const NAV_ITEMS: NavItem[] = [
    {
      id: "general",
      label: "General & Appearance",
      keywords:
        "general theme light dark system language sidebar width row spacing text size compact double click directional tab close auto hide startup welcome session restore tunnel browser workspace workspaces monitoring bar",
    },
    {
      id: "terminal",
      label: "Terminal & Shell",
      keywords:
        "terminal font family monospace size theme colors cursor shape block ibeam underline blink scrollback history copy select right click paste multiline clean exit option meta local shell command bash fish zsh screenshot screenshots folder directory path",
    },
    {
      id: "logging",
      label: "Logging & Diagnostics",
      keywords:
        "session logging directory retention days timestamps highlight rules regex error warning critical fatal diagnostics debug log config dir",
    },
    {
      id: "network",
      label: "Network & Clients",
      keywords:
        "network proxy jump host proxyjump bastion port check timeout pre-connect clients tools binaries ssh rdp vnc spice waypipe telnet sftp mosh zero trust aws ssm tailscale cloudflare gcloud azure teleport boundary hoop kubectl container",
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
        "monitoring metrics cpu memory disk network throughput load average system info polling interval overrides",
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

  const THEME_CARDS = [
    { value: "system", label: "System" },
    { value: "light", label: "Light" },
    { value: "dark", label: "Dark" },
    { value: "light_dark", label: "Light Dark" },
  ] as const;

  let activeSection = $state<SectionId>("general");
  let searchQuery = $state("");
  let draft = $state<SettingsDto>({ ...store.settings });
  let terminalThemes = $state<string[]>(["Follow System", "Dark", "Light"]);
  let appVersion = $state("…");

  let addingRule = $state(false);
  let newRuleName = $state("");
  let newRulePattern = $state("");
  let newRuleFg = $state("#f87171");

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

  async function browseScreenshotDir(): Promise<void> {
    try {
      const picked = await pickDirectory("Choose screenshot directory");
      if (picked) {
        draft.ui_screenshot_directory = picked;
        await commitSettings();
      }
    } catch (err) {
      store.showToast(err instanceof Error ? err.message : String(err), "error");
    }
  }

  async function commitSettings(): Promise<void> {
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
      <div class="footer-ver">
        <span class="ver-label">Version {appVersion}</span>
        {#if store.updateCheck?.update_available}
          <button
            type="button"
            class="update-link"
            title={`Open release v${store.updateCheck.latest_version}`}
            onclick={() => {
              if (store.updateCheck) {
                void store.openReleaseUrl(store.updateCheck.release_url);
              }
            }}
          >
            <span class="update-dot" aria-hidden="true"></span>
            <span>New version available</span>
          </button>
        {:else if store.updateCheck}
          <span class="update-uptodate">Up to date</span>
        {/if}
      </div>
      <button
        type="button"
        class="check-update-btn"
        disabled={store.checkingUpdate}
        onclick={() => void store.checkForUpdates(false)}
      >
        <svg
          class={["update-spin-ico", store.checkingUpdate && "spinning"]}
          viewBox="0 0 24 24"
          width="15"
          height="15"
          fill="none"
          stroke="currentColor"
          stroke-width="2"
          stroke-linecap="round"
          stroke-linejoin="round"
          aria-hidden="true"
        >
          <path d="M21 12a9 9 0 0 0-9-9 9.75 9.75 0 0 0-6.74 2.74L3 8" />
          <path d="M3 3v5h5" />
          <path d="M3 12a9 9 0 0 0 9 9 9.75 9.75 0 0 0 6.74-2.74L21 16" />
          <path d="M16 16h5v5" />
        </svg>
        <span class="check-update-text">Check for<br />Updates</span>
      </button>
    </div>
  </aside>

  <div class="settings-main">
    <div class="settings-inner">
      {#if activeSection === "general"}
        <div class="sec-head">
          <div>
            <h3>General &amp; Appearance</h3>
            <p class="sec-sub">Theme, language, sidebar layout, startup behavior, and tunnelled browser</p>
          </div>
        </div>

        <div class="s-card theme-card">
          <div class="s-card-title">Theme &amp; Language</div>

          <div class="s-row theme-row">
            <div class="s-meta">
              <strong>Theme</strong>
            </div>
            <div class="theme-cards" role="radiogroup" aria-label="Theme">
              {#each THEME_CARDS as opt (opt.value)}
                <button
                  type="button"
                  role="radio"
                  aria-checked={draft.ui_color_scheme === opt.value}
                  class={["theme-card-btn", draft.ui_color_scheme === opt.value && "selected"]}
                  onclick={() => {
                    if (draft.ui_color_scheme !== opt.value) {
                      draft.ui_color_scheme = opt.value;
                      void commitSettings();
                    }
                  }}
                >
                  <span class={["theme-preview", `preview-${opt.value}`]}>
                    {#if opt.value === "system"}
                      <span class="tp-half tp-half-light">
                        <span class="tp-win tp-win-light">
                          <span class="tp-bar">
                            <span class="tp-dot red"></span>
                            <span class="tp-dot amber"></span>
                            <span class="tp-dot green"></span>
                          </span>
                          <span class="tp-body">
                            <span class="tp-side"></span>
                            <span class="tp-main"></span>
                          </span>
                        </span>
                      </span>
                      <span class="tp-half tp-half-dark">
                        <span class="tp-win tp-win-dark">
                          <span class="tp-bar"></span>
                          <span class="tp-body">
                            <span class="tp-main"></span>
                          </span>
                        </span>
                      </span>
                    {:else}
                      <span class={["tp-win", `tp-win-${opt.value}`]}>
                        <span class="tp-bar">
                          <span class="tp-dot red"></span>
                          <span class="tp-dot amber"></span>
                          <span class="tp-dot green"></span>
                        </span>
                        <span class="tp-body">
                          <span class="tp-side"></span>
                          <span class="tp-main"></span>
                        </span>
                      </span>
                    {/if}
                    {#if draft.ui_color_scheme === opt.value}
                      <span class="tp-badge" aria-hidden="true">
                        <svg viewBox="0 0 12 12" width="10" height="10" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                          <path d="M2.5 6.2 4.8 8.5 9.5 3.5" />
                        </svg>
                      </span>
                    {/if}
                  </span>
                  <span class="theme-card-label">
                    <span>{opt.label}</span>
                  </span>
                </button>
              {/each}
            </div>
          </div>

          <div class="s-row">
            <div class="s-meta">
              <strong>Accent color</strong>
              <span>Primary color for buttons, highlights, and interactive elements</span>
            </div>
            <AccentColorPicker
              bind:value={draft.ui_accent_color}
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
              <strong>Compact interface</strong>
              <span>Reduce header bar, tab bar, and toolbar height for a denser layout</span>
            </div>
            <ToggleSwitch
              bind:checked={draft.ui_compact_ui}
              ariaLabel="Compact interface"
              onchange={() => void commitSettings()}
            />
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
          <div class="s-card-title">Tabs &amp; Startup</div>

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
              <strong>Show directional tab-close items</strong>
              <span>Add 'Close to the Left' and 'Close to the Right' to the tab menu</span>
            </div>
            <ToggleSwitch
              bind:checked={draft.ui_show_directional_tab_close}
              ariaLabel="Show directional tab-close items"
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

        <div class="s-card">
          <div class="s-card-title">Workspaces</div>

          <div class="s-row">
            <div class="s-meta">
              <strong>Show monitoring bar</strong>
              <span>Display the live CPU, RAM, and Load bar inside workspace split panes</span>
            </div>
            <ToggleSwitch
              bind:checked={draft.ui_workspace_show_monitoring_bar}
              ariaLabel="Show monitoring bar in workspaces"
              onchange={() => void commitSettings()}
            />
          </div>
        </div>
      {:else if activeSection === "terminal"}
        <div class="sec-head">
          <div>
            <h3>Terminal &amp; Shell</h3>
            <p class="sec-sub">Font, color theme, cursor, clipboard behavior, and local shell</p>
          </div>
        </div>

        <div class="s-card theme-card">
          <div class="s-card-title">Font &amp; Colors</div>

          <div class="s-row">
            <div class="s-meta">
              <strong>Family</strong>
            </div>
            <FontFamilySelect
              bind:value={draft.terminal_font_family}
              options={fontOptions}
              onchange={() => void commitSettings()}
            />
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
          <div class="s-card-title">Cursor &amp; Scrollback</div>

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
        </div>

        <div class="s-card">
          <div class="s-card-title">Interaction &amp; Session</div>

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
              <strong>Confirm multi-line paste</strong>
              <span>Show a preview and ask before pasting text that spans multiple lines</span>
            </div>
            <ToggleSwitch
              bind:checked={draft.terminal_confirm_multiline_paste}
              ariaLabel="Confirm multi-line paste"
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
        </div>

        <div class="s-card">
          <div class="s-card-title">Screenshots</div>

          <div class="s-row">
            <div class="s-meta">
              <strong>Screenshot directory</strong>
              <span>Leave empty to save on Desktop</span>
            </div>
            <div class="path-picker-row">
              <input
                type="text"
                class="s-input"
                placeholder="Desktop (default)"
                bind:value={draft.ui_screenshot_directory}
                onblur={() => void commitSettings()}
              />
              <button
                type="button"
                class="s-btn-subtle"
                onclick={() => void browseScreenshotDir()}
              >
                Browse…
              </button>
            </div>
          </div>
        </div>
      {:else if activeSection === "logging"}
        <div class="sec-head">
          <div>
            <h3>Logging &amp; Diagnostics</h3>
            <p class="sec-sub">Session log files, retention, regex highlights, and debug info</p>
          </div>
        </div>

        <div class="s-card">
          <div class="s-card-title">Session Logging</div>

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
              <span>Automatically remove session logs older than this</span>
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

        <div class="s-card">
          <div class="s-card-title">Diagnostics</div>
          <div class="diag-block">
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
        </div>
      {:else if activeSection === "network"}
        <div class="sec-head">
          <div>
            <h3>Network &amp; Clients</h3>
            <p class="sec-sub">Global jump hosts, pre-connect checks, and detected CLI tools</p>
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

        <SettingsClientsTools embedded />
      {:else if activeSection === "secrets"}
        <SettingsSecretsAgent bind:draft oncommit={() => void commitSettings()} />
      {:else if activeSection === "monitoring"}
        <SettingsOps section="monitoring" bind:draft oncommit={() => void commitSettings()} />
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
    width: 268px;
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
    padding: 12px 12px;
    border-top: 1px solid var(--border-subtle);
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
  }

  .footer-ver {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 3px;
    min-width: 0;
  }

  .ver-label {
    font-size: 12px;
    color: var(--text-muted);
    line-height: 1.25;
  }

  .update-link {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 0;
    border: none;
    background: transparent;
    color: #4ade80;
    font-size: 11px;
    font-weight: 500;
    line-height: 1.25;
    cursor: pointer;
    text-align: left;
  }

  .update-link:hover {
    color: #86efac;
    text-decoration: underline;
  }

  .update-dot {
    width: 6px;
    height: 6px;
    border-radius: 999px;
    background: #22c55e;
    flex-shrink: 0;
  }

  .update-uptodate {
    font-size: 11px;
    color: var(--text-muted);
    opacity: 0.78;
    line-height: 1.25;
  }

  .check-update-btn {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    padding: 6px 10px;
    border-radius: 8px;
    border: 1px solid rgba(255, 255, 255, 0.14);
    background: rgba(255, 255, 255, 0.06);
    color: var(--text-primary);
    font-size: 11.5px;
    font-weight: 500;
    line-height: 1.15;
    text-align: left;
    flex-shrink: 0;
    cursor: pointer;
    transition: background-color 120ms ease, border-color 120ms ease;
  }

  .check-update-btn:hover:not(:disabled) {
    background: rgba(255, 255, 255, 0.11);
    border-color: rgba(255, 255, 255, 0.22);
  }

  .check-update-btn:disabled {
    opacity: 0.6;
    cursor: default;
  }

  .check-update-text {
    white-space: nowrap;
  }

  .update-spin-ico {
    flex-shrink: 0;
    color: var(--text-secondary);
  }

  .update-spin-ico.spinning {
    animation: update-spin 0.9s linear infinite;
  }

  @keyframes update-spin {
    from {
      transform: rotate(0deg);
    }
    to {
      transform: rotate(360deg);
    }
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

  .settings-root :global(.s-row) {
    width: 100%;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 18px;
    padding: 12px 16px;
    border-top: 1px solid rgba(255, 255, 255, 0.05);
    text-align: left;
  }

  .settings-root :global(.s-row:first-of-type) {
    border-top: none;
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

  .diag-block {
    padding: 4px 16px 14px;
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

  .path-picker-row {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .theme-card {
    overflow: visible !important;
  }

  .theme-row {
    align-items: flex-start !important;
    padding-top: 14px !important;
    padding-bottom: 14px !important;
  }

  .theme-cards {
    display: flex;
    align-items: flex-start;
    gap: 12px;
    flex-wrap: wrap;
  }

  .theme-card-btn {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 7px;
    padding: 0;
    border: none;
    background: transparent;
    cursor: pointer;
    color: var(--text-muted);
    transition: color 120ms ease;
  }

  .theme-card-btn:hover {
    color: var(--text-secondary);
  }

  .theme-card-btn.selected {
    color: var(--text-primary);
  }

  .theme-preview {
    position: relative;
    width: 96px;
    height: 62px;
    border-radius: 10px;
    border: 1.5px solid var(--border-subtle);
    overflow: hidden;
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 7px;
    transition: border-color 140ms ease, box-shadow 140ms ease, transform 120ms ease;
  }

  .theme-card-btn:hover .theme-preview {
    border-color: var(--border-strong);
  }

  .theme-card-btn.selected .theme-preview {
    border-color: var(--accent-blue);
    box-shadow: 0 0 0 1px color-mix(in srgb, var(--accent-blue) 45%, transparent), 0 4px 14px color-mix(in srgb, var(--accent-blue) 28%, transparent);
  }

  .preview-system {
    padding: 0;
    background: #181a20;
  }

  .preview-light {
    background: linear-gradient(145deg, #2b2c32 0%, #222328 100%);
  }

  .preview-dark {
    background: linear-gradient(145deg, #1b1c20 0%, #141518 100%);
  }

  .preview-light_dark {
    background: linear-gradient(145deg, #2d333e 0%, #222731 100%);
  }

  .tp-half {
    width: 50%;
    height: 100%;
    display: flex;
    align-items: center;
    overflow: hidden;
    padding: 7px 0;
  }

  .tp-half-light {
    background: linear-gradient(160deg, #b8c9e8 0%, #c8b29b 58%, #9e8a78 100%);
    padding-left: 7px;
    justify-content: flex-end;
  }

  .tp-half-dark {
    background: linear-gradient(160deg, #2c3547 0%, #1b2029 60%, #12151b 100%);
    padding-right: 7px;
    justify-content: flex-start;
  }

  .tp-win {
    width: 100%;
    height: 100%;
    border-radius: 6px;
    overflow: hidden;
    display: flex;
    flex-direction: column;
    box-shadow: 0 2px 6px rgba(0, 0, 0, 0.35);
  }

  .tp-half-light .tp-win {
    border-top-right-radius: 0;
    border-bottom-right-radius: 0;
  }

  .tp-half-dark .tp-win {
    border-top-left-radius: 0;
    border-bottom-left-radius: 0;
  }

  .tp-bar {
    height: 11px;
    padding: 0 5px;
    display: flex;
    align-items: center;
    gap: 3px;
    flex-shrink: 0;
  }

  .tp-dot {
    width: 4px;
    height: 4px;
    border-radius: 50%;
    display: inline-block;
  }

  .tp-dot.red {
    background: #ff5f57;
  }

  .tp-dot.amber {
    background: #febc2e;
  }

  .tp-dot.green {
    background: #28c840;
  }

  .tp-body {
    flex: 1;
    display: flex;
    min-height: 0;
  }

  .tp-side {
    width: 32%;
    height: 100%;
    flex-shrink: 0;
  }

  .tp-main {
    flex: 1;
    height: 100%;
  }

  /* Light mini-window */
  .tp-win-light {
    border: 1px solid rgba(0, 0, 0, 0.12);
    background: #ffffff;
  }
  .tp-win-light .tp-bar {
    background: #ececef;
    border-bottom: 1px solid #dcdce2;
  }
  .tp-win-light .tp-side {
    background: #f3f3f6;
    border-right: 1px solid #e2e2e8;
  }
  .tp-win-light .tp-main {
    background: #ffffff;
  }

  /* Dark mini-window */
  .tp-win-dark {
    border: 1px solid rgba(255, 255, 255, 0.08);
    background: #141417;
  }
  .tp-win-dark .tp-bar {
    background: #1d1d22;
    border-bottom: 1px solid #28282f;
  }
  .tp-win-dark .tp-side {
    background: #18181c;
    border-right: 1px solid #24242b;
  }
  .tp-win-dark .tp-main {
    background: #121215;
  }

  /* Light Dark (slate) mini-window */
  .tp-win-light_dark {
    border: 1px solid rgba(255, 255, 255, 0.14);
    background: #2b323f;
  }
  .tp-win-light_dark .tp-bar {
    background: #363f50;
    border-bottom: 1px solid #465166;
  }
  .tp-win-light_dark .tp-side {
    background: #2e3645;
    border-right: 1px solid #3f495c;
  }
  .tp-win-light_dark .tp-main {
    background: #3b4455;
  }

  .tp-badge {
    position: absolute;
    top: 4px;
    right: 4px;
    width: 16px;
    height: 16px;
    border-radius: 50%;
    background: var(--accent-blue);
    color: #ffffff;
    display: flex;
    align-items: center;
    justify-content: center;
    box-shadow: 0 1px 4px rgba(0, 0, 0, 0.45);
  }

  .theme-card-label {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-size: 12px;
    font-weight: 500;
    line-height: 1.2;
  }
</style>
