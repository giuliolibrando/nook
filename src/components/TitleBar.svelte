<script lang="ts">
  import EnvironmentBadge from "./EnvironmentBadge.svelte";
  import { tr, trn } from "../lib/i18n.svelte";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { sessionShares } from "../lib/sessionShares.svelte";
  import type { AppTab } from "../lib/types";
  import { store } from "../lib/stores.svelte";
  import { keepInside } from "../lib/keepInside";

  interface Props {
    /** A dialog is open: the keyboard must not reach the tabs either. */
    inert?: boolean;
  }

  let { inert = false }: Props = $props();

  let tabStripEl = $state<HTMLDivElement | null>(null);
  let tabMenuOpen = $state(false);

  $effect(() => {
    const activeId = store.activeTabId;
    const count = store.tabs.length;
    if (!tabStripEl || !activeId || count === 0) return;
    requestAnimationFrame(() => {
      const el = tabStripEl?.querySelector<HTMLElement>(`[data-tab-id="${CSS.escape(activeId)}"]`);
      el?.scrollIntoView?.({ block: "nearest", inline: "nearest" });
    });
  });

  function handleTabMiddleClick(e: MouseEvent, tabId: string): void {
    if (e.button === 1) {
      e.preventDefault();
      const target = store.tabs.find((t) => t.id === tabId);
      if (target?.pinned) return;
      void store.closeTab(tabId);
    }
  }

  /** Right click on the bar itself; the tabs have a menu of their own. */
  function openBarMenu(e: MouseEvent): void {
    if (e.target instanceof Element && e.target.closest("button, .tab-list-wrap")) return;
    e.preventDefault();
    store.contextMenu = null;
    store.groupContextMenu = null;
    store.tabContextMenu = null;
    store.tabBarMenu = { x: e.clientX, y: e.clientY };
  }

  async function windowAction(action: "minimize" | "maximize" | "close"): Promise<void> {
    if (typeof window === "undefined" || !("__TAURI_INTERNALS__" in window)) return;
    const win = getCurrentWindow();
    if (action === "minimize") {
      await win.minimize();
    } else if (action === "maximize") {
      await win.toggleMaximize();
    } else {
      await win.close();
    }
  }

  const typing = (tab: AppTab): boolean => sessionShares.of(tab)?.viewers.some((v) => v.can_type) ?? false;

  /** What a tab runs, unless it is a script of Nook, such as the one that opens a container. */
  function hintOf(tab: AppTab): string {
    return tab.commandPreview && tab.commandPreview.length <= 300 ? tab.commandPreview : tab.title;
  }
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<header
  class={["titlebar", store.platform === "macos" && "macos"]}
  data-tauri-drag-region
  {inert}
  oncontextmenu={openBarMenu}
>
  {#if store.platform === "macos"}
    <div class="traffic-spacer" data-tauri-drag-region></div>
  {/if}

  {#if !store.tabWindow}
  <button
    class="icon-btn"
    title={tr("Toggle Sidebar (F9)")}
    aria-label={tr("Toggle Sidebar")}
    onclick={() => {
      if (store.settingsOpen) {
        store.settingsOpen = false;
        store.sidebarOpen = true;
      } else {
        store.sidebarOpen = !store.sidebarOpen;
      }
    }}
  >
    <svg viewBox="0 0 18 18" width="15" height="15" fill="none" stroke="currentColor" stroke-width="1.5">
      <rect x="2" y="3" width="14" height="12" rx="2" />
      <line x1="7" y1="3" x2="7" y2="15" />
    </svg>
  </button>
  {/if}

  <div class="tab-strip" role="tablist" bind:this={tabStripEl}>
    {#each store.tabs as tab (tab.id)}
      <div
        data-tab-id={tab.id}
        class={[
          "tab",
          !store.settingsOpen &&
            (store.splitMode === "none"
              ? store.activeTabId === tab.id
              : (store.focusedPane === "primary" && store.activeTabId === tab.id) ||
                (store.focusedPane === "secondary" && store.secondaryTabId === tab.id)) &&
            "active",
          !store.settingsOpen &&
            store.splitMode !== "none" &&
            ((store.focusedPane === "primary" && store.secondaryTabId === tab.id) ||
              (store.focusedPane === "secondary" && store.activeTabId === tab.id)) &&
            "secondary-active",
          tab.pinned && "pinned",
        ]}
        style={tab.tabGroup ? `border-bottom: 2px solid ${tab.tabGroup.color}` : undefined}
        role="tab"
        tabindex="0"
        aria-selected={store.activeTabId === tab.id}
        title={tab.tabGroup ? `[${tab.tabGroup.name}] ${hintOf(tab)}` : hintOf(tab)}
        onclick={() => store.selectTab(tab.id)}
        onauxclick={(e) => handleTabMiddleClick(e, tab.id)}
        oncontextmenu={(e) => {
          e.preventDefault();
          e.stopPropagation();
          store.contextMenu = null;
          store.tabContextMenu = { x: e.clientX, y: e.clientY, tab };
        }}
        onkeydown={(e) => {
          if (e.key === "Enter" || e.key === " ") {
            e.preventDefault();
            store.selectTab(tab.id);
          }
        }}
      >
        {#if tab.kind === "welcome"}
          <svg
            class="tab-icon"
            viewBox="0 0 16 16"
            width="13"
            height="13"
            fill="none"
            stroke="currentColor"
            stroke-width="1.5"
            stroke-linecap="round"
            stroke-linejoin="round"
          >
            <path d="M2.5 7.5 8 3l5.5 4.5" />
            <path d="M4 6.5V13h3V9.5h2V13h3V6.5" />
          </svg>
        {:else if tab.kind === "workspaces_home" || tab.kind === "workspace"}
          <svg
            class="tab-icon"
            viewBox="0 0 16 16"
            width="13"
            height="13"
            fill="none"
            stroke="currentColor"
            stroke-width="1.45"
            stroke-linejoin="round"
          >
            <rect x="2" y="2.5" width="12" height="11" rx="1.4" />
            <path d="M7.5 2.5v11M7.5 8h6.5" />
          </svg>
        {:else if tab.kind === "settings"}
          <svg
            class="tab-icon"
            viewBox="0 0 24 24"
            width="13"
            height="13"
            fill="none"
            stroke="currentColor"
            stroke-width="1.9"
            stroke-linecap="round"
            stroke-linejoin="round"
          >
            <path d="M12.22 2h-.44a2 2 0 0 0-2 2v.18a2 2 0 0 1-1 1.73l-.43.25a2 2 0 0 1-2 0l-.15-.08a2 2 0 0 0-2.73.73l-.22.38a2 2 0 0 0 .73 2.73l.15.1a2 2 0 0 1 1 1.72v.51a2 2 0 0 1-1 1.74l-.15.09a2 2 0 0 0-.73 2.73l.22.38a2 2 0 0 0 2.73.73l.15-.08a2 2 0 0 1 2 0l.43.25a2 2 0 0 1 1 1.73V20a2 2 0 0 0 2 2h.44a2 2 0 0 0 2-2v-.18a2 2 0 0 1 1-1.73l.43-.25a2 2 0 0 1 2 0l.15.08a2 2 0 0 0 2.73-.73l.22-.39a2 2 0 0 0-.73-2.73l-.15-.08a2 2 0 0 1-1-1.74v-.5a2 2 0 0 1 1-1.74l.15-.09a2 2 0 0 0 .73-2.73l-.22-.38a2 2 0 0 0-2.73-.73l-.15.08a2 2 0 0 1-2 0l-.43-.25a2 2 0 0 1-1-1.73V4a2 2 0 0 0-2-2z" />
            <circle cx="12" cy="12" r="3" />
          </svg>
        {:else if tab.kind === "sftp"}
          <svg
            class="tab-icon"
            viewBox="0 0 16 16"
            width="13"
            height="13"
            fill="none"
            stroke="currentColor"
            stroke-width="1.45"
            stroke-linecap="round"
            stroke-linejoin="round"
          >
            <path d="M3 5.5h10M10.5 3 13 5.5 10.5 8M13 10.5H3M5.5 8 3 10.5 5.5 13" />
          </svg>
        {:else if tab.kind === "web"}
          <svg
            class="tab-icon"
            viewBox="0 0 16 16"
            width="13"
            height="13"
            fill="none"
            stroke="currentColor"
            stroke-width="1.4"
          >
            <circle cx="8" cy="8" r="5.5" />
            <path d="M2.5 8h11M8 2.5c1.6 1.7 1.6 9.3 0 11M8 2.5c-1.6 1.7-1.6 9.3 0 11" />
          </svg>
        {:else}
          <span
            class={[
              "status-dot",
              tab.status === "connected" && "connected",
              tab.status === "connecting" && "connecting",
              tab.status === "exited" && "exited",
            ]}
          ></span>
        {/if}

        {#if store.environmentOf(tab.connectionId)}
          <EnvironmentBadge environment={store.environmentOf(tab.connectionId)!} />
        {/if}
        <span class="tab-title">{tab.title}</span>

        {#if tab.activityAlert}
          <span class="activity-mark" title={tr("Reported by the activity monitor")}></span>
        {/if}
        {#if tab.broadcast}
          <span class="tab-badge broadcast" title={tr("Broadcast Input enabled")}>BC</span>
        {/if}
        {#if tab.recording}
          <span class="tab-badge rec" title={tr("Recording")}>●</span>
        {/if}
        {#if sessionShares.of(tab)}
          <span class="tab-badge share" title={typing(tab) ? tr("Somebody can type into it from their browser") : tr("Shared with people in their browsers")}>
            {trn(sessionShares.of(tab)?.viewers.filter((v) => v.allowed).length ?? 0, "{n} watching", "{n} watching")}{typing(tab) ? " ✎" : ""}
          </span>
        {/if}
        {#if store.shareModeOf(tab) !== "none"}
          <span
            class="tab-badge share"
            title={store.shareModeOf(tab) === "read_write" ? tr("Shared with the AI assistant (Read-Write)") : tr("Shared with the AI assistant (Read-Only)")}
          >
            AI{store.shareModeOf(tab) === "read_write" ? " ✎" : ""}
          </span>
        {/if}

        {#if tab.pinned}
          <span class="pin-mark" title={tr("Pinned tab (right-click to unpin)")}>
            <svg viewBox="0 0 16 16" width="11" height="11" fill="none" stroke="currentColor" stroke-width="1.5">
              <path d="m9.8 2.5 3.7 3.7-1.6 1.6-1.1-.4-2.5 2.5.4 1.8-1.3 1.3-2.3-2.3-2.6 2.6-.7-.7 2.6-2.6-2.3-2.3 1.3-1.3 1.8.4 2.5-2.5-.4-1.1 1.6-1.6Z" stroke-linejoin="round" />
            </svg>
          </span>
        {:else}
          <button
            class="tab-close"
            title={tr("Close Tab")}
            aria-label={tr("Close {title}", { title: tab.title })}
            onclick={(e) => {
              e.stopPropagation();
              void store.closeTab(tab.id);
            }}
          >
            <svg viewBox="0 0 12 12" width="10" height="10" fill="none" stroke="currentColor" stroke-width="1.6">
              <path d="M3 3l6 6M9 3l-6 6" stroke-linecap="round" />
            </svg>
          </button>
        {/if}
      </div>
    {/each}
  </div>

  <div class="tab-strip-controls">
    {#if !store.tabWindow}
    <button
      class="icon-btn add-tab-btn"
      title={tr("New Local Shell")}
      aria-label={tr("New Local Shell")}
      onclick={() => void store.openLocalShell()}
    >
      <svg viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.6">
        <path d="M8 3.2v9.6M3.2 8h9.6" stroke-linecap="round" />
      </svg>
    </button>
    {/if}

    {#if store.tabs.length > 1}
      <div class="tab-list-wrap">
        <button
          type="button"
          class={["icon-btn tab-list-btn", tabMenuOpen && "active"]}
          title={tr("All open tabs ({count})", { count: store.tabs.length })}
          aria-label={tr("List all open tabs")}
          aria-expanded={tabMenuOpen}
          onclick={(e) => {
            e.stopPropagation();
            tabMenuOpen = !tabMenuOpen;
          }}
        >
          {#if store.tabs.length >= 6}
            <span class="tab-count">{store.tabs.length}</span>
          {/if}
          <svg viewBox="0 0 12 12" width="11" height="11" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round">
            <path d="M3 4.5 6 7.5 9 4.5" />
          </svg>
        </button>

        {#if tabMenuOpen}
          <!-- svelte-ignore a11y_click_events_have_key_events -->
          <div class="tab-menu-backdrop" role="presentation" onclick={() => (tabMenuOpen = false)}></div>
          <div class="tab-menu" role="menu" {@attach keepInside}>
            {#each store.tabs as t (t.id)}
              <div
                class={["tab-menu-row", store.activeTabId === t.id && !store.settingsOpen && "active"]}
                role="menuitem"
                tabindex="0"
                onclick={() => {
                  store.focusTab(t.id);
                  tabMenuOpen = false;
                }}
                onkeydown={(e) => {
                  if (e.key === "Enter" || e.key === " ") {
                    e.preventDefault();
                    store.focusTab(t.id);
                    tabMenuOpen = false;
                  }
                }}
              >
                <span
                  class={[
                    "status-dot",
                    t.status === "connected" && "connected",
                    t.status === "connecting" && "connecting",
                    t.status === "exited" && "exited",
                  ]}
                ></span>
                <span class="tab-menu-title">{t.title}</span>
                {#if !t.pinned}
                  <button
                    type="button"
                    class="tab-menu-close"
                    aria-label={tr("Close {title}", { title: t.title })}
                    onclick={(e) => {
                      e.stopPropagation();
                      void store.closeTab(t.id);
                    }}
                  >
                    ×
                  </button>
                {/if}
              </div>
            {/each}
          </div>
        {/if}
      </div>
    {/if}
  </div>

  <div class="drag-fill" data-tauri-drag-region></div>

  <div class="right-controls">
    {#if store.tabWindow}
      <button
        class="icon-btn"
        title={tr("Move to Main Window")}
        aria-label={tr("Move to Main Window")}
        onclick={() => void store.moveTabToMainWindow(store.activeTabId)}
      >
        <svg viewBox="0 0 18 18" width="15" height="15" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round">
          <path d="M9 3H4.5A1.5 1.5 0 0 0 3 4.5v9A1.5 1.5 0 0 0 4.5 15h9a1.5 1.5 0 0 0 1.5-1.5V9M15 3 8.5 9.5M8.5 5.5v4h4" />
        </svg>
      </button>
    {:else}
    <button
      class={["icon-btn", store.splitMode === "right" && "active"]}
      title={store.withShortcut(tr("Split Right"), "win.split-vertical")}
      aria-label={tr("Split Right")}
      onclick={() => store.toggleSplit("right")}
    >
      <svg viewBox="0 0 18 18" width="15" height="15" fill="none" stroke="currentColor" stroke-width="1.5">
        <rect x="2" y="3" width="14" height="12" rx="2" />
        <line x1="9" y1="3" x2="9" y2="15" />
      </svg>
    </button>
    <button
      class={["icon-btn", store.splitMode === "down" && "active"]}
      title={store.withShortcut(tr("Split Down"), "win.split-horizontal")}
      aria-label={tr("Split Down")}
      onclick={() => store.toggleSplit("down")}
    >
      <svg viewBox="0 0 18 18" width="15" height="15" fill="none" stroke="currentColor" stroke-width="1.5">
        <rect x="2" y="3" width="14" height="12" rx="2" />
        <line x1="2" y1="9" x2="16" y2="9" />
      </svg>
    </button>
    {/if}

    {#if store.platform !== "macos"}
      <span class="win-sep" aria-hidden="true"></span>
      <button
        class="icon-btn win-btn"
        title={tr("Minimize")}
        aria-label={tr("Minimize window")}
        onclick={() => void windowAction("minimize")}
      >
        <svg viewBox="0 0 14 14" width="12" height="12" fill="none" stroke="currentColor" stroke-width="1.5">
          <path d="M2.5 7h9" stroke-linecap="round" />
        </svg>
      </button>
      <button
        class="icon-btn win-btn"
        title={tr("Maximize / Restore")}
        aria-label={tr("Maximize or restore window")}
        onclick={() => void windowAction("maximize")}
      >
        <svg viewBox="0 0 14 14" width="11" height="11" fill="none" stroke="currentColor" stroke-width="1.4">
          <rect x="2.5" y="2.5" width="9" height="9" rx="1.2" />
        </svg>
      </button>
      <button
        class="icon-btn win-btn win-close"
        title={tr("Close")}
        aria-label={tr("Close window")}
        onclick={() => void windowAction("close")}
      >
        <svg viewBox="0 0 14 14" width="11" height="11" fill="none" stroke="currentColor" stroke-width="1.6">
          <path d="M3 3l8 8M11 3l-8 8" stroke-linecap="round" />
        </svg>
      </button>
    {/if}
  </div>
</header>

<style>
  .titlebar {
    height: var(--titlebar-height);
    background: var(--bg-chrome);
    border-bottom: 1px solid var(--border-subtle);
    display: flex;
    align-items: center;
    padding: 0 10px 0 8px;
    gap: 6px;
    flex-shrink: 0;
  }

  .traffic-spacer {
    width: 68px;
    height: 100%;
    flex-shrink: 0;
  }

  .icon-btn {
    width: 26px;
    height: 26px;
    border-radius: 6px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: var(--text-secondary);
    transition: background-color 0.12s ease, color 0.12s ease;
    flex-shrink: 0;
  }

  .icon-btn:hover {
    background: var(--bg-elevated);
    color: var(--text-primary);
  }

  .icon-btn.active {
    background: rgba(47, 109, 246, 0.2);
    color: var(--text-primary);
  }

  .tab-strip {
    display: flex;
    align-items: center;
    gap: 4px;
    min-width: 0;
    overflow-x: auto;
    scrollbar-width: none;
  }

  .tab-strip::-webkit-scrollbar {
    display: none;
  }

  .tab-strip-controls {
    display: inline-flex;
    align-items: center;
    gap: 2px;
    flex-shrink: 0;
  }

  .tab-list-wrap {
    position: relative;
    display: inline-flex;
    align-items: center;
  }

  .tab-list-btn {
    width: auto;
    min-width: 24px;
    padding: 0 5px;
    gap: 3px;
  }

  .tab-count {
    font-size: 10.5px;
    font-weight: 600;
    font-variant-numeric: tabular-nums;
  }

  .tab-menu-backdrop {
    position: fixed;
    inset: 0;
    z-index: 140;
  }

  .tab-menu {
    position: absolute;
    top: calc(100% + 6px);
    z-index: 150;
    min-width: 230px;
    max-width: 320px;
    max-height: 360px;
    overflow-y: auto;
    padding: 5px;
    border-radius: 9px;
    background: var(--bg-surface);
    border: 1px solid var(--border-strong);
    box-shadow: 0 14px 34px rgba(0, 0, 0, 0.35);
    display: flex;
    flex-direction: column;
    gap: 1px;
  }

  .tab-menu-row {
    display: flex;
    align-items: center;
    gap: 8px;
    height: 28px;
    padding: 0 8px;
    border-radius: 6px;
    font-size: 12.5px;
    color: var(--text-secondary);
    cursor: pointer;
  }

  .tab-menu-row:hover {
    background: var(--bg-hover);
    color: var(--text-primary);
  }

  .tab-menu-row.active {
    background: var(--bg-active-row);
    color: var(--text-primary);
    font-weight: 500;
  }

  .tab-menu-title {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .tab-menu-close {
    width: 18px;
    height: 18px;
    border-radius: 4px;
    color: var(--text-muted);
    font-size: 14px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }

  .tab-menu-close:hover {
    background: var(--bg-elevated);
    color: var(--text-primary);
  }

  .tab {
    height: 28px;
    padding: 0 8px 0 10px;
    border-radius: 6px;
    display: inline-flex;
    align-items: center;
    gap: 7px;
    color: var(--text-secondary);
    background: transparent;
    border: 1px solid transparent;
    cursor: pointer;
    max-width: 200px;
    flex-shrink: 0;
    transition: background-color 0.12s ease, color 0.12s ease, border-color 0.12s ease;
  }

  .tab:hover {
    background: var(--bg-hover);
    color: var(--text-primary);
  }

  .tab.active {
    background: var(--bg-elevated);
    border-color: var(--border-strong);
    color: var(--text-primary);
  }

  .tab.secondary-active {
    background: var(--bg-surface);
    border-color: var(--border-subtle);
    color: var(--text-primary);
  }

  /* There the elevated grey is almost the one of the bar. */
  :global(:root[data-theme="light"]) .tab.active {
    background: var(--bg-surface);
    box-shadow: 0 1px 3px rgba(0, 0, 0, 0.14);
  }

  :global(:root[data-theme="light"]) .tab.secondary-active {
    background: var(--bg-active-row);
  }

  .tab-icon {
    color: var(--text-secondary);
    flex-shrink: 0;
  }

  .tab.active .tab-icon {
    color: var(--text-primary);
  }

  .status-dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    flex-shrink: 0;
  }

  .status-dot.connected {
    background: var(--status-green);
    box-shadow: 0 0 6px rgba(56, 211, 153, 0.45);
  }

  .status-dot.connecting {
    background: var(--status-amber);
  }

  .status-dot.exited {
    background: var(--status-red);
  }

  .tab-title {
    font-size: 12.5px;
    font-weight: 500;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .tab-close {
    width: 18px;
    height: 18px;
    border-radius: 4px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: var(--text-muted);
    opacity: 0.7;
    transition: background-color 0.12s ease, color 0.12s ease, opacity 0.12s ease;
  }

  .tab:hover .tab-close,
  .tab.active .tab-close {
    opacity: 1;
  }

  .tab-close:hover {
    background: color-mix(in srgb, var(--text-primary) 10%, transparent);
    color: var(--text-primary);
  }

  .pin-mark {
    display: inline-flex;
    align-items: center;
    color: var(--accent-orange);
    flex-shrink: 0;
  }

  .tab-badge {
    font-size: 10px;
    font-weight: 700;
    padding: 1px 5px;
    border-radius: 5px;
    line-height: 1.25;
    letter-spacing: 0.03em;
    flex-shrink: 0;
  }

  .activity-mark {
    flex-shrink: 0;
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--accent-orange);
  }

  .tab-badge.broadcast {
    background: rgba(255, 82, 0, 0.14);
    border: 1px solid rgba(255, 107, 43, 0.42);
    color: #ff7324;
  }

  .tab-badge.rec {
    background: rgba(241, 92, 92, 0.2);
    color: var(--status-red);
  }

  .tab-badge.share {
    background: color-mix(in srgb, var(--accent-blue) 20%, transparent);
    color: color-mix(in srgb, var(--accent-blue) 45%, var(--text-primary));
  }

  .add-tab-btn {
    margin-left: 2px;
  }

  .drag-fill {
    flex: 1;
    height: 100%;
    min-width: 24px;
  }

  .right-controls {
    display: flex;
    align-items: center;
    gap: 2px;
    flex-shrink: 0;
  }

  .win-sep {
    width: 1px;
    height: 16px;
    background: var(--border-subtle);
    margin: 0 4px;
  }

  .win-close:hover {
    background: rgba(241, 92, 92, 0.22);
    color: var(--status-red);
  }
</style>
