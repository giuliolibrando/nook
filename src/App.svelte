<script lang="ts">
  import { sessionShares } from "./lib/sessionShares.svelte";
  import { cloudSync } from "./lib/cloudSync.svelte";
  import { tr, trBackend } from "./lib/i18n.svelte";
  import { protocolLabel } from "./lib/protocol";
  import { onMount, tick } from "svelte";
  import TitleBar from "./components/TitleBar.svelte";
  import ActivityRail from "./components/ActivityRail.svelte";
  import Sidebar from "./components/Sidebar.svelte";
  import WelcomeView from "./components/WelcomeView.svelte";
  import SettingsView from "./components/SettingsView.svelte";
  import TerminalSession from "./components/TerminalSession.svelte";
  import RemoteDesktopView from "./components/RemoteDesktopView.svelte";
  import SftpBrowserView from "./components/SftpBrowserView.svelte";
  import SpiceView from "./components/SpiceView.svelte";
  import WebBookmarkView from "./components/WebBookmarkView.svelte";
  import FileTransferPopup from "./components/FileTransferPopup.svelte";
  import ScreenshotPreviewModal from "./components/ScreenshotPreviewModal.svelte";
  import SessionShareModal from "./components/SessionShareModal.svelte";
  import RecordingsModal from "./components/RecordingsModal.svelte";
  import QuickConnectModal from "./components/QuickConnectModal.svelte";
  import NewConnectionPickerModal from "./components/NewConnectionPickerModal.svelte";
  import ContainerPickerModal from "./components/ContainerPickerModal.svelte";
  import ConnectionModal from "./components/ConnectionModal.svelte";
  import FolderModal from "./components/FolderModal.svelte";
  import GroupModal from "./components/GroupModal.svelte";
  import ExportModal from "./components/ExportModal.svelte";
  import { appLock } from "./lib/appLock.svelte";
  import DiagnosisModal from "./components/DiagnosisModal.svelte";
  import ImportModal from "./components/ImportModal.svelte";
  import CommandPalette from "./components/CommandPalette.svelte";
  import ConnectionContextMenu from "./components/ConnectionContextMenu.svelte";
  import ConnectionIcon from "./components/ConnectionIcon.svelte";
  import ConnectionActionModal from "./components/ConnectionActionModal.svelte";
  import GroupContextMenu from "./components/GroupContextMenu.svelte";
  import TabBarContextMenu from "./components/TabBarContextMenu.svelte";
  import TabContextMenu from "./components/TabContextMenu.svelte";
  import TabActionModal from "./components/TabActionModal.svelte";
  import McpApprovalModal from "./components/McpApprovalModal.svelte";
  import VaultUnlockModal from "./components/VaultUnlockModal.svelte";
  import HostKeyModal from "./components/HostKeyModal.svelte";
  import ScriptEditorModal from "./components/ScriptEditorModal.svelte";
  import WorkspaceModal from "./components/WorkspaceModal.svelte";
  import WorkspacesHomeView from "./components/WorkspacesHomeView.svelte";
  import WorkspaceView from "./components/WorkspaceView.svelte";
  import EnvironmentDialog from "./components/EnvironmentDialog.svelte";
  import DialogHost from "./components/DialogHost.svelte";
  import { isTauriRuntime, markFrontendReady, onMenuAction, onQuitRequested, type MenuAction, quitApp } from "./lib/api";
  import { dialogs } from "./lib/dialogs.svelte";
  import { hasFiles } from "./lib/droppedFiles";
  import { SELECTED_CONNECTION_ACTIONS } from "./lib/shortcuts";
  import { store } from "./lib/stores.svelte";
  import { onServerBrowserClosed } from "./lib/serverBrowser";
  import { onMcpOpenConnection, onSettingsChanged } from "./lib/api";
  import { onTabWindows, reportTabWindow } from "./lib/tabWindows";
  import type { AppTab } from "./lib/types";

  let searchInput = $state<HTMLInputElement | null>(null);
  let splitDropActive = $state(false);
  let splitPaneDrag = $state<{
    fromSlot: "primary" | "secondary";
    title: string;
    x: number;
    y: number;
    overSlot: "primary" | "secondary" | null;
  } | null>(null);

  function findSplitSlotAtPoint(x: number, y: number): "primary" | "secondary" | null {
    if (typeof document === "undefined" || !document.elementsFromPoint) return null;
    for (const el of document.elementsFromPoint(x, y)) {
      if (el instanceof HTMLElement) {
        const slot = el.dataset.splitPane;
        if (slot === "primary" || slot === "secondary") return slot;
      }
    }
    return null;
  }

  function startSplitPaneDrag(
    fromSlot: "primary" | "secondary",
    title: string,
    e: PointerEvent,
  ): void {
    if (e.button !== 0 || typeof window === "undefined" || !store.secondaryTabId) return;
    if ((e.target as HTMLElement | null)?.closest("button")) return;
    e.preventDefault();
    const startX = e.clientX;
    const startY = e.clientY;
    let active = false;

    const onMove = (ev: PointerEvent) => {
      if (!active && Math.hypot(ev.clientX - startX, ev.clientY - startY) >= 6) {
        active = true;
      }
      if (active) {
        const hit = findSplitSlotAtPoint(ev.clientX, ev.clientY);
        splitPaneDrag = {
          fromSlot,
          title,
          x: ev.clientX,
          y: ev.clientY,
          overSlot: hit && hit !== fromSlot ? hit : null,
        };
      }
    };

    const onUp = (ev: PointerEvent) => {
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
      window.removeEventListener("pointercancel", onUp);
      if (active) {
        const target = findSplitSlotAtPoint(ev.clientX, ev.clientY);
        splitPaneDrag = null;
        if (target && target !== fromSlot) {
          store.swapSplitPanes();
          store.focusedPane = target;
        }
      }
    };

    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
    window.addEventListener("pointercancel", onUp);
  }

  function handleSplitDragOver(e: DragEvent): void {
    const hasConn =
      Boolean(store.draggingConnectionId) ||
      Boolean(e.dataTransfer?.types.includes("text/plain"));
    if (!hasConn) return;
    e.preventDefault();
    if (e.dataTransfer) e.dataTransfer.dropEffect = "move";
    splitDropActive = true;
  }

  function handleSplitDragLeave(e: DragEvent): void {
    const current = e.currentTarget as HTMLElement | null;
    const related = e.relatedTarget as Node | null;
    if (current && related && current.contains(related)) return;
    splitDropActive = false;
  }

  function handleSplitDrop(e: DragEvent): void {
    e.preventDefault();
    splitDropActive = false;
    const connId =
      store.draggingConnectionId || e.dataTransfer?.getData("text/plain") || "";
    store.draggingConnectionId = null;
    if (!connId) return;
    const conn = store.connections.find((c) => c.id === connId);
    if (!conn) return;
    store.focusedPane = "secondary";
    void store.openConnection(conn);
  }

  function paneSlot(tabId: string): "primary" | "secondary" | "hidden" {
    if (tabId === store.activeTabId) return "primary";
    if (store.splitMode !== "none" && tabId === store.secondaryTabId) return "secondary";
    return "hidden";
  }

  function splitPaneLabel(tab: (typeof store.tabs)[number]): string {
    if (tab.protocol && tab.kind !== "welcome" && tab.kind !== "settings") {
      const proto = protocolLabel(tab.protocol);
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

  function closeFocusedTab(): void {
    if (store.settingsOpen) store.closeSettings();
    else void store.closeTab(store.focusedTabId());
  }

  function handleMenuAction(action: MenuAction): void {
    // A dialog is open: the page behind it must not change.
    if (hasOpenModal) return;
    switch (action) {
      case "new-connection":
        store.openNewConnectionModal();
        break;
      case "quick-connect":
        store.quickConnectOpen = true;
        break;
      case "new-shell":
        void store.openLocalShell();
        break;
      case "import":
        store.importModalOpen = true;
        break;
      case "export":
        store.exportTarget = {};
        break;
      case "close-tab":
        closeFocusedTab();
        break;
    }
  }

  // The sidebar shows the connection of the session on screen.
  const sessionConnectionId = $derived.by(() => {
    const active = store.tabs.find((t) => t.id === store.activeTabId);
    const session = active?.kind === "workspace" ? store.activePane(active) : active;
    return session?.connectionId;
  });
  $effect(() => {
    if (sessionConnectionId) store.selectedConnectionId = sessionConnectionId;
  });

  function handleGlobalKeydown(e: KeyboardEvent): void {
    // A focused remote desktop receives all shortcuts, unless the user wants them for the app.
    if (
      document.activeElement instanceof HTMLElement &&
      document.activeElement.dataset.remoteCanvas === "true" &&
      !store.takesKeyFromSession(e)
    ) {
      return;
    }

    const action = store.shortcutAction(e);

    // A dialog or a form is on screen: the shortcuts below must not act on the page behind it.
    if (hasOpenModal) {
      if (action === "win.command-palette" && store.commandPaletteOpen) {
        e.preventDefault();
        store.commandPaletteOpen = false;
      } else if (action && !(store.platform === "macos" && e.ctrlKey)) {
        // Nor may the web view print or search; Ctrl moves the text cursor on macOS.
        e.preventDefault();
      }
      return;
    }

    if (e.key === "Escape" && store.settingsOpen && !e.defaultPrevented) {
      const ae = document.activeElement;
      const inField =
        ae instanceof HTMLInputElement ||
        ae instanceof HTMLTextAreaElement ||
        ae instanceof HTMLSelectElement;
      if (!inField) {
        e.preventDefault();
        store.closeSettings();
      }
      return;
    }

    if (action && runShortcut(action, e.metaKey)) e.preventDefault();
  }

  /** What the shortcuts do in a window that only has moved tabs. */
  const TAB_WINDOW_ACTIONS = new Set(["win.lock", "win.find-in-terminal", "win.reconnect-pane", "win.close-tab", "win.next-tab", "win.prev-tab"]);

  /** The session the user is working in. */
  function focusedSession(): AppTab | null | undefined {
    const targetId = store.focusedTabId();
    const targetTab = store.tabs.find((t) => t.id === targetId);
    return targetTab?.kind === "workspace" ? store.activePane(targetTab) : targetTab;
  }

  /** Runs the action of a shortcut; false when it does not apply here. */
  function runShortcut(action: string, withCommand: boolean): boolean {
    if (store.tabWindow && !TAB_WINDOW_ACTIONS.has(action)) return false;
    if (SELECTED_CONNECTION_ACTIONS.has(action)) return runConnectionShortcut(action, withCommand);
    switch (action) {
      case "win.toggle-sidebar":
        if (store.settingsOpen) {
          store.settingsOpen = false;
          store.sidebarOpen = true;
        } else {
          store.sidebarOpen = !store.sidebarOpen;
        }
        return true;
      case "win.command-palette":
        store.commandPaletteOpen = true;
        return true;
      case "win.new-connection":
        store.openNewConnectionModal();
        return true;
      case "win.import":
        store.importModalOpen = true;
        return true;
      case "win.export":
        store.exportTarget = {};
        return true;
      case "win.settings":
        store.toggleSettings();
        return true;
      case "win.search":
        store.settingsOpen = false;
        store.activeRail = "connections";
        store.sidebarOpen = true;
        requestAnimationFrame(() => searchInput?.focus());
        return true;
      case "win.quick-connect":
        store.quickConnectOpen = true;
        return true;
      case "win.lock":
        if (!appLock.status.enabled) return false;
        void appLock.lock();
        return true;
      case "win.local-shell":
        void store.openLocalShell();
        return true;
      case "win.split-vertical":
        store.toggleSplit("right");
        return true;
      case "win.split-horizontal":
        store.toggleSplit("down");
        return true;
      case "win.find-in-terminal":
        return store.findInTerminal(focusedSession()?.id);
      case "win.reconnect-pane": {
        const session = focusedSession();
        if (session?.kind !== "terminal") return false;
        void store.reconnectTab(session.id);
        return true;
      }
      case "win.close-tab":
        closeFocusedTab();
        return true;
      case "win.next-tab":
        store.focusNextTab(1);
        return true;
      case "win.prev-tab":
        store.focusNextTab(-1);
        return true;
      default:
        return false;
    }
  }

  /**
   * Acts on the connection of the session on screen, or on the selected one while the user is in
   * the list. Not while the user is typing, but a terminal has no use for the Command key.
   */
  function runConnectionShortcut(action: string, withCommand: boolean): boolean {
    const activeEl = document.activeElement;
    const inTerminal = activeEl instanceof HTMLElement && activeEl.closest(".xterm") !== null;
    const inText =
      !inTerminal &&
      (activeEl instanceof HTMLInputElement ||
        activeEl instanceof HTMLTextAreaElement ||
        activeEl instanceof HTMLSelectElement);
    if (inText || (inTerminal && !withCommand)) return false;
    const inList = activeEl instanceof HTMLElement && activeEl.closest(".sidebar") !== null;
    const onScreen = inList || store.settingsOpen ? undefined : focusedSession()?.connectionId;
    const selected = store.connections.find((c) => c.id === (onScreen ?? store.selectedConnectionId));
    if (!selected) return false;
    const several = !onScreen && store.selectedConnectionIds.length > 1;
    switch (action) {
      case "win.rename-connection":
        store.openConnectionActionModal("rename", selected);
        return true;
      case "win.edit-connection":
        if (several) store.openConnectionActionModal("change_several", selected);
        else store.openEditConnectionModal(selected);
        return true;
      case "win.move-to-group":
        store.openConnectionActionModal(several ? "move_several" : "move", selected);
        return true;
      case "win.duplicate-connection":
        void store.duplicateConnectionById(selected);
        return true;
      default:
        return false;
    }
  }

  /** A file dropped where nothing takes it would replace the whole app in the window. */
  function refuseDroppedFiles(e: DragEvent): void {
    if (e.defaultPrevented || !hasFiles(e)) return;
    e.preventDefault();
    if (e.dataTransfer) e.dataTransfer.dropEffect = "none";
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
    if (store.tabBarMenu) {
      store.tabBarMenu = null;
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

    const unlisteners: (() => void)[] = [];
    if (isTauriRuntime()) {
      void (async () => {
        const { getCurrentWindow } = await import("@tauri-apps/api/window");
        const appWindow = getCurrentWindow();
        const quitIfConfirmed = async () => {
          if (appLock.locked) {
            appLock.askingToQuit = true;
            return;
          }
          if (!(await store.confirmQuit())) return;
          await quitApp().catch(() => appWindow.destroy());
        };
        unlisteners.push(await cloudSync.listen(store.tabWindow), await sessionShares.listen());
        if (store.tabWindow) {
          closeThisWindow = () => appWindow.destroy();
          unlisteners.push(
            await appWindow.onCloseRequested((event) => {
              event.preventDefault();
              if (!appLock.locked) void store.endTabWindow();
            }),
            await onSettingsChanged(() => void store.loadSettings()),
            await onMenuAction(handleMenuAction),
          );
          return;
        }
        unlisteners.push(
          ...(await onTabWindows({
            state: (label, state) => store.setTabWindow(label, state),
            returned: (moved) => store.receiveTab(moved),
            closed: (label) => store.setTabWindow(label, null),
          })),
          await onMcpOpenConnection((request) => void store.openForAssistant(request.request_id, request.connection_id)),
          await onServerBrowserClosed((label) => void store.serverBrowserClosed(label)),
        );
        unlisteners.push(
          await appWindow.onCloseRequested((event) => {
            // Tauri closes the window unless the event is cancelled before the first `await`.
            event.preventDefault();
            void quitIfConfirmed();
          }),
          await onQuitRequested(() => void quitIfConfirmed()),
          await onMenuAction(handleMenuAction),
        );
        await markFrontendReady();
      })().catch((err) => {
        store.showToast(err instanceof Error ? err.message : String(err), "error");
      });
    }

    return () => {
      for (const unlisten of unlisteners) unlisten();
    };
  });

  let closeThisWindow = $state<(() => Promise<void>) | null>(null);
  // A window for moved tabs goes with the last of them.
  $effect(() => {
    if (!store.tabWindow || !store.movedTabShown) return;
    const state = store.tabWindowState();
    if (store.tabs.length > 0) {
      void reportTabWindow(state).catch(() => undefined);
    } else if (closeThisWindow) {
      // After the views in it have ended what they had open.
      void tick().then(closeThisWindow);
    }
  });

  /** What was changed in the main window in the meantime. */
  function refreshTabWindow(): void {
    if (!store.tabWindow) return;
    void store.loadSettings();
    store.followSystemTheme();
    void store.loadKeybindings();
    void store.loadInventory();
  }

  const configProblems = $derived(
    [store.restartNotice, store.startupProblem, store.settingsError, store.workspacesError].filter((p): p is string => Boolean(p)),
  );
  // A sync changes the list under the forms, so it waits until they are closed.
  $effect(() => {
    if (cloudSync.due && !hasOpenModal) void cloudSync.runDue();
  });
  const hasOpenModal = $derived(
    dialogs.current !== null ||
      store.quickConnectOpen ||
      store.newConnectionPickerOpen ||
      store.connectionModalOpen ||
      store.groupModalOpen ||
      store.folderForm !== null ||
      store.importModalOpen ||
      store.exportTarget !== null ||
      store.commandPaletteOpen ||
      Boolean(store.connectionActionModal) ||
      Boolean(store.tabActionModal) ||
      Boolean(store.vaultUnlockPrompt) ||
      Boolean(store.environmentPrompt) ||
      store.diagnosing !== null ||
      store.recordingsView !== null ||
      sessionShares.dialogTabId !== null ||
      store.screenshotPreview !== null ||
      Boolean(store.hostKeyPrompt) ||
      Boolean(store.containerPrompt) ||
      store.mcpApprovalOpen ||
      store.workspaceModalOpen ||
      store.expandedScript !== null,
  );
</script>

<svelte:window
  onkeydown={handleGlobalKeydown}
  onclick={closeContextMenu}
  oncontextmenu={handleGlobalContextMenu}
  ondragover={refuseDroppedFiles}
  ondrop={refuseDroppedFiles}
  onfocus={refreshTabWindow}
/>

<div class="shell">
  <TitleBar inert={hasOpenModal} />

  {#each configProblems as problem (problem)}
    <div class="config-problem" role="alert">
      <i class="fa-solid fa-triangle-exclamation" aria-hidden="true"></i>
      <span>{trBackend(problem)}</span>
    </div>
  {/each}

  <div class="workspace" inert={hasOpenModal}>
    {#if !store.tabWindow}
      <ActivityRail />
      <Sidebar bind:searchInput />
    {/if}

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
        splitPaneDrag && "is-dragging-pane",
      ]}
    >
      {#each store.tabs as tab (tab.id)}
        {#if paneSlot(tab.id) !== "hidden" || tab.kind === "terminal" || tab.kind === "desktop" || tab.kind === "sftp" || tab.kind === "web" || tab.kind === "workspace"}
          <!-- svelte-ignore a11y_no_static_element_interactions -->
          <div
            class={[
              "pane-slot",
              paneSlot(tab.id) === "hidden" && "hidden",
              store.splitMode !== "none" && paneSlot(tab.id) === "primary" && "split-primary",
              store.splitMode !== "none" && paneSlot(tab.id) === "secondary" && "split-secondary",
              store.splitMode !== "none" && store.focusedPane === paneSlot(tab.id) && "pane-focused",
              store.splitMode !== "none" &&
                paneSlot(tab.id) === "secondary" &&
                (splitDropActive || store.pointerOverSplit) &&
                "drop-active",
              store.splitMode !== "none" &&
                splitPaneDrag?.fromSlot === paneSlot(tab.id) &&
                "dragging-source",
              store.splitMode !== "none" &&
                splitPaneDrag?.overSlot === paneSlot(tab.id) &&
                "drop-active",
            ]}
            data-split-pane={store.splitMode !== "none" && paneSlot(tab.id) !== "hidden"
              ? paneSlot(tab.id)
              : undefined}
            data-split-drop={store.splitMode !== "none" && paneSlot(tab.id) === "secondary"
              ? "secondary"
              : undefined}
            onmousedown={() => {
              const s = paneSlot(tab.id);
              if (s === "primary" || s === "secondary") {
                store.focusedPane = s;
              }
            }}
            ondragover={(e) => {
              if (store.splitMode !== "none" && paneSlot(tab.id) === "secondary") {
                handleSplitDragOver(e);
              }
            }}
            ondragleave={(e) => {
              if (store.splitMode !== "none" && paneSlot(tab.id) === "secondary") {
                handleSplitDragLeave(e);
              }
            }}
            ondrop={(e) => {
              if (store.splitMode !== "none" && paneSlot(tab.id) === "secondary") {
                handleSplitDrop(e);
              }
            }}
          >
            {#if store.splitMode !== "none" && paneSlot(tab.id) !== "hidden"}
              <div
                class={["pane-bar", store.secondaryTabId && "draggable"]}
                title={store.secondaryTabId ? tr("Drag header to swap panes") : undefined}
                onpointerdown={(e) => {
                  const s = paneSlot(tab.id);
                  if (s === "primary" || s === "secondary") {
                    startSplitPaneDrag(s, splitPaneLabel(tab), e);
                  }
                }}
              >
                <span class="pane-title">
                  <span class={["pane-dot", splitPaneDotClass(tab)]}></span>
                  {splitPaneLabel(tab)}
                </span>
                <span class="pane-bar-right">
                  {#if store.secondaryTabId}
                    <span class="pane-grip" aria-hidden="true">⋮⋮</span>
                  {/if}
                  {#if paneSlot(tab.id) === "primary"}
                    <button
                      class="pane-close"
                      title={tr("Close Pane")}
                      onclick={(e) => {
                        e.stopPropagation();
                        store.closePrimarySplitPane();
                      }}
                    >
                      ×
                    </button>
                  {:else if paneSlot(tab.id) === "secondary"}
                    <button
                      class="pane-close"
                      title={tr("Close Split View")}
                      onclick={(e) => {
                        e.stopPropagation();
                        store.closeSplit();
                      }}
                    >
                      ×
                    </button>
                  {/if}
                </span>
              </div>
            {/if}

            {#if tab.kind === "welcome"}
              <WelcomeView />
            {:else if tab.kind === "workspaces_home"}
              <WorkspacesHomeView />
            {:else if tab.kind === "workspace"}
              <WorkspaceView {tab} visible={paneSlot(tab.id) !== "hidden"} />
            {:else if tab.kind === "settings"}
              <SettingsView />
            {:else if tab.kind === "desktop" && tab.desktopConfig?.protocol === "spice"}
              <SpiceView {tab} visible={paneSlot(tab.id) !== "hidden"} />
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
              <TerminalSession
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
          class={[
            "pane-slot",
            "split-secondary",
            store.focusedPane === "secondary" && "pane-focused",
            (splitDropActive || store.pointerOverSplit) && "drop-active",
          ]}
          data-split-drop="secondary"
          onmousedown={() => (store.focusedPane = "secondary")}
          ondragover={handleSplitDragOver}
          ondragleave={handleSplitDragLeave}
          ondrop={handleSplitDrop}
        >
          <div class="pane-bar">
            <span class="pane-title">
              <span class="pane-dot blue"></span>
              {tr("Drag a connection")}
            </span>
            <button class="pane-close" title={tr("Close Split View")} onclick={() => store.closeSplit()}>
              ×
            </button>
          </div>
          <div class="empty-split">
            <div class="es-illus" aria-hidden="true">
              <svg viewBox="0 0 116 86" width="116" height="86" fill="none">
                <rect
                  x="10"
                  y="6"
                  width="64"
                  height="64"
                  rx="10"
                  stroke="var(--text-primary)" stroke-opacity="0.2"
                  stroke-width="1.4"
                  stroke-dasharray="4 4"
                />
                <path
                  d="M78 24c8 1 13 6 14 14"
                  stroke="var(--text-primary)" stroke-opacity="0.35"
                  stroke-width="1.35"
                  stroke-linecap="round"
                />
                <path
                  d="M88.5 34.5 92.2 38.5 95.5 34"
                  stroke="var(--text-primary)" stroke-opacity="0.35"
                  stroke-width="1.35"
                  stroke-linecap="round"
                  stroke-linejoin="round"
                />
                <rect
                  x="26"
                  y="44"
                  width="74"
                  height="30"
                  rx="7"
                  fill="#1f2128"
                  stroke="var(--text-primary)" stroke-opacity="0.22"
                  stroke-width="1.2"
                />
                <rect x="35" y="52" width="14" height="6" rx="1.5" stroke="#c8ccd4" stroke-width="1.2" />
                <circle cx="38.5" cy="55" r="1" fill="#c8ccd4" />
                <rect x="35" y="60" width="14" height="6" rx="1.5" stroke="#c8ccd4" stroke-width="1.2" />
                <circle cx="38.5" cy="63" r="1" fill="#c8ccd4" />
                <rect x="55" y="54" width="32" height="3" rx="1.5" fill="var(--text-primary)" fill-opacity="0.35" />
                <rect x="55" y="61" width="22" height="2.6" rx="1.3" fill="var(--text-primary)" fill-opacity="0.18" />
                <path
                  d="M86 62 98 73.5 92.2 74.2 94.5 79.5 91.8 80.7 89.5 75.3 85.8 79.2Z"
                  fill="#18191f"
                  stroke="#f4f4f6"
                  stroke-width="1.3"
                  stroke-linejoin="round"
                />
              </svg>
            </div>

            <h3 class="es-title">{tr("Drag a connection here")}</h3>
            <p class="es-sub">
              {tr("Select a session from the list on the left and drag it into this panel to open it.")}
            </p>

            <div class="es-box">
              <div class="es-hint">
                <svg viewBox="0 0 16 16" width="13" height="13" fill="none" stroke="currentColor" stroke-width="1.35" stroke-linejoin="round" aria-hidden="true">
                  <rect x="2.2" y="2.2" width="7.2" height="7.2" rx="1.4" />
                  <rect x="6.6" y="6.6" width="7.2" height="7.2" rx="1.4" fill="var(--bg-app)" />
                </svg>
                <span>{tr("Or double-click a connection to open it")}</span>
              </div>
              <div class="split-actions">
                <button
                  type="button"
                  class="split-btn"
                  onclick={() => {
                    store.focusedPane = "secondary";
                    store.quickConnectOpen = true;
                  }}
                >
                  <svg viewBox="0 0 16 16" width="13" height="13" fill="currentColor" aria-hidden="true">
                    <path d="M9.2 1.8 3.6 8.9h4.1L6.8 14.2l5.6-7.1H8.3l.9-5.3Z" />
                  </svg>
                  <span>{tr("Quick Connect")}</span>
                </button>
                <button
                  type="button"
                  class="split-btn"
                  onclick={() => {
                    store.focusedPane = "secondary";
                    void store.openLocalShell();
                  }}
                >
                  <svg viewBox="0 0 16 16" width="13" height="13" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                    <path d="m3.5 5 3.2 3-3.2 3M8.2 11h4.3" />
                  </svg>
                  <span>{tr("Local Shell")}</span>
                </button>
              </div>
            </div>
          </div>
        </div>
      {/if}
    </main>
  </div>

  <FileTransferPopup />
  <RecordingsModal />
  <SessionShareModal />
  <ScreenshotPreviewModal />
  <QuickConnectModal />
  <NewConnectionPickerModal />
  <ConnectionModal />
  <ContainerPickerModal />
  <GroupModal />
  <FolderModal />
  <ImportModal />
  <ExportModal />
  <DiagnosisModal />
  <CommandPalette />
  <ConnectionContextMenu />
  <ConnectionActionModal />
  <GroupContextMenu />
  <TabContextMenu />
  <TabBarContextMenu />
  <TabActionModal />
  <McpApprovalModal />
  <VaultUnlockModal />
  <HostKeyModal />
  <ScriptEditorModal />
  <WorkspaceModal />
  <EnvironmentDialog />
  <DialogHost />

  {#if store.pointerDragConn}
    <div
      class="drag-ghost"
      style={`left: ${store.pointerDragConn.x + 12}px; top: ${store.pointerDragConn.y + 12}px;`}
      aria-hidden="true"
    >
      <ConnectionIcon conn={store.pointerDragConn.conn} />
      <span class="drag-ghost-name">{store.pointerDragConn.conn.name}</span>
      <span class="drag-ghost-proto">{protocolLabel(store.pointerDragConn.conn.protocol)}</span>
    </div>
  {/if}

  {#if splitPaneDrag}
    <div
      class="drag-ghost"
      style={`left: ${splitPaneDrag.x + 12}px; top: ${splitPaneDrag.y + 12}px;`}
      aria-hidden="true"
    >
      <span class="pane-dot green"></span>
      <span class="drag-ghost-name">{splitPaneDrag.title}</span>
    </div>
  {/if}

  {#if store.toast}
    <div class={["toast", store.toast.kind === "error" && "error", hasOpenModal && "above-dialog"]} role="status">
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

  .config-problem {
    display: flex;
    align-items: center;
    gap: 9px;
    padding: 7px 14px;
    font-size: 12.5px;
    color: var(--text-primary);
    background: color-mix(in srgb, var(--status-red) 16%, var(--bg-chrome));
    border-bottom: 1px solid color-mix(in srgb, var(--status-red) 45%, transparent);
    overflow-wrap: anywhere;
    user-select: text;
    -webkit-user-select: text;
  }

  .config-problem i {
    color: var(--status-red);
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

  .pane-slot.split-secondary.drop-active,
  .pane-slot.split-primary.drop-active {
    border-color: var(--accent-blue);
    box-shadow: inset 0 0 0 1px color-mix(in srgb, var(--accent-blue) 45%, transparent);
  }

  .pane-slot.dragging-source {
    opacity: 0.45;
  }

  .stage.is-dragging-pane .pane-slot > :not(.pane-bar) {
    pointer-events: none;
    user-select: none;
    -webkit-user-select: none;
  }

  .pane-bar.draggable {
    cursor: grab;
  }

  .pane-bar.draggable:active {
    cursor: grabbing;
  }

  .pane-bar-right {
    display: inline-flex;
    align-items: center;
    gap: 5px;
  }

  .pane-grip {
    font-size: 12px;
    letter-spacing: -1px;
    color: var(--text-muted);
    opacity: 0.45;
    transition: opacity 120ms ease;
  }

  .pane-bar:hover .pane-grip {
    opacity: 0.9;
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
    background: var(--bg-hover);
    color: var(--text-primary);
  }

  .empty-split {
    flex: 1;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 10px;
    color: var(--text-muted);
    padding: 24px;
    text-align: center;
  }

  .es-illus {
    margin-bottom: 4px;
    opacity: 0.95;
  }

  .es-title {
    margin: 0;
    font-size: 18px;
    font-weight: 600;
    color: var(--text-primary);
    letter-spacing: -0.01em;
  }

  .es-sub {
    margin: 0;
    max-width: 310px;
    font-size: 12.5px;
    line-height: 1.45;
    color: var(--text-muted);
  }

  .es-box {
    margin-top: 10px;
    padding: 14px 18px;
    border-radius: 10px;
    border: 1px dashed var(--border-strong);
    background: var(--bg-surface);
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 11px;
  }

  .es-hint {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    font-size: 12px;
    color: var(--text-secondary);
  }

  .split-actions {
    display: flex;
    flex-wrap: wrap;
    justify-content: center;
    gap: 8px;
  }

  .split-btn {
    height: 30px;
    padding: 0 12px;
    border-radius: 7px;
    background: var(--bg-surface);
    border: 1px solid var(--border-strong);
    color: var(--text-primary);
    font-size: 12px;
    font-weight: 500;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    cursor: pointer;
    transition: background-color 110ms ease, border-color 110ms ease;
  }

  .split-btn:hover {
    background: var(--bg-elevated);
    border-color: var(--accent-blue);
  }

  /* On the right: at the left the prompt of a terminal would be under it, at the bottom its bar. */
  .toast {
    position: fixed;
    right: 18px;
    bottom: 46px;
    padding: 8px 14px;
    border-radius: 8px;
    background: var(--bg-surface);
    border: 1px solid var(--border-strong);
    border-left: 3px solid var(--accent-blue);
    color: var(--text-primary);
    font-size: 12.5px;
    box-shadow: 0 12px 30px rgba(0, 0, 0, 0.28);
    z-index: 200;
    max-width: min(520px, calc(100vw - 32px));
  }

  /* The buttons of a dialog are at its bottom. */
  .toast.above-dialog {
    top: 18px;
    right: auto;
    bottom: auto;
    left: 50%;
    transform: translateX(-50%);
  }

  .toast.error {
    border-left-color: var(--status-red);
  }

  .drag-ghost {
    position: fixed;
    z-index: 300;
    pointer-events: none;
    display: inline-flex;
    align-items: center;
    gap: 8px;
    padding: 7px 11px;
    border-radius: 8px;
    background: var(--bg-surface);
    border: 1px solid var(--accent-blue);
    box-shadow: 0 12px 30px rgba(0, 0, 0, 0.3);
    color: var(--text-primary);
    font-size: 12.5px;
    font-weight: 500;
    white-space: nowrap;
  }

  .drag-ghost-name {
    max-width: 180px;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .drag-ghost-proto {
    font-size: 10px;
    font-weight: 600;
    color: var(--text-muted);
    padding: 1px 5px;
    border-radius: 4px;
    background: var(--bg-elevated);
  }
</style>
