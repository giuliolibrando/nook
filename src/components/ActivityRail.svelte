<script lang="ts">
  import { keepInside } from "../lib/keepInside";
  import { tr } from "../lib/i18n.svelte";
  import { appLock } from "../lib/appLock.svelte";
  import { store } from "../lib/stores.svelte";
  import type { RailSection } from "../lib/types";

  function openSidebarPanel(section: "connections" | "workspaces" | "snippets" | "activities"): void {
    if (store.settingsOpen) {
      store.settingsOpen = false;
      store.activeRail = section;
      store.sidebarOpen = true;
    } else if (store.activeRail === section && store.sidebarOpen) {
      store.sidebarOpen = false;
      return;
    } else {
      store.activeRail = section;
      store.sidebarOpen = true;
    }
    if (section === "snippets") {
      void store.loadSnippets();
    } else if (section === "activities") {
      void store.loadHistory();
    } else if (section === "workspaces") {
      const active = store.tabs.find((t) => t.id === store.activeTabId);
      if (!active || active.kind === "welcome") {
        store.openWorkspacesHomeTab();
      }
    }
  }

  let flashing = $state(false);
  $effect(() => {
    if (store.activitiesFlash === 0) return;
    flashing = true;
    const timer = setTimeout(() => (flashing = false), 2400);
    return () => clearTimeout(timer);
  });

  const REPOSITORY = "https://github.com/giuliolibrando/nook";
  let helpOpen = $state(false);
  const HELP: { label: () => string; run: () => void }[] = [
    { label: () => tr("Guide"), run: () => void store.openReleaseUrl(`${REPOSITORY}/wiki`) },
    { label: () => tr("Keyboard Shortcuts"), run: () => store.openSettingsTab("shortcuts") },
    { label: () => tr("What's New"), run: () => void store.openReleaseUrl(`${REPOSITORY}/releases`) },
    { label: () => tr("Report a Problem"), run: () => void store.openReleaseUrl(`${REPOSITORY}/issues/new/choose`) },
    { label: () => tr("Welcome Page"), run: () => store.openWelcomeTab() },
  ];

  function handleRailClick(section: RailSection): void {
    if (
      section === "connections" ||
      section === "workspaces" ||
      section === "snippets" ||
      section === "activities"
    ) {
      openSidebarPanel(section);
      return;
    }

    if (section === "quick-connect") {
      store.quickConnectOpen = true;
      return;
    }

    if (section === "local-shell") {
      void store.openLocalShell();
      return;
    }

    if (section === "settings") {
      store.toggleSettings();
      return;
    }

    if (section === "help") {
      helpOpen = !helpOpen;
    }
  }

  const settingsActive = $derived(store.settingsOpen);
</script>

<svelte:window
  onkeydown={(e) => {
    if (e.key === "Escape") helpOpen = false;
  }}
/>

<nav class="rail" aria-label={tr("Primary Navigation")}>
  <div class="rail-group">
    <button
      class={[
        "rail-item",
        !store.settingsOpen && store.activeRail === "connections" && store.sidebarOpen && "active",
      ]}
      onclick={() => handleRailClick("connections")}
      title={tr("Connections")}
    >
      <svg viewBox="0 0 20 20" width="18" height="18" fill="none" stroke="currentColor" stroke-width="1.5">
        <rect x="3" y="3.5" width="14" height="5" rx="1.2" />
        <rect x="3" y="11.5" width="14" height="5" rx="1.2" />
        <circle cx="6" cy="6" r="0.8" fill="currentColor" stroke="none" />
        <circle cx="6" cy="14" r="0.8" fill="currentColor" stroke="none" />
      </svg>
      <span>{tr("Connections")}</span>
    </button>

    <button
      class={[
        "rail-item",
        !store.settingsOpen && store.activeRail === "workspaces" && store.sidebarOpen && "active",
      ]}
      onclick={() => handleRailClick("workspaces")}
      title={tr("Workspaces")}
    >
      <svg viewBox="0 0 20 20" width="18" height="18" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linejoin="round">
        <rect x="3" y="3.5" width="14" height="13" rx="1.6" />
        <path d="M9.5 3.5v13M9.5 10h7.5" />
      </svg>
      <span>{tr("Workspaces")}</span>
    </button>

    <button
      class="rail-item"
      onclick={() => handleRailClick("quick-connect")}
      title={store.withShortcut(tr("Quick Connect"), "win.quick-connect")}
    >
      <svg viewBox="0 0 20 20" width="18" height="18" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linejoin="round">
        <path d="M11 2.5 4.8 11h5L9 17.5 15.2 9h-5L11 2.5Z" />
      </svg>
      <!-- Not every system knows where a German word may break. -->
      <span>{tr("Quick Connect").replace("Schnellverbindung", "Schnell\u00adverbindung")}</span>
    </button>

    <button
      class={[
        "rail-item",
        !store.settingsOpen && store.activeRail === "snippets" && store.sidebarOpen && "active",
      ]}
      onclick={() => handleRailClick("snippets")}
      title={tr("Snippets & Scripts")}
    >
      <svg viewBox="0 0 20 20" width="18" height="18" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round">
        <path d="M7 6.5 3.5 10 7 13.5" />
        <path d="M13 6.5 16.5 10 13 13.5" />
        <path d="M11 4.5 9 15.5" />
      </svg>
      <span>{tr("Snippets & Scripts")}</span>
    </button>

    <button
      class="rail-item"
      onclick={() => handleRailClick("local-shell")}
      title={store.withShortcut(tr("Local Shell"), "win.local-shell")}
    >
      <svg viewBox="0 0 20 20" width="18" height="18" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round">
        <path d="M4.5 6.5 8.5 10l-4 3.5" />
        <path d="M10.5 13.5h5" />
      </svg>
      <span>{tr("Local Shell")}</span>
    </button>

    <button
      class={[
        "rail-item",
        !store.settingsOpen && store.activeRail === "activities" && store.sidebarOpen && "active",
        flashing && "flashing",
      ]}
      onclick={() => handleRailClick("activities")}
      title={tr("Activities & History")}
    >
      <svg viewBox="0 0 20 20" width="18" height="18" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round">
        <rect x="4.5" y="3" width="11" height="14" rx="1.5" />
        <path d="M7.5 7h5M7.5 10h5M7.5 13h3.5" />
      </svg>
      <span>{tr("Activities")}</span>
    </button>
  </div>

  <div class="rail-group">
    {#if appLock.status.enabled}
      <button class="rail-item" onclick={() => void appLock.lock()} title={store.withShortcut(tr("Lock Now"), "win.lock")}>
        <svg viewBox="0 0 20 20" width="18" height="18" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round">
          <rect x="4" y="9" width="12" height="8" rx="1.6" />
          <path d="M6.8 9V6.4a3.2 3.2 0 0 1 6.4 0V9" />
        </svg>
        <span>{tr("Lock")}</span>
      </button>
    {/if}
    <button
      class={["rail-item", settingsActive && "active"]}
      onclick={() => handleRailClick("settings")}
      title={store.withShortcut(tr("Settings"), "win.settings")}
    >
      <svg viewBox="0 0 24 24" width="18" height="18" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
        <path d="M12.22 2h-.44a2 2 0 0 0-2 2v.18a2 2 0 0 1-1 1.73l-.43.25a2 2 0 0 1-2 0l-.15-.08a2 2 0 0 0-2.73.73l-.22.38a2 2 0 0 0 .73 2.73l.15.1a2 2 0 0 1 1 1.72v.51a2 2 0 0 1-1 1.74l-.15.09a2 2 0 0 0-.73 2.73l.22.38a2 2 0 0 0 2.73.73l.15-.08a2 2 0 0 1 2 0l.43.25a2 2 0 0 1 1 1.73V20a2 2 0 0 0 2 2h.44a2 2 0 0 0 2-2v-.18a2 2 0 0 1 1-1.73l.43-.25a2 2 0 0 1 2 0l.15.08a2 2 0 0 0 2.73-.73l.22-.39a2 2 0 0 0-.73-2.73l-.15-.08a2 2 0 0 1-1-1.74v-.5a2 2 0 0 1 1-1.74l.15-.09a2 2 0 0 0 .73-2.73l-.22-.38a2 2 0 0 0-2.73-.73l-.15.08a2 2 0 0 1-2 0l-.43-.25a2 2 0 0 1-1-1.73V4a2 2 0 0 0-2-2z" />
        <circle cx="12" cy="12" r="3" />
      </svg>
      <span>{tr("Settings")}</span>
    </button>

    <div class="help-anchor">
      <button
        class="rail-item"
        onclick={() => handleRailClick("help")}
        title={tr("Welcome & Help")}
      >
        <svg viewBox="0 0 20 20" width="18" height="18" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round">
          <circle cx="10" cy="10" r="7" />
          <path d="M8.2 7.8a2 2 0 0 1 3.7 1c0 1.3-1.9 1.6-1.9 2.9" />
          <circle cx="10" cy="14.2" r="0.6" fill="currentColor" stroke="none" />
        </svg>
        <span>{tr("Help")}</span>
      </button>
      {#if helpOpen}
        <!-- svelte-ignore a11y_click_events_have_key_events -->
        <div class="help-backdrop" role="presentation" onclick={() => (helpOpen = false)}></div>
        <div class="help-menu" role="menu" aria-label={tr("Help")} {@attach keepInside}>
          {#each HELP as entry (entry.label)}
            <button
              type="button"
              role="menuitem"
              onclick={() => {
                helpOpen = false;
                entry.run();
              }}
            >
              {entry.label()}
            </button>
          {/each}
        </div>
      {/if}
    </div>
  </div>
</nav>

<style>
  .rail {
    width: var(--rail-width);
    background: var(--bg-chrome);
    border-right: 1px solid var(--border-subtle);
    display: flex;
    flex-direction: column;
    justify-content: space-between;
    padding: 8px 2px;
    flex-shrink: 0;
  }

  .rail-group {
    display: flex;
    flex-direction: column;
    gap: 6px;
    flex-shrink: 0;
  }

  /* In a low window these scroll, and the page does not. */
  .rail-group:first-child {
    flex: 0 1 auto;
    min-height: 0;
    overflow-y: auto;
    scrollbar-width: none;
  }

  .rail-item {
    width: 100%;
    padding: 7px 1px;
    border-radius: 8px;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 4px;
    color: var(--text-secondary);
    text-align: center;
    transition: background-color 0.12s ease, color 0.12s ease;
  }

  .rail-item span {
    font-size: 9.8px;
    line-height: 1.18;
    font-weight: 500;
    letter-spacing: -0.01em;
    max-width: 100%;
    word-break: normal;
    overflow-wrap: normal;
  }

  /* Its long words do not fit in the bar. */
  .rail-item span:lang(de) {
    -webkit-hyphens: auto;
    hyphens: auto;
    overflow-wrap: break-word;
  }

  .rail-item:hover {
    background: var(--bg-hover);
    color: var(--text-primary);
  }

  .rail-item.active {
    background: var(--bg-elevated);
    color: var(--text-primary);
  }

  /* There the elevated grey is almost the one of the bar. */
  :global(:root[data-theme="light"]) .rail-item.active {
    background: var(--bg-surface);
    box-shadow: 0 0 0 1px var(--border-strong), 0 1px 3px rgba(0, 0, 0, 0.14);
    color: var(--accent-blue);
  }

  .help-anchor {
    position: relative;
  }

  .help-backdrop {
    position: fixed;
    inset: 0;
    z-index: 140;
  }

  .help-menu {
    position: absolute;
    bottom: 0;
    left: calc(100% + 6px);
    z-index: 150;
    min-width: 190px;
    padding: 5px;
    border-radius: 10px;
    background: var(--bg-surface);
    border: 1px solid var(--border-strong);
    box-shadow: 0 14px 34px rgba(0, 0, 0, 0.35);
    display: flex;
    flex-direction: column;
    gap: 1px;
  }

  .help-menu button {
    height: 30px;
    padding: 0 10px;
    border-radius: 6px;
    color: var(--text-primary);
    font-size: 12.5px;
    text-align: left;
    white-space: nowrap;
  }

  .help-menu button:hover,
  .help-menu button:focus-visible {
    background: var(--bg-active-row);
  }

  .rail-item.flashing {
    animation: rail-flash 0.6s ease-in-out 4;
  }

  @keyframes rail-flash {
    50% {
      color: #fff;
      background: var(--accent-blue);
    }
  }
</style>
