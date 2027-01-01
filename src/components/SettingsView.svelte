<script lang="ts">
  import EnvironmentBadge from "./EnvironmentBadge.svelte";
  import { environmentColor, environmentName } from "../lib/environment";
  import ManagedNote from "./ManagedNote.svelte";
  import { LANGUAGES, rich, SYSTEM_LANGUAGE, tr } from "../lib/i18n.svelte";
  import { onDestroy, onMount } from "svelte";
  import { getVersion } from "@tauri-apps/api/app";
  import { listTerminalThemes, pickDirectory } from "../lib/api";
  import { dialogs } from "../lib/dialogs.svelte";
  import {
    findEntryCard,
    findEntryRow,
    markMatches,
    searchSettings,
    type SectionId,
    type SettingEntry,
  } from "../lib/settingsSearch";
  import { store } from "../lib/stores.svelte";
  import type { HighlightRuleDto, SettingsDto } from "../lib/types";
  import McpSetup from "./McpSetup.svelte";
  import AccentColorPicker from "./settings/AccentColorPicker.svelte";
  import FontFamilySelect from "./settings/FontFamilySelect.svelte";
  import NumberStepper from "./settings/NumberStepper.svelte";
  import SegmentedControl from "./settings/SegmentedControl.svelte";
  import SettingsAppLock from "./settings/SettingsAppLock.svelte";
  import SettingsAbout from "./settings/SettingsAbout.svelte";
  import SettingsClientsTools from "./settings/SettingsClientsTools.svelte";
  import SettingsNavIcon from "./settings/SettingsNavIcon.svelte";
  import SettingsOps from "./settings/SettingsOps.svelte";
  import SettingsSecretsAgent from "./settings/SettingsSecretsAgent.svelte";
  import SettingsShortcuts from "./settings/SettingsShortcuts.svelte";
  import SettingsSync from "./settings/SettingsSync.svelte";
  import ToggleSwitch from "./settings/ToggleSwitch.svelte";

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
    { value: "system", get label() { return tr("System"); } },
    { value: "light", get label() { return tr("Light"); } },
    { value: "dark", get label() { return tr("Dark"); } },
    { value: "light_dark", get label() { return tr("Slate Dark"); } },
  ] as const;

  let activeSection = $state<SectionId>(store.settingsSection ?? "general");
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

  const filteredNav = $derived(searchSettings(searchQuery, store.keybindings));

  let settingsInner: HTMLDivElement | undefined;
  let openShortcutGroup = $state<string | null>(null);
  let revealTimer: ReturnType<typeof setTimeout> | undefined;
  let markedRow: HTMLElement | null = null;
  let markTimer: ReturnType<typeof setTimeout> | undefined;

  function unmarkRow(): void {
    clearTimeout(markTimer);
    markedRow?.classList.remove("setting-found");
    markedRow = null;
  }

  function markRow(row: HTMLElement): void {
    unmarkRow();
    markedRow = row;
    row.classList.add("setting-found");
    row.scrollIntoView({ block: "center" });
    markTimer = setTimeout(unmarkRow, 2200);
  }

  function reveal(entry: SettingEntry): void {
    activeSection = entry.section;
    if (entry.shortcutGroup) openShortcutGroup = entry.shortcutGroup;
    clearTimeout(revealTimer);
    // Some sections read their data first: wait for the row, then settle for its card.
    let tries = 0;
    const look = (): void => {
      if (!settingsInner) return;
      const row = findEntryRow(settingsInner, entry);
      const target = row ?? (tries >= 15 ? findEntryCard(settingsInner, entry) : null);
      if (target) markRow(target);
      else if (tries++ < 40) revealTimer = setTimeout(look, 50);
    };
    revealTimer = setTimeout(look, 0);
  }

  function openFirstMatch(): void {
    const entry = searchQuery.trim() ? filteredNav[0]?.entries[0] : undefined;
    if (entry) reveal(entry);
  }

  onDestroy(() => {
    clearTimeout(revealTimer);
    unmarkRow();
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
      const picked = await pickDirectory(tr("Choose screenshot directory"));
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
    };
    const ok = await store.persistSettings(payload, true);
    if (ok) {
      syncedVersion = JSON.stringify(store.settings);
    }
  }

  function setEnvironmentColor(environment: string, color: string | null): void {
    const { [environment.toLowerCase()]: _, ...others } = draft.ui_environment_colors;
    draft.ui_environment_colors = color ? { ...others, [environment.toLowerCase()]: color } : others;
    void commitSettings();
  }

  /** While only assistants have access, the first switch shows on, but people are not let in until this is turned on. */
  function shareWithPeople(on: boolean): void {
    draft.person_sharing_enabled = on;
    if (on) draft.sharing_enabled = true;
  }

  /** Turned on only after a warning. */
  async function giveAllToAi(on: boolean): Promise<void> {
    const ok =
      !on ||
      (await dialogs.confirm({
        title: tr("Give AI access to all connections?"),
        message: [
          tr("AI assistants will be able to see and open every saved connection, not only the open ones, and to read every terminal, local ones too. This can be a security risk: what a server shows can mislead an assistant, and what it reads is sent to the company that runs it."),
          tr("Every program of your user account can use this access. Opening a connection also runs its tasks and automatic commands. Nook still asks before anything is typed, and before a production system is opened."),
        ].join("\n\n"),
        confirmLabel: tr("Give Access"),
        danger: true,
      }));
    if (!ok) return;
    await store.setAiAccess(on);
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

  // On Windows a program without a console writes only to one that reads it.
  const debugCommand = $derived(
    store.platform === "windows"
      ? '$env:RUST_LOG="debug"; & "$env:ProgramFiles\\Nook\\nook.exe" | Out-Host'
      : "RUST_LOG=debug nook",
  );

  async function copyDebugCommand(): Promise<void> {
    try {
      await navigator.clipboard.writeText(debugCommand);
      store.showToast(tr("Debug launch command copied"));
    } catch {
      store.showToast(tr("Unable to copy command"), "error");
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
          placeholder={tr("Search settings...")}
          bind:value={searchQuery}
          aria-label={tr("Search settings")}
          onkeydown={(e) => {
            if (e.key === "Enter") openFirstMatch();
          }}
        />
        {#if searchQuery}
          <button
            type="button"
            class="clear-search"
            aria-label={tr("Clear search")}
            onclick={() => (searchQuery = "")}
          >
            ×
          </button>
        {/if}
      </div>

      <nav class="nav-list" aria-label={tr("Settings sections")}>
        {#each filteredNav as item (item.id)}
          <button
            type="button"
            class={["nav-item", activeSection === item.id && "active"]}
            onclick={() => (activeSection = item.id)}
          >
            <SettingsNavIcon id={item.id} />
            <span>{item.label}</span>
          </button>
          {#each item.entries as entry}
            <button type="button" class="nav-hit" onclick={() => reveal(entry)}>
              <span class="nav-hit-label">
                {#each markMatches(tr(entry.label), searchQuery) as part}{#if part.hit}<mark>{part.text}</mark>{:else}{part.text}{/if}{/each}
              </span>
              {#if entry.card !== entry.label}
                <span class="nav-hit-card">
                  {#each markMatches(tr(entry.card), searchQuery) as part}{#if part.hit}<mark>{part.text}</mark>{:else}{part.text}{/if}{/each}
                </span>
              {/if}
            </button>
          {/each}
        {/each}
        {#if filteredNav.length === 0}
          <div class="nav-empty">{tr("No matching settings")}</div>
        {/if}
      </nav>
    </div>
  </aside>

  <div class="settings-main">
    <div class="settings-inner" bind:this={settingsInner}>
      {#if activeSection === "general"}
        <div class="sec-head">
          <div>
            <h3>{tr("General & Appearance")}</h3>
            <p class="sec-sub">{tr("Theme, sidebar layout, startup behavior, workspaces, and sharing")}</p>
          </div>
        </div>

        <div class="s-card">
          <div class="s-card-title">{tr("Language")}</div>

          <div class="s-row">
            <div class="s-meta">
              <strong>{tr("Language")}</strong>
              <span>{tr("Language of the menus, the windows, and the messages of Nook")}</span>
            </div>
            <select
              class="s-select"
              aria-label={tr("Language")}
              bind:value={draft.ui_language}
              onchange={() => void commitSettings()}
            >
              <option value={SYSTEM_LANGUAGE}>{tr("Same as the system")}</option>
              {#each LANGUAGES as language (language.id)}
                <option value={language.id}>{language.name}</option>
              {/each}
            </select>
          </div>
        </div>

        <div class="s-card theme-card">
          <div class="s-card-title">{tr("Theme")}</div>

          <div class="s-row theme-row">
            <div class="s-meta">
              <strong>{tr("Theme")}</strong>
            </div>
            <div class="theme-cards" role="radiogroup" aria-label={tr("Theme")}>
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
              <strong>{tr("Accent color")}</strong>
              <span>{tr("Primary color for buttons, highlights, and interactive elements")}</span>
            </div>
            <AccentColorPicker
              bind:value={draft.ui_accent_color}
              onchange={() => void commitSettings()}
            />
          </div>

          <div class="s-row">
            <div class="s-meta">
              <strong>{tr("Compact interface")}</strong>
              <span>{tr("Reduce header bar, tab bar, and toolbar height for a denser layout")}</span>
            </div>
            <ToggleSwitch
              bind:checked={draft.ui_compact_ui}
              ariaLabel={tr("Compact interface")}
              onchange={() => void commitSettings()}
            />
          </div>
        </div>

        <div class="s-card">
          <div class="s-card-title">{tr("Sidebar Layout")}</div>

          <div class="s-row">
            <div class="s-meta">
              <strong>{tr("Sidebar width")}</strong>
              <span>{tr("Width of the connection sidebar in pixels")}</span>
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
              <strong>{tr("Sidebar row spacing")}</strong>
              <span>{tr("Vertical space above and below each connection row")}</span>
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
              <strong>{tr("Sidebar text size")}</strong>
            </div>
            <select
              aria-label={tr("Sidebar text size")}
              class="s-select"
              bind:value={draft.ui_sidebar_font_size}
              onchange={() => void commitSettings()}
            >
              <option value="small">{tr("Small")}</option>
              <option value="medium">{tr("Medium")}</option>
              <option value="large">{tr("Large")}</option>
            </select>
          </div>
        </div>

        <div class="s-card">
          <div class="s-card-title">{tr("Environment Labels")}</div>

          <div class="s-row">
            <div class="s-meta">
              <strong>{tr("Show as")}</strong>
              <span>{tr("Next to the names of connections, groups and tabs. Nook asks before risky actions in production whatever you choose.")}</span>
            </div>
            <select
              aria-label={tr("Show as")}
              class="s-select"
              bind:value={draft.ui_environment_labels}
              onchange={() => void commitSettings()}
            >
              <option value="full">{tr("Full name")}</option>
              <option value="short">{tr("Short name")}</option>
              <option value="letter">{tr("One letter")}</option>
              <option value="bar">{tr("Colored bar")}</option>
              <option value="hidden">{tr("Hidden")}</option>
            </select>
          </div>

          {#if draft.ui_environment_labels !== "hidden"}
            <div class="s-row under env-row">
              <div class="s-meta">
                <strong>{tr("Label colors")}</strong>
                <span>{tr("Labels of your own are here once a connection or a group has them")}</span>
              </div>
              <ul class="env-colors">
                {#each store.environmentsInUse as environment (environment)}
                  <li>
                    <EnvironmentBadge {environment} />
                    <span class="env-name">{environmentName(environment)}</span>
                    {#if Object.hasOwn(draft.ui_environment_colors, environment.toLowerCase())}
                      <button
                        type="button"
                        class="env-reset"
                        aria-label={tr("Use the default color for {name}", { name: environmentName(environment) })}
                        title={tr("Use the default color for {name}", { name: environmentName(environment) })}
                        onclick={() => setEnvironmentColor(environment, null)}>{tr("Reset")}</button
                      >
                    {/if}
                    <input
                      type="color"
                      class="color-pick"
                      aria-label={tr("Color of {name}", { name: environmentName(environment) })}
                      title={tr("Color of {name}", { name: environmentName(environment) })}
                      value={environmentColor(environment, draft.ui_environment_colors)}
                      onchange={(e) => setEnvironmentColor(environment, e.currentTarget.value)}
                    />
                  </li>
                {/each}
              </ul>
            </div>
          {/if}
        </div>

        <div class="s-card">
          <div class="s-card-title">{tr("Tabs & Startup")}</div>

          <div class="s-row">
            <div class="s-meta">
              <strong>{tr("Double-click always opens new session")}</strong>
              <span>{tr("Start a second session instead of focusing an already-open tab")}</span>
            </div>
            <ToggleSwitch
              bind:checked={draft.ui_double_click_opens_new_session}
              ariaLabel={tr("Double-click opens new session")}
              onchange={() => void commitSettings()}
            />
          </div>

          <div class="s-row">
            <div class="s-meta">
              <strong>{tr("Show directional tab-close items")}</strong>
              <span>{tr("Add 'Close to the Left' and 'Close to the Right' to the tab menu")}</span>
            </div>
            <ToggleSwitch
              bind:checked={draft.ui_show_directional_tab_close}
              ariaLabel={tr("Show directional tab-close items")}
              onchange={() => void commitSettings()}
            />
          </div>

          <div class="s-row">
            <div class="s-meta">
              <strong>{tr("Auto-hide sidebar on connect")}</strong>
              <span>{tr("Collapse the sidebar when opening a session and reveal it when all close")}</span>
            </div>
            <ToggleSwitch
              bind:checked={draft.ui_auto_hide_sidebar_on_connect}
              ariaLabel={tr("Auto-hide sidebar on connect")}
              onchange={() => void commitSettings()}
            />
          </div>

          <div class="s-row">
            <div class="s-meta">
              <strong>{tr("On startup")}</strong>
              <span>{tr("Action to perform when the application starts")}</span>
            </div>
            <select
              aria-label={tr("On startup")}
              class="s-select"
              bind:value={draft.ui_startup_action}
              onchange={() => void commitSettings()}
            >
              <option value="none">{tr("Do Nothing")}</option>
              <option value="local_shell">{tr("Open Local Shell")}</option>
            </select>
          </div>

          <div class="s-row">
            <div class="s-meta">
              <strong>{tr("Show Welcome tab")}</strong>
              <span>{tr("Display Welcome tab when no session opens at startup")}</span>
            </div>
            <ToggleSwitch
              bind:checked={draft.ui_show_welcome_on_startup}
              ariaLabel={tr("Show Welcome tab")}
              onchange={() => void commitSettings()}
            />
          </div>

          <div class="s-row">
            <div class="s-meta">
              <strong>{tr("Session Restore")}</strong>
              <span>{tr("Restore previous connections on startup")}</span>
            </div>
            <ToggleSwitch
              bind:checked={draft.ui_session_restore_enabled}
              ariaLabel={tr("Session Restore")}
              onchange={() => void commitSettings()}
            />
          </div>
        </div>

        <div class="s-card">
          <div class="s-card-title">{tr("Workspaces")}</div>

          <div class="s-row">
            <div class="s-meta">
              <strong>{tr("Show monitoring bar")}</strong>
              <span>{tr("Display the live CPU, RAM, and Load bar inside workspace split panes")}</span>
            </div>
            <ToggleSwitch
              bind:checked={draft.ui_workspace_show_monitoring_bar}
              ariaLabel={tr("Show monitoring bar in workspaces")}
              onchange={() => void commitSettings()}
            />
          </div>

          <div class="s-row">
            <div class="s-meta">
              <strong>{tr("Hide sidebar when a workspace opens")}</strong>
              <span>{tr("Give the whole window to its panes; Toggle Sidebar brings the sidebar back")}</span>
            </div>
            <ToggleSwitch
              bind:checked={draft.ui_workspace_hide_sidebar_on_open}
              ariaLabel={tr("Hide sidebar when a workspace opens")}
              onchange={() => void commitSettings()}
            />
          </div>
        </div>

        <div class="s-card">
          <div class="s-card-title">{tr("Sharing")}</div>

          <div class="s-row">
            <div class="s-meta">
              <strong>{tr("Allow sharing")}</strong>
              <span>
                {draft.ai_all_connections
                  ? tr("On while AI has access to all connections.")
                  : tr("Let terminals be shared, with people or AI assistants. Turning this off stops every share.")}
              </span>
              <ManagedNote when={store.isManaged("sharing_enabled")} />
            </div>
            <ToggleSwitch
              bind:checked={() => draft.sharing_enabled || draft.ai_all_connections, (on) => (draft.sharing_enabled = on)}
              disabled={draft.ai_all_connections || store.isManaged("sharing_enabled")}
              ariaLabel={tr("Allow sharing")}
              onchange={() => void commitSettings()}
            />
          </div>

          <div class="s-row under">
            <div class="s-meta">
              <strong>{tr("Share with people")}</strong>
              <span>{tr("Let other people watch a terminal in their browser, with a link that you create.")}</span>
              <ManagedNote when={store.isManaged("person_sharing_enabled")} />
            </div>
            <ToggleSwitch
              bind:checked={() => draft.person_sharing_enabled && (draft.sharing_enabled || !draft.ai_all_connections), shareWithPeople}
              disabled={!(draft.sharing_enabled || draft.ai_all_connections) || store.isManaged("person_sharing_enabled")}
              ariaLabel={tr("Share with people")}
              onchange={() => void commitSettings()}
            />
          </div>

          <div class="s-row under">
            <div class="s-meta">
              <strong>{tr("Share with AI (MCP)")}</strong>
              <span>
                {draft.ai_all_connections
                  ? tr("On while AI has access to all connections.")
                  : tr("Let an AI assistant reach the terminals you share with it. Turning this off stops every share and closes the MCP connection.")}
              </span>
              <ManagedNote when={store.isManaged("ai_sharing_enabled")} />
            </div>
            <ToggleSwitch
              bind:checked={() => draft.ai_sharing_enabled || draft.ai_all_connections, (on) => (draft.ai_sharing_enabled = on)}
              disabled={draft.ai_all_connections || !draft.sharing_enabled || store.isManaged("ai_sharing_enabled")}
              ariaLabel={tr("Share with AI (MCP)")}
              onchange={() => void commitSettings()}
            />
          </div>

          <div class="s-row under">
            <div class="s-meta">
              <strong>{tr("Give AI access to all connections")}</strong>
              <span>
                {tr("Let an AI assistant see and open every saved connection, and read every terminal, without sharing them one by one. Nook still asks before it types.")}
              </span>
              <ManagedNote when={store.isManaged("ai_all_connections")} />
            </div>
            <ToggleSwitch
              bind:checked={() => draft.ai_all_connections, () => undefined}
              disabled={store.isManaged("ai_all_connections")}
              ariaLabel={tr("Give AI access to all connections")}
              onchange={(on) => void giveAllToAi(on)}
            />
          </div>

          {#if draft.ai_all_connections || (draft.sharing_enabled && draft.ai_sharing_enabled)}
            <div class="s-row">
              <McpSetup />
            </div>
          {/if}
        </div>
      {:else if activeSection === "terminal"}
        <div class="sec-head">
          <div>
            <h3>{tr("Terminal & Shell")}</h3>
            <p class="sec-sub">{tr("Font, color theme, cursor, clipboard behavior, and local shell")}</p>
          </div>
        </div>

        <div class="s-card theme-card">
          <div class="s-card-title">{tr("Font & Colors")}</div>

          <div class="s-row">
            <div class="s-meta">
              <strong>{tr("Family")}</strong>
            </div>
            <FontFamilySelect
              bind:value={draft.terminal_font_family}
              options={fontOptions}
              onchange={() => void commitSettings()}
            />
          </div>

          <div class="s-row">
            <div class="s-meta">
              <strong>{tr("Size")}</strong>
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
              <strong>{tr("Theme")}</strong>
            </div>
            <select
              aria-label={tr("Theme")}
              class="s-select"
              bind:value={draft.terminal_color_theme}
              onchange={() => void commitSettings()}
            >
              {#each terminalThemes as theme (theme)}
                <option value={theme}>{tr(theme)}</option>
              {/each}
            </select>
          </div>
        </div>

        <div class="s-card">
          <div class="s-card-title">{tr("Cursor & Scrollback")}</div>

          <div class="s-row">
            <div class="s-meta">
              <strong>{tr("Shape")}</strong>
            </div>
            <SegmentedControl
              bind:value={draft.terminal_cursor_shape}
              options={[
                { value: "Block", label: tr("Block") },
                { value: "IBeam", label: "IBeam" },
                { value: "Underline", label: tr("Underline") },
              ]}
              onchange={() => void commitSettings()}
            />
          </div>

          <div class="s-row">
            <div class="s-meta">
              <strong>{tr("Blink")}</strong>
            </div>
            <SegmentedControl
              bind:value={draft.terminal_cursor_blink}
              options={[
                { value: "On", label: tr("On") },
                { value: "Off", label: tr("Off") },
                { value: "System", label: tr("System") },
              ]}
              onchange={() => void commitSettings()}
            />
          </div>

          <div class="s-row">
            <div class="s-meta">
              <strong>{tr("History")}</strong>
              <span>{tr("Number of lines to keep in scrollback")}</span>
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
          <div class="s-card-title">{tr("Interaction & Session")}</div>

          <div class="s-row">
            <div class="s-meta">
              <strong>{tr("Copy on select")}</strong>
              <span>{tr("Automatically copy selected text to clipboard")}</span>
            </div>
            <ToggleSwitch
              bind:checked={draft.terminal_copy_on_select}
              ariaLabel={tr("Copy on select")}
              onchange={() => void commitSettings()}
            />
          </div>

          <div class="s-row">
            <div class="s-meta">
              <strong>{tr("Right-click pastes")}</strong>
              <span>{tr("Paste the clipboard on right-click instead of showing the menu")}</span>
            </div>
            <ToggleSwitch
              bind:checked={draft.terminal_right_click_pastes}
              ariaLabel={tr("Right-click pastes")}
              onchange={() => void commitSettings()}
            />
          </div>

          <div class="s-row">
            <div class="s-meta">
              <strong>{tr("Confirm multi-line paste")}</strong>
              <span>{tr("Show a preview and ask before pasting text that spans multiple lines")}</span>
            </div>
            <ToggleSwitch
              bind:checked={draft.terminal_confirm_multiline_paste}
              ariaLabel={tr("Confirm multi-line paste")}
              onchange={() => void commitSettings()}
            />
          </div>

          <div class="s-row">
            <div class="s-meta">
              <strong>{tr("Close tab on clean exit")}</strong>
              <span>{tr("Automatically close the tab when the session exits normally")}</span>
            </div>
            <ToggleSwitch
              bind:checked={draft.terminal_close_on_clean_exit}
              ariaLabel={tr("Close tab on clean exit")}
              onchange={() => void commitSettings()}
            />
          </div>

          {#if store.platform === "macos"}
            <div class="s-row">
              <div class="s-meta">
                <strong>{tr("Option as Meta key")}</strong>
                <span>{tr("Send Escape prefix instead of composed characters (for vim/emacs)")}</span>
              </div>
              <ToggleSwitch
                bind:checked={draft.terminal_option_is_meta}
                ariaLabel={tr("Option as Meta key")}
                onchange={() => void commitSettings()}
              />
            </div>
          {/if}
        </div>

        <div class="s-card">
          <div class="s-card-title">{tr("Local Shell")}</div>
          <p class="s-card-desc">{tr("Custom command for the local shell tab")}</p>

          <div class="s-row">
            <div class="s-meta">
              <strong>{tr("Command")}</strong>
              <span>
                {store.platform === "windows"
                  ? tr("e.g. cmd, wsl, powershell -NoLogo")
                  : tr("e.g. fish, bash --norc, neofetch && bash")}
              </span>
            </div>
            <input
              aria-label={tr("Command")}
              type="text"
              class="s-input"
              placeholder={tr("Default system shell")}
              bind:value={draft.terminal_local_shell_command}
              onblur={() => void commitSettings()}
            />
          </div>
        </div>

        <div class="s-card">
          <div class="s-card-title">{tr("Screenshots")}</div>

          <div class="s-row">
            <div class="s-meta">
              <strong>{tr("Screenshot directory")}</strong>
              <span>{tr("Leave empty to save on Desktop")}</span>
            </div>
            <div class="path-picker-row">
              <input
                aria-label={tr("Screenshot directory")}
                type="text"
                class="s-input"
                placeholder={tr("Desktop (default)")}
                bind:value={draft.ui_screenshot_directory}
                onblur={() => void commitSettings()}
              />
              <button
                type="button"
                class="s-btn-subtle"
                onclick={() => void browseScreenshotDir()}
              >
                {tr("Browse…")}
              </button>
            </div>
          </div>

          <div class="s-row">
            <div class="s-meta">
              <strong>{tr("Preview after taking")}</strong>
              <span>{tr("Show the screenshot, to copy or delete it. Otherwise it is only saved.")}</span>
            </div>
            <ToggleSwitch
              bind:checked={draft.ui_screenshot_preview}
              ariaLabel={tr("Preview after taking")}
              onchange={() => void commitSettings()}
            />
          </div>
        </div>
      {:else if activeSection === "logging"}
        <div class="sec-head">
          <div>
            <h3>{tr("Logging & Diagnostics")}</h3>
            <p class="sec-sub">{tr("Session log files, retention, regex highlights, and debug info")}</p>
          </div>
        </div>

        <div class="s-card">
          <div class="s-card-title">{tr("Session Logging")}</div>

          <div class="s-row">
            <div class="s-meta">
              <strong>{tr("Enable session logging")}</strong>
              <span>{tr("Record terminal activity to log files")}</span>
              <ManagedNote when={store.isManaged("logging_enabled")} />
            </div>
            <ToggleSwitch
              bind:checked={draft.logging_enabled}
              disabled={store.isManaged("logging_enabled")}
              ariaLabel={tr("Enable session logging")}
              onchange={() => void commitSettings()}
            />
          </div>

          <div class="s-row">
            <div class="s-meta">
              <strong>{tr("Log directory")}</strong>
              <span>{tr("Relative to config dir or absolute path")}</span>
              <ManagedNote when={store.isManaged("logging_directory")} />
            </div>
            <input
              aria-label={tr("Log directory")}
              type="text"
              class="s-input"
              bind:value={draft.logging_directory}
              disabled={store.isManaged("logging_directory")}
              onblur={() => void commitSettings()}
            />
          </div>

          <div class="s-row">
            <div class="s-meta">
              <strong>{tr("Retention (days)")}</strong>
              <span>{tr("Automatically remove session logs older than this")}</span>
              <ManagedNote when={store.isManaged("logging_retention_days")} />
            </div>
            <NumberStepper
              bind:value={draft.logging_retention_days}
              disabled={store.isManaged("logging_retention_days")}
              min={1}
              max={365}
              onchange={() => void commitSettings()}
            />
          </div>

          <div class="s-row">
            <div class="s-meta">
              <strong>{tr("Log timestamps")}</strong>
              <span>{tr("Prepend ISO timestamps to session log lines")}</span>
            </div>
            <ToggleSwitch
              bind:checked={draft.terminal_log_timestamps}
              ariaLabel={tr("Log timestamps")}
              onchange={() => void commitSettings()}
            />
          </div>
        </div>

        <div class="s-card">
          <div class="s-card-header-bar">
            <div>
              <div class="s-card-title no-pad">{tr("Highlight Rules")}</div>
              <p class="s-card-desc no-pad">{tr("Global regex-based text highlighting rules")}</p>
            </div>
            <button
              type="button"
              class="s-btn-subtle"
              onclick={() => (addingRule = !addingRule)}
            >
              {tr("+ Add Rule")}
            </button>
          </div>

          <div class="s-row">
            <div class="s-meta">
              <strong>{tr("Highlight ERROR, WARNING, CRITICAL and FATAL")}</strong>
              <span>{tr("Built-in rules that colour common log levels. Turn off to use only your own rules.")}</span>
            </div>
            <ToggleSwitch
              bind:checked={draft.highlight_builtin_enabled}
              ariaLabel={tr("Built-in log level highlights")}
              onchange={() => void commitSettings()}
            />
          </div>

          {#if addingRule}
            <div class="rule-editor">
              <input
                type="text"
                class="s-input rule-field"
                placeholder={tr("Rule name (e.g. Timeout)")}
                bind:value={newRuleName}
              />
              <input
                type="text"
                class="s-input rule-field"
                placeholder={tr("Regex (e.g. (?i)timeout|refused)")}
                bind:value={newRulePattern}
              />
              <input type="color" class="color-pick" bind:value={newRuleFg} title={tr("Text color")} />
              <button
                type="button"
                class="s-btn-primary"
                disabled={!newRuleName.trim() || !newRulePattern.trim()}
                onclick={addHighlightRule}
              >
                {tr("Add")}
              </button>
            </div>
          {/if}

          {#if draft.highlight_rules.length === 0}
            <div class="rules-empty">{tr("No highlight rules")}</div>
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
                    ariaLabel={tr("Enable {name}", { name: rule.name })}
                    onchange={(val) => toggleHighlightRule(rule.id, val)}
                  />
                  <button
                    type="button"
                    class="s-btn-icon"
                    title={tr("Delete rule")}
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
          <div class="s-card-title">{tr("Diagnostics")}</div>
          <div class="diag-block">
            <div class="diag-row">
              <code>{debugCommand}</code>
              <button type="button" class="s-btn-subtle" onclick={() => void copyDebugCommand()}>
                {tr("Copy")}
              </button>
            </div>
            <div class="diag-meta">
              {#each rich("Config dir: <1>{config_dir}</1>", { config_dir: draft.config_dir || "(default)" }) as part}{#if part.tag === 1}<code>{part.text}</code>{:else}{part.text}{/if}{/each}
            </div>
          </div>
        </div>
      {:else if activeSection === "network"}
        <div class="sec-head">
          <div>
            <h3>{tr("Network & Clients")}</h3>
            <p class="sec-sub">{tr("Global jump hosts, pre-connect checks, and detected CLI tools")}</p>
          </div>
        </div>

        <div class="s-card">
          <div class="s-card-title">{tr("Network")}</div>

          <div class="s-row">
            <div class="s-meta">
              <strong>{tr("Global Jump Host")}</strong>
              <span>{tr("Reach every inheriting connection through this one")}</span>
            </div>
            <select
              aria-label={tr("Global Jump Host")}
              class="s-select"
              value={draft.network_jump_host_id ?? ""}
              onchange={(e) => {
                draft.network_jump_host_id = e.currentTarget.value || null;
                void commitSettings();
              }}
            >
              <option value="">{tr("(None)")}</option>
              {#each sshConnections as conn (conn.id)}
                <option value={conn.id}>{conn.name} ({conn.host})</option>
              {/each}
            </select>
          </div>

          <div class="s-row">
            <div class="s-meta">
              <strong>{tr("Global ProxyJump")}</strong>
              <span>{tr("Direct ProxyJump configuration string or SSH directive")}</span>
            </div>
            <input
              aria-label={tr("Global ProxyJump")}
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
          <div class="s-card-title">{tr("Pre-Connect Checks")}</div>

          <div class="s-row">
            <div class="s-meta">
              <strong>{tr("Pre-connect TCP port check")}</strong>
              <span>{tr("Verify target host reachability before spawning remote clients")}</span>
            </div>
            <ToggleSwitch
              bind:checked={draft.pre_connect_port_check}
              ariaLabel={tr("Pre-connect TCP port check")}
              onchange={() => void commitSettings()}
            />
          </div>

          <div class="s-row">
            <div class="s-meta">
              <strong>{tr("Port check timeout (seconds)")}</strong>
              <span>{tr("Maximum time to wait for the TCP probe before failing")}</span>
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
        <SettingsAppLock />
      {:else if activeSection === "monitoring"}
        <SettingsOps section="monitoring" bind:draft oncommit={() => void commitSettings()} />
      {:else if activeSection === "shortcuts"}
        <SettingsShortcuts bind:draft bind:openGroupId={openShortcutGroup} oncommit={() => void commitSettings()} />
      {:else if activeSection === "sync"}
        <SettingsSync />
      {:else if activeSection === "backup"}
        <SettingsOps section="backup" bind:draft oncommit={() => void commitSettings()} />
      {:else}
        <SettingsAbout {appVersion} />
      {/if}
    </div>
  </div>
</section>

<style>
  .settings-root {
    flex: 1;
    display: flex;
    min-width: 0;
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

  .nav-hit {
    display: flex;
    flex-direction: column;
    gap: 1px;
    margin-left: 19px;
    padding: 5px 10px 6px 14px;
    border-left: 1px solid var(--border-subtle);
    border-radius: 0 7px 7px 0;
    color: var(--text-secondary);
    text-align: left;
    transition: background-color 120ms ease, color 120ms ease;
  }

  .nav-hit:hover {
    background: var(--bg-hover);
    color: var(--text-primary);
  }

  .nav-hit-label {
    font-size: 12.5px;
    line-height: 1.35;
  }

  .nav-hit-card {
    font-size: 11px;
    color: var(--text-muted);
  }

  .nav-hit mark {
    background: none;
    color: var(--accent-blue-hover);
    font-weight: 600;
  }

  .settings-root :global(.setting-found) {
    background: rgba(47, 109, 246, 0.16);
    box-shadow: inset 0 0 0 1px var(--accent-blue);
    border-radius: 7px;
  }

  .nav-empty {
    padding: 16px 10px;
    font-size: 12px;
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
    border-top: 1px solid var(--border-subtle);
    text-align: left;
  }

  /* What does not fit beside its name goes below it. */
  @media (max-width: 1100px) {
    .settings-root :global(.s-row) {
      flex-wrap: wrap;
    }

    .settings-root :global(.s-row > .s-meta) {
      flex-basis: 180px;
    }
  }

  .settings-root :global(.s-row:first-of-type) {
    border-top: none;
  }

  /* An option of the row above it. */
  .s-row.under {
    width: calc(100% - 24px);
    margin-left: 24px;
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

  .settings-root :global(.s-input:disabled) {
    opacity: 0.55;
    cursor: not-allowed;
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

  .s-row.env-row {
    align-items: flex-start;
  }

  .env-colors {
    margin: 0;
    padding: 0;
    list-style: none;
    display: flex;
    flex-direction: column;
    gap: 6px;
    width: 260px;
    max-width: 100%;
  }

  .env-colors li {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .env-name {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: 12.5px;
    color: var(--text-secondary);
  }

  .env-reset {
    font-size: 11.5px;
    color: var(--text-muted);
  }

  .env-reset:hover {
    color: var(--text-primary);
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
    border: 1px solid color-mix(in srgb, var(--text-primary) 8%, transparent);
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
    border: 1px solid color-mix(in srgb, var(--text-primary) 14%, transparent);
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
