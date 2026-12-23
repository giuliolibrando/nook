<script lang="ts">
  import { onMount } from "svelte";
  import TitleBar from "./components/TitleBar.svelte";
  import ActivityRail from "./components/ActivityRail.svelte";
  import Sidebar from "./components/Sidebar.svelte";
  import WelcomeView from "./components/WelcomeView.svelte";
  import SettingsView from "./components/SettingsView.svelte";
  import TerminalView from "./components/TerminalView.svelte";
  import RemoteDesktopView from "./components/RemoteDesktopView.svelte";
  import SftpBrowserView from "./components/SftpBrowserView.svelte";
  import WebBookmarkView from "./components/WebBookmarkView.svelte";
  import QuickConnectModal from "./components/QuickConnectModal.svelte";
  import NewConnectionPickerModal from "./components/NewConnectionPickerModal.svelte";
  import ConnectionModal from "./components/ConnectionModal.svelte";
  import GroupModal from "./components/GroupModal.svelte";
  import ImportModal from "./components/ImportModal.svelte";
  import CommandPalette from "./components/CommandPalette.svelte";
  import ConnectionContextMenu from "./components/ConnectionContextMenu.svelte";
  import ConnectionActionModal from "./components/ConnectionActionModal.svelte";
  import GroupContextMenu from "./components/GroupContextMenu.svelte";
  import TabContextMenu from "./components/TabContextMenu.svelte";
  import TabActionModal from "./components/TabActionModal.svelte";
  import McpApprovalModal from "./components/McpApprovalModal.svelte";
  import VaultUnlockModal from "./components/VaultUnlockModal.svelte";
  import { store } from "./lib/stores.svelte";

  let searchInput = $state<HTMLInputElement | null>(null);

  function paneSlot(tabId: string): "primary" | "secondary" | "hidden" {
    if (tabId === store.activeTabId) return "primary";
    if (store.splitMode !== "none" && tabId === store.secondaryTabId) return "secondary";
    return "hidden";
  }

  function splitPaneLabel(tab: (typeof store.tabs)[number]): string {
    if (tab.protocol && tab.kind !== "welcome" && tab.kind !== "settings") {
      const proto = tab.protocol.toUpperCase();
      if (!tab.title.toUpperCase().includes(proto)) {
        return `${tab.title} (${proto})`;
      }
    }
    return tab.title;
  }

  function splitPaneDotClass(tab: (typeof store.tabs)[number]): string {
    if (tab.kind === "welcome" || tab.kind === "settings") return "blue";
    if (tab.status === "exited") return "red";
    if (tab.status === "connecting") return "amber";
    return "green";
  }

  function handleGlobalKeydown(e: KeyboardEvent): void {
    // Let focused remote desktop canvases receive all shortcuts (Ctrl+W, Ctrl+F, F9, etc.).
    if (
      document.activeElement instanceof HTMLElement &&
      document.activeElement.dataset.remoteCanvas === "true"
    ) {
      return;
    }

    const mod = e.ctrlKey || e.metaKey;
    const key = e.key.toLowerCase();

    if (e.key === "F9") {
      e.preventDefault();
      if (store.settingsOpen) {
        store.settingsOpen = false;
        store.sidebarOpen = true;
      } else {
        store.sidebarOpen = !store.sidebarOpen;
      }
      return;
    }

    if (mod && !e.shiftKey && key === "p") {
      e.preventDefault();
      store.commandPaletteOpen = !store.commandPaletteOpen;
      return;
    }

    if (mod && !e.shiftKey && key === "n") {
      e.preventDefault();
      store.openNewConnectionModal();
      return;
    }

    if (mod && !e.shiftKey && key === ",") {
      e.preventDefault();
      store.toggleSettings();
      return;
    }

    if (mod && !e.shiftKey && key === "f") {
      e.preventDefault();
      store.settingsOpen = false;
      store.activeRail = "connections";
      store.sidebarOpen = true;
      requestAnimationFrame(() => searchInput?.focus());
      return;
    }

    if ((e.ctrlKey && e.altKey && key === "q") || (mod && e.shiftKey && key === "q")) {
      e.preventDefault();
      store.quickConnectOpen = true;
      return;
    }

    if ((e.ctrlKey && e.altKey && key === "t") || (mod && e.shiftKey && key === "t")) {
      e.preventDefault();
      void store.openLocalShell();
      return;
    }

    if (mod && e.shiftKey && key === "s") {
      e.preventDefault();
      store.toggleSplit("right");
      return;
    }

    if (mod && e.shiftKey && key === "h") {
      e.preventDefault();
      store.toggleSplit("down");
      return;
    }

    if (e.key === "Escape" && store.settingsOpen) {
      const ae = document.activeElement;
      const inField =
        ae instanceof HTMLInputElement ||
        ae instanceof HTMLTextAreaElement ||
        ae instanceof HTMLSelectElement;
      if (
        !inField &&
        !store.quickConnectOpen &&
        !store.commandPaletteOpen &&
        !store.importModalOpen &&
        !store.connectionModalOpen &&
        !store.groupModalOpen &&
        !store.newConnectionPickerOpen
      ) {
        e.preventDefault();
        store.closeSettings();
        return;
      }
    }

    if (mod && !e.shiftKey && key === "w") {
      e.preventDefault();
      if (store.settingsOpen) {
        store.closeSettings();
        return;
      }
      const target =
        store.splitMode !== "none" && store.focusedPane === "secondary" && store.secondaryTabId
          ? store.secondaryTabId
          : store.activeTabId;
      void store.closeTab(target);
      return;
    }

    // Selected sidebar connection shortcuts (^E, F2, ^M, ^D) when not typing inside an input or terminal.
    const activeEl = document.activeElement;
    const inTextOrTerminal =
      activeEl instanceof HTMLInputElement ||
      activeEl instanceof HTMLTextAreaElement ||
      activeEl instanceof HTMLSelectElement ||
      (activeEl instanceof HTMLElement && activeEl.closest(".xterm") !== null);
    if (!inTextOrTerminal && store.selectedConnectionId && !store.connectionModalOpen && !store.connectionActionModal) {
      const selected = store.connections.find((c) => c.id === store.selectedConnectionId);
      if (selected) {
        if (e.key === "F2") {
          e.preventDefault();
          store.openConnectionActionModal("rename", selected);
          return;
        }
        if (mod && !e.shiftKey && key === "e") {
          e.preventDefault();
          store.openEditConnectionModal(selected);
          return;
        }
        if (mod && !e.shiftKey && key === "m") {
          e.preventDefault();
          store.openConnectionActionModal("move", selected);
          return;
        }
        if (mod && !e.shiftKey && key === "d") {
          e.preventDefault();
          void store.duplicateConnectionById(selected);
          return;
        }
      }
    }
  }

  function closeContextMenu(): void {
    if (store.contextMenu) {
      store.contextMenu = null;
    }
    if (store.groupContextMenu) {
      store.groupContextMenu = null;
    }
    if (store.tabContextMenu) {
      store.tabContextMenu = null;
    }
  }

  function handleGlobalContextMenu(e: MouseEvent): void {
    const target = e.target;
    if (target instanceof HTMLElement) {
      if (
        target.tagName === "INPUT" ||
        target.tagName === "TEXTAREA" ||
        target.isContentEditable ||
        target.closest(".xterm")
      ) {
        return;
      }
    }
    e.preventDefault();
  }

  onMount(() => {
    void store.bootstrap();
  });
</script>

<svelte:window
  onkeydown={handleGlobalKeydown}
  onclick={closeContextMenu}
  oncontextmenu={handleGlobalContextMenu}
/>

<div class="shell">
  <TitleBar />

  <div class="workspace">
    <ActivityRail />
    <Sidebar bind:searchInput />

    {#if store.settingsOpen}
      <div class="settings-stage">
        <SettingsView />
      </div>
    {/if}

    <main
      class={[
        "stage",
        store.settingsOpen && "hidden",
        store.splitMode === "right" && "split-right",
        store.splitMode === "down" && "split-down",
      ]}
    >
      {#each store.tabs as tab (tab.id)}
        {#if paneSlot(tab.id) !== "hidden" || tab.kind === "terminal" || tab.kind === "desktop" || tab.kind === "sftp" || tab.kind === "web"}
          <!-- svelte-ignore a11y_no_static_element_interactions -->
          <div
            class={[
              "pane-slot",
              paneSlot(tab.id) === "hidden" && "hidden",
              store.splitMode !== "none" && paneSlot(tab.id) === "primary" && "split-primary",
              store.splitMode !== "none" && paneSlot(tab.id) === "secondary" && "split-secondary",
              store.splitMode !== "none" && store.focusedPane === paneSlot(tab.id) && "pane-focused",
            ]}
            onmousedown={() => {
              const s = paneSlot(tab.id);
              if (s === "primary" || s === "secondary") {
                store.focusedPane = s;
              }
            }}
          >
            {#if store.splitMode !== "none" && paneSlot(tab.id) !== "hidden"}
              <div class="pane-bar">
                <span class="pane-title">
                  <span class={["pane-dot", splitPaneDotClass(tab)]}></span>
                  {splitPaneLabel(tab)}
                </span>
                {#if paneSlot(tab.id) === "secondary"}
                  <button
                    class="pane-close"
                    title="Close Split View"
                    onclick={(e) => {
                      e.stopPropagation();
                      store.closeSplit();
                    }}
                  >
                    ×
                  </button>
                {/if}
              </div>
            {/if}

            {#if tab.kind === "welcome"}
              <WelcomeView />
            {:else if tab.kind === "settings"}
              <SettingsView />
            {:else if tab.kind === "desktop"}
              <RemoteDesktopView
                {tab}
                visible={paneSlot(tab.id) !== "hidden"}
                focused={store.splitMode === "none" ? paneSlot(tab.id) === "primary" : store.focusedPane === paneSlot(tab.id)}
              />
            {:else if tab.kind === "sftp"}
              <SftpBrowserView {tab} visible={paneSlot(tab.id) !== "hidden"} />
            {:else if tab.kind === "web"}
              <WebBookmarkView {tab} visible={paneSlot(tab.id) !== "hidden"} />
            {:else}
              <TerminalView
                {tab}
                visible={paneSlot(tab.id) !== "hidden"}
                focused={store.splitMode === "none" ? paneSlot(tab.id) === "primary" : store.focusedPane === paneSlot(tab.id)}
              />
            {/if}
          </div>
        {/if}
      {/each}

      {#if store.splitMode !== "none" && !store.secondaryTabId}
        <!-- svelte-ignore a11y_no_static_element_interactions -->
        <div
          class={["pane-slot", "split-secondary", store.focusedPane === "secondary" && "pane-focused"]}
          onmousedown={() => (store.focusedPane = "secondary")}
        >
          <div class="pane-bar">
            <span class="pane-title">
              <span class="pane-dot green"></span>
              Select Tab
            </span>
            <button class="pane-close" title="Close Split View" onclick={() => store.closeSplit()}>
              ×
            </button>
          </div>
          <div class="empty-split">
            <p>Pick a tab or launch a session in this pane</p>
            <div class="split-actions">
              <button class="split-btn" onclick={() => void store.openLocalShell()}>
                + Local Shell
              </button>
              <button class="split-btn" onclick={() => (store.quickConnectOpen = true)}>
                Quick Connect
              </button>
            </div>
            {#if store.tabs.length > 1}
              <div class="tab-picks">
                {#each store.tabs.filter((t) => t.id !== store.activeTabId) as candidate (candidate.id)}
                  <button
                    class="pick-chip"
                    onclick={() => (store.secondaryTabId = candidate.id)}
                  >
                    {candidate.title}
                  </button>
                {/each}
              </div>
            {/if}
          </div>
        </div>
      {/if}
    </main>
  </div>

  <QuickConnectModal />
  <NewConnectionPickerModal />
  <ConnectionModal />
  <GroupModal />
  <ImportModal />
  <CommandPalette />
  <ConnectionContextMenu />
  <ConnectionActionModal />
  <GroupContextMenu />
  <TabContextMenu />
  <TabActionModal />
  <McpApprovalModal />
  <VaultUnlockModal />

  {#if store.toast}
    <div class={["toast", store.toast.kind === "error" && "error"]} role="status">
      {store.toast.message}
    </div>
  {/if}
</div>

<style>
  .shell {
    width: 100%;
    height: 100%;
    display: flex;
    flex-direction: column;
    overflow: hidden;
    background: var(--bg-app);
  }

  .workspace {
    flex: 1;
    display: flex;
    min-height: 0;
    min-width: 0;
  }

  .settings-stage {
    flex: 1;
    display: flex;
    min-width: 0;
    min-height: 0;
    background: var(--bg-app);
  }

  .stage {
    flex: 1;
    display: flex;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
    background: var(--bg-app);
  }

  .stage.hidden {
    display: none;
  }

  .stage.split-right {
    flex-direction: row;
    gap: 4px;
    padding: 4px;
  }

  .stage.split-down {
    flex-direction: column;
    gap: 4px;
    padding: 4px;
  }

  .pane-slot {
    flex: 1;
    display: flex;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
    overflow: hidden;
  }

  .pane-slot.hidden {
    display: none;
  }

  .pane-slot.split-primary {
    order: 0;
    border-radius: 8px;
    border: 1px solid var(--border-subtle);
  }

  .pane-slot.split-secondary {
    order: 1;
    border-radius: 8px;
    border: 1px solid var(--border-subtle);
  }

  .pane-slot.split-primary.pane-focused,
  .pane-slot.split-secondary.pane-focused {
    border-color: var(--border-strong);
  }

  .pane-bar {
    height: 28px;
    padding: 0 8px 0 11px;
    display: flex;
    align-items: center;
    justify-content: space-between;
    font-size: 12px;
    font-weight: 500;
    color: var(--text-secondary);
    background: var(--bg-chrome);
    border-bottom: 1px solid var(--border-subtle);
    flex-shrink: 0;
  }

  .pane-slot.pane-focused .pane-bar {
    color: var(--text-primary);
  }

  .pane-title {
    display: inline-flex;
    align-items: center;
    gap: 7px;
  }

  .pane-dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    flex-shrink: 0;
  }

  .pane-dot.blue {
    background: var(--accent-blue);
  }

  .pane-dot.green {
    background: var(--status-green);
  }

  .pane-dot.amber {
    background: var(--status-amber);
  }

  .pane-dot.red {
    background: var(--status-red);
  }

  .pane-close {
    width: 18px;
    height: 18px;
    border-radius: 4px;
    color: var(--text-secondary);
    font-size: 14px;
  }

  .pane-close:hover {
    background: rgba(255, 255, 255, 0.1);
    color: var(--text-primary);
  }

  .empty-split {
    flex: 1;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 12px;
    color: var(--text-muted);
    padding: 24px;
  }

  .empty-split p {
    margin: 0;
    font-size: 13px;
  }

  .split-actions,
  .tab-picks {
    display: flex;
    flex-wrap: wrap;
    justify-content: center;
    gap: 8px;
  }

  .split-btn,
  .pick-chip {
    padding: 6px 12px;
    border-radius: 7px;
    background: var(--bg-surface);
    border: 1px solid var(--border-strong);
    color: var(--text-primary);
    font-size: 12px;
  }

  .split-btn:hover,
  .pick-chip:hover {
    background: var(--bg-elevated);
  }

  .toast {
    position: fixed;
    left: 50%;
    bottom: 18px;
    transform: translateX(-50%);
    padding: 8px 14px;
    border-radius: 8px;
    background: #202026;
    border: 1px solid var(--border-strong);
    border-left: 3px solid var(--accent-blue);
    color: var(--text-primary);
    font-size: 12.5px;
    box-shadow: 0 12px 30px rgba(0, 0, 0, 0.45);
    z-index: 200;
    max-width: min(520px, calc(100vw - 32px));
  }

  .toast.error {
    border-left-color: var(--status-red);
  }
</style>
