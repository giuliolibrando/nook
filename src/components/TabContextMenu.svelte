<script lang="ts">
  import { keepInside } from "../lib/keepInside";
  import { tr } from "../lib/i18n.svelte";
  import { sessionShares } from "../lib/sessionShares.svelte";
  import { store } from "../lib/stores.svelte";
  import type { AppTab, ConnectionDto } from "../lib/types";

  type SubmenuId =
    | "split"
    | "activity"
    | "share"
    | "duplicate"
    | "tools"
    | "session"
    | "copy"
    | null;

  let activeSubmenu = $state<SubmenuId>(null);
  let closeTimer: ReturnType<typeof setTimeout> | null = null;

  const menu = $derived(store.tabContextMenu);
  const tab = $derived<AppTab | null>(menu?.tab ?? null);
  const conn = $derived<ConnectionDto | null>(
    tab?.connectionId
      ? (store.connections.find((c) => c.id === tab.connectionId) ?? null)
      : null,
  );
  const isTerminal = $derived(tab?.kind === "terminal");
  const isWorkspace = $derived(tab?.kind === "workspace");
  const shareMode = $derived(tab ? store.shareModeOf(store.findTab(tab.id) ?? tab) : "none");
  const isSshLike = $derived(
    conn !== null && ["ssh", "sftp", "mosh"].includes(conn.protocol.toLowerCase()),
  );
  const otherTabs = $derived(tab ? store.tabs.filter((t) => t.id !== tab.id) : []);

  const position = $derived.by(() => {
    if (!menu) return { left: 0, top: 0, flipLeft: false };
    const vw = typeof window !== "undefined" ? window.innerWidth : 1280;
    const vh = typeof window !== "undefined" ? window.innerHeight : 800;
    const menuW = 236;
    const menuH = 520;
    const left = Math.min(Math.max(8, menu.x), Math.max(8, vw - menuW - 8));
    const top = Math.min(Math.max(8, menu.y), Math.max(8, vh - menuH - 8));
    const flipLeft = left + menuW + 245 > vw;
    return { left, top, flipLeft };
  });

  $effect(() => {
    if (menu) {
      activeSubmenu = null;
    }
  });

  function close(): void {
    activeSubmenu = null;
    store.tabContextMenu = null;
  }

  function openSub(id: SubmenuId): void {
    if (closeTimer) {
      clearTimeout(closeTimer);
      closeTimer = null;
    }
    activeSubmenu = id;
  }

  function scheduleClearSub(): void {
    if (closeTimer) clearTimeout(closeTimer);
    closeTimer = setTimeout(() => {
      activeSubmenu = null;
    }, 140);
  }

  function handleKeydown(e: KeyboardEvent): void {
    if (e.key === "Escape" && menu) {
      e.preventDefault();
      close();
    }
  }
</script>

<svelte:window onkeydown={handleKeydown} />

{#if menu && tab}
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div
    class="tab-ctx-menu"
    style="left: {position.left}px; top: {position.top}px"
    onclick={(e) => e.stopPropagation()}
    oncontextmenu={(e) => e.preventDefault()}
  >
    <!-- 1. Tab & Layout Management -->
    <button
      type="button"
      class="ctx-item"
      onmouseenter={() => openSub(null)}
      onclick={() => {
        const id = tab.id;
        close();
        store.togglePinTab(id);
      }}
    >
      <svg class={["ico", tab.pinned && "accent-on"]} viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35">
        <path d="m9.8 2.5 3.7 3.7-1.6 1.6-1.1-.4-2.5 2.5.4 1.8-1.3 1.3-2.3-2.3-2.6 2.6-.7-.7 2.6-2.6-2.3-2.3 1.3-1.3 1.8.4 2.5-2.5-.4-1.1 1.6-1.6Z" stroke-linejoin="round" />
      </svg>
      <span class="lbl">{tab.pinned ? tr("Unpin Tab") : tr("Pin Tab")}</span>
    </button>

    <button
      type="button"
      class="ctx-item"
      onmouseenter={() => openSub(null)}
      onclick={() => {
        const target = tab;
        close();
        store.tabActionModal = { kind: "rename_tab", tab: target };
      }}
    >
      <svg class="ico" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35">
        <path d="M5.5 3h5M5.5 13h5M8 3v10" stroke-linecap="round" />
      </svg>
      <span class="lbl">{tr("Rename Tab…")}</span>
    </button>

    {#if tab.kind === "terminal"}
      <button
        type="button"
        class="ctx-item"
        onmouseenter={() => openSub(null)}
        onclick={() => {
          const id = tab.id;
          close();
          void store.reconnectTab(id);
        }}
      >
        <svg class="ico" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35" stroke-linecap="round" stroke-linejoin="round">
          <path d="M13 8a5 5 0 1 1-1.35-3.42" />
          <path d="M13 2.8v2.6h-2.6" />
        </svg>
        <span class="lbl">{tr("Reconnect")}</span>
        <span class="kbd">{store.shortcutLabel("win.reconnect-pane")}</span>
      </button>
    {/if}

    <button
      type="button"
      class="ctx-item"
      onmouseenter={() => openSub(null)}
      onclick={() => {
        const target = tab;
        close();
        store.tabActionModal = { kind: "set_group", tab: target };
      }}
    >
      <svg class="ico" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35">
        <path d="M2.2 4.3A1.3 1.3 0 0 1 3.5 3h2.8l1.3 1.5h4.9a1.3 1.3 0 0 1 1.3 1.3v6a1.3 1.3 0 0 1-1.3 1.3h-9a1.3 1.3 0 0 1-1.3-1.3V4.3Z" />
      </svg>
      <span class="lbl">{tr("Set Group…")}</span>
      {#if tab.tabGroup}
        <span class="grp-dot" style="background: {tab.tabGroup.color}"></span>
      {/if}
    </button>

    {#if store.canMoveTab(tab)}
      <button
        type="button"
        class="ctx-item"
        onmouseenter={() => openSub(null)}
        onclick={() => {
          const id = tab.id;
          close();
          void (store.tabWindow ? store.moveTabToMainWindow(id) : store.moveTabToNewWindow(id));
        }}
      >
        <svg class="ico" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35" stroke-linecap="round" stroke-linejoin="round">
          <path d="M7.5 3H3.8a1.3 1.3 0 0 0-1.3 1.3v7.9a1.3 1.3 0 0 0 1.3 1.3h7.9a1.3 1.3 0 0 0 1.3-1.3V8.5M10 2.5h3.5V6M13.3 2.7 8 8" />
        </svg>
        <span class="lbl">{store.tabWindow ? tr("Move to Main Window") : tr("Move to New Window")}</span>
      </button>
    {/if}

    {#if !store.tabWindow}
    <!-- Split Pane > -->
    <div
      class="sub-anchor"
      onmouseenter={() => openSub("split")}
      onmouseleave={scheduleClearSub}
    >
      <button
        type="button"
        class={["ctx-item", activeSubmenu === "split" && "sub-open"]}
        onclick={() => openSub("split")}
      >
        <svg class="ico" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35">
          <rect x="2" y="2.6" width="12" height="10.8" rx="1.6" />
          <path d="M8 2.6v10.8" />
        </svg>
        <span class="lbl">{tr("Split Pane")}</span>
        <span class="arrow">›</span>
      </button>

      {#if activeSubmenu === "split"}
        <div
          {@attach keepInside}
          class={["ctx-submenu", position.flipLeft && "flip-left"]}
          onmouseenter={() => openSub("split")}
          onmouseleave={scheduleClearSub}
        >
          <button
            type="button"
            class="ctx-item"
            onclick={() => {
              const id = tab.id;
              close();
              store.splitWithTab(id, "right");
            }}
          >
            <span class="lbl">{tr("Split Right")}</span>
            <span class="kbd">{store.shortcutLabel("win.split-vertical")}</span>
          </button>

          <button
            type="button"
            class="ctx-item"
            onclick={() => {
              const id = tab.id;
              close();
              store.splitWithTab(id, "down");
            }}
          >
            <span class="lbl">{tr("Split Down")}</span>
            <span class="kbd">{store.shortcutLabel("win.split-horizontal")}</span>
          </button>

          {#if otherTabs.length > 0}
            <div class="ctx-sep"></div>
            <div class="sub-header">{tr("Split with Other Tab")}</div>
            {#each otherTabs.slice(0, 6) as other (other.id)}
              <button
                type="button"
                class="ctx-item"
                onclick={() => {
                  const id = tab.id;
                  const otherId = other.id;
                  close();
                  store.splitWithTab(id, "right", otherId);
                }}
              >
                <span class="lbl">{other.title}</span>
              </button>
            {/each}
          {/if}

          {#if store.splitMode !== "none"}
            <div class="ctx-sep"></div>
            <button
              type="button"
              class="ctx-item"
              onclick={() => {
                close();
                store.closeSplit();
              }}
            >
              <span class="lbl">{tr("Close Split View")}</span>
            </button>
          {/if}
        </div>
      {/if}
    </div>

    {/if}

    <div class="ctx-sep"></div>

    <!-- 2. Real-Time Interaction & Sharing -->
    <button
      type="button"
      class="ctx-item"
      disabled={!isTerminal && !isWorkspace}
      onmouseenter={() => openSub(null)}
      onclick={() => {
        const id = tab.id;
        close();
        store.toggleTabBroadcast(id);
      }}
    >
      <svg class={["ico", tab.broadcast && "accent-on"]} viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35">
        <circle cx="8" cy="8" r="1.4" fill="currentColor" stroke="none" />
        <path d="M5.4 5.4a3.7 3.7 0 0 0 0 5.2M10.6 5.4a3.7 3.7 0 0 1 0 5.2M3.4 3.4a6.5 6.5 0 0 0 0 9.2M12.6 3.4a6.5 6.5 0 0 1 0 9.2" stroke-linecap="round" />
      </svg>
      <span class="lbl">{isWorkspace ? tr("Broadcast Command") : tr("Broadcast Input")}</span>
      {#if tab.broadcast}
        <span class="active-tag">{tr("ON")}</span>
      {/if}
    </button>

    <!-- Activity Monitor > -->
    <div
      class="sub-anchor"
      onmouseenter={() => openSub("activity")}
      onmouseleave={scheduleClearSub}
    >
      <button
        type="button"
        class={["ctx-item", activeSubmenu === "activity" && "sub-open"]}
        disabled={!isTerminal}
        onclick={() => openSub("activity")}
      >
        <svg class="ico" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35">
          <path d="M1.8 8.5h2.7l1.6-4.1 2.4 7.2 1.8-4.1h3.9" stroke-linecap="round" stroke-linejoin="round" />
        </svg>
        <span class="lbl">{tr("Activity Monitor")}</span>
        <span class="arrow">›</span>
      </button>

      {#if activeSubmenu === "activity" && isTerminal}
        <div
          {@attach keepInside}
          class={["ctx-submenu", position.flipLeft && "flip-left"]}
          onmouseenter={() => openSub("activity")}
          onmouseleave={scheduleClearSub}
        >
          {#each [
            { id: "off", label: tr("Off") },
            { id: "activity", label: tr("Notify on Activity") },
            { id: "silence", label: tr("Notify on Silence") },
          ] as const as mode (mode.id)}
            <button
              type="button"
              class="ctx-item"
              onclick={() => {
                const id = tab.id;
                close();
                store.setTabActivityMonitor(id, mode.id);
              }}
            >
              <span class="check-slot">
                {(tab.activityMonitorMode ?? "off") === mode.id ? "✓" : ""}
              </span>
              <span class="lbl">{mode.label}</span>
            </button>
          {/each}
        </div>
      {/if}
    </div>

    <!-- Share Session > -->
    {#if store.sharesWithAi || (isTerminal && store.sharesWithPeople)}
      <div
        class="sub-anchor"
        onmouseenter={() => openSub("share")}
        onmouseleave={scheduleClearSub}
      >
        <button
          type="button"
          class={["ctx-item", activeSubmenu === "share" && "sub-open"]}
          disabled={!isTerminal && !isWorkspace}
          onclick={() => openSub("share")}
        >
          <svg class={["ico", shareMode !== "none" && "accent-on"]} viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35">
            <circle cx="12" cy="3.5" r="1.7" />
            <circle cx="4" cy="8" r="1.7" />
            <circle cx="12" cy="12.5" r="1.7" />
            <path d="m5.5 7.1 5-2.7M5.5 8.9l5 2.7" />
          </svg>
          <span class="lbl">{isWorkspace ? tr("Share with AI") : tr("Share Session")}</span>
          <span class="arrow">›</span>
        </button>

        {#if activeSubmenu === "share" && (isTerminal || isWorkspace)}
          <div
            {@attach keepInside}
            class={["ctx-submenu wide-sub", position.flipLeft && "flip-left"]}
            onmouseenter={() => openSub("share")}
            onmouseleave={scheduleClearSub}
          >
            {#if isTerminal && store.sharesWithPeople}
              <button
                type="button"
                class="ctx-item"
                onclick={() => {
                  const id = tab.id;
                  close();
                  sessionShares.dialogTabId = id;
                }}
              >
                <svg class="ico" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35">
                  <circle cx="8" cy="5.3" r="2.5" />
                  <path d="M3.2 13.5a4.8 4.8 0 0 1 9.6 0" stroke-linecap="round" />
                </svg>
                <span class="lbl">{tr("With a Person…")}</span>
                {#if sessionShares.of(tab)}
                  <span class="active-tag">{tr("ON")}</span>
                {/if}
              </button>
            {/if}
            {#if store.sharesWithAi}
            {#if isTerminal}
              {#if store.sharesWithPeople}<div class="ctx-sep"></div>{/if}
              <div class="sub-title">{tr("With AI")}</div>
            {/if}
            <button
              type="button"
              class="ctx-item"
              onclick={() => {
                const id = tab.id;
                close();
                store.setTabShareMode(id, shareMode === "read_only" ? "none" : "read_only");
              }}
            >
              <svg class="ico" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35">
                <path d="M1.8 8s2.3-4.2 6.2-4.2S14.2 8 14.2 8s-2.3 4.2-6.2 4.2S1.8 8 1.8 8Z" />
                <circle cx="8" cy="8" r="1.7" />
              </svg>
              <span class="lbl">{isWorkspace ? tr("Share All Windows (Read-Only)") : tr("Share Session (Read-Only)")}</span>
              {#if shareMode === "read_only"}
                <span class="active-tag">{tr("ON")}</span>
              {/if}
            </button>

            <button
              type="button"
              class="ctx-item"
              onclick={() => {
                const id = tab.id;
                close();
                store.setTabShareMode(id, shareMode === "read_write" ? "none" : "read_write");
              }}
            >
              <svg class="ico" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35">
                <circle cx="6" cy="5.5" r="2.2" />
                <path d="M2.2 13a3.8 3.8 0 0 1 7.6 0M10.4 4.2a1.8 1.8 0 0 1 0 3.4M11.6 13a3.2 3.2 0 0 0-1.4-2.6" stroke-linecap="round" />
              </svg>
              <span class="lbl">{isWorkspace ? tr("Share All Windows (Read-Write)") : tr("Share Session (Read-Write)")}</span>
              {#if shareMode === "read_write"}
                <span class="active-tag">{tr("ON")}</span>
              {/if}
            </button>

            {#if shareMode !== "none"}
              <button
                type="button"
                class="ctx-item danger"
                onclick={() => {
                  const id = tab.id;
                  close();
                  store.setTabShareMode(id, "none");
                }}
              >
                <svg class="ico" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35">
                  <rect x="4" y="4" width="8" height="8" rx="1.4" />
                </svg>
                <span class="lbl">{tr("Stop Sharing")}</span>
              </button>
            {/if}

            {#if isTerminal}
              <button
                type="button"
                class="ctx-item"
                onclick={() => {
                  const ref = tab.sessionId ?? tab.id;
                  close();
                  void store.copyText(tr("session ID"), ref);
                }}
              >
                <svg class="ico" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35">
                  <path d="M6.6 9.4a2.8 2.8 0 0 0 4 0l2-2a2.8 2.8 0 0 0-4-4l-1 1M9.4 6.6a2.8 2.8 0 0 0-4 0l-2 2a2.8 2.8 0 0 0 4 4l1-1" stroke-linecap="round" />
                </svg>
                <span class="lbl">{tr("Copy Session ID")}</span>
              </button>
            {/if}

            <button
              type="button"
              class="ctx-item"
              onclick={() => {
                const target = tab;
                close();
                store.tabActionModal = { kind: "manage_access", tab: target };
              }}
            >
              <svg class="ico" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35">
                <path d="M8 2.2 13 4.3v3.5c0 3-2.1 5.2-5 6.2-2.9-1-5-3.2-5-6.2V4.3L8 2.2Z" stroke-linejoin="round" />
                <path d="m6 8.2 1.4 1.4L10.3 6.7" stroke-linecap="round" stroke-linejoin="round" />
              </svg>
              <span class="lbl">{tr("Manage Access…")}</span>
            </button>
            {/if}
          </div>
        {/if}
      </div>
    {/if}

    <div class="ctx-sep"></div>

    <!-- 3. Session Actions & Utilities -->
    <!-- Duplicate Tab > -->
    <div
      class="sub-anchor"
      onmouseenter={() => openSub("duplicate")}
      onmouseleave={scheduleClearSub}
    >
      <button
        type="button"
        class={["ctx-item", activeSubmenu === "duplicate" && "sub-open"]}
        onclick={() => openSub("duplicate")}
      >
        <svg class="ico" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35">
          <rect x="5.3" y="5.3" width="8" height="8" rx="1.4" />
          <path d="M10.7 5.3V3.8A1.3 1.3 0 0 0 9.4 2.5H3.8a1.3 1.3 0 0 0-1.3 1.3v5.6a1.3 1.3 0 0 0 1.3 1.3h1.5" />
        </svg>
        <span class="lbl">{tr("Duplicate Tab")}</span>
        <span class="arrow">›</span>
      </button>

      {#if activeSubmenu === "duplicate"}
        <div
          {@attach keepInside}
          class={["ctx-submenu", position.flipLeft && "flip-left"]}
          onmouseenter={() => openSub("duplicate")}
          onmouseleave={scheduleClearSub}
        >
          <button
            type="button"
            class="ctx-item"
            onclick={() => {
              const target = tab;
              close();
              void store.duplicateTab(target);
            }}
          >
            <span class="lbl">{tr("Duplicate Tab")}</span>
          </button>

          <button
            type="button"
            class="ctx-item"
            disabled={!conn}
            onclick={() => {
              const target = conn;
              close();
              if (target) store.openDuplicateWizardModal(target);
            }}
          >
            <span class="lbl">{tr("Duplicate via Wizard…")}</span>
          </button>
        </div>
      {/if}
    </div>

    <!-- Tools > -->
    <div
      class="sub-anchor"
      onmouseenter={() => openSub("tools")}
      onmouseleave={scheduleClearSub}
    >
      <button
        type="button"
        class={["ctx-item", activeSubmenu === "tools" && "sub-open"]}
        onclick={() => openSub("tools")}
      >
        <svg class="ico" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35">
          <path
            d="M10.4 3.1a3.2 3.2 0 0 0-3.9 4.4l-3.6 3.6a1.2 1.2 0 0 0 1.7 1.7l3.6-3.6a3.2 3.2 0 0 0 4.4-3.9l-1.6 1.6-1.5-.3-.3-1.5 1.2-2Z"
            stroke-linejoin="round"
          />
        </svg>
        <span class="lbl">{tr("Tools")}</span>
        <span class="arrow">›</span>
      </button>

      {#if activeSubmenu === "tools"}
        <div
          {@attach keepInside}
          class={["ctx-submenu", position.flipLeft && "flip-left"]}
          onmouseenter={() => openSub("tools")}
          onmouseleave={scheduleClearSub}
        >
          <button
            type="button"
            class="ctx-item"
            disabled={!isSshLike || !conn}
            onclick={() => {
              const target = conn;
              close();
              if (target) void store.openSftpBrowser(target);
            }}
          >
            <span class="lbl">{tr("Open SFTP")}</span>
          </button>

          <button
            type="button"
            class="ctx-item"
            disabled={!isSshLike || !conn}
            onclick={() => {
              const target = conn;
              close();
              if (target) store.openConnectionActionModal("edit_remote_file", target);
            }}
          >
            <span class="lbl">{tr("Edit Remote File…")}</span>
          </button>

          <button
            type="button"
            class="ctx-item"
            onclick={() => {
              close();
              store.showToast(tr("TFTP server helper: run via Local Shell or Snippets"));
            }}
          >
            <span class="lbl">{tr("Start TFTP Server")}</span>
          </button>
        </div>
      {/if}
    </div>

    <!-- Session & Output > -->
    <div
      class="sub-anchor"
      onmouseenter={() => openSub("session")}
      onmouseleave={scheduleClearSub}
    >
      <button
        type="button"
        class={["ctx-item", activeSubmenu === "session" && "sub-open"]}
        disabled={!isTerminal}
        onclick={() => openSub("session")}
      >
        <svg class="ico" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35">
          <path d="M3.5 2.5h6l3 3v8h-9v-11Z" stroke-linejoin="round" />
          <path d="M5.7 7.5h4.6M5.7 10h3.2" stroke-linecap="round" />
        </svg>
        <span class="lbl">{tr("Session & Output")}</span>
        <span class="arrow">›</span>
      </button>

      {#if activeSubmenu === "session" && isTerminal}
        <div
          {@attach keepInside}
          class={["ctx-submenu", position.flipLeft && "flip-left"]}
          onmouseenter={() => openSub("session")}
          onmouseleave={scheduleClearSub}
        >
          <button
            type="button"
            class="ctx-item"
            onclick={() => {
              const id = tab.id;
              close();
              store.saveTabOutput(id);
            }}
          >
            <span class="lbl">{tr("Save Output…")}</span>
          </button>

          {#if tab.recording || store.settings.policy.recording}
            <button
              type="button"
              class="ctx-item"
              onclick={() => {
                const id = tab.id;
                close();
                void store.toggleTabRecording(id);
              }}
            >
              <span class="lbl">{tab.recording ? tr("Stop Recording") : tr("Start Recording")}</span>
              {#if tab.recording}
                <span class="rec-tag">REC</span>
              {/if}
            </button>
          {/if}

          <button
            type="button"
            class="ctx-item"
            title={tr("Types a line in bash or zsh, so that recordings also have the exit code of each command")}
            onclick={() => {
              const id = tab.id;
              close();
              void store.markShellCommands(id);
            }}
          >
            <span class="lbl">{tr("Track Exit Codes")}</span>
          </button>

          <button
            type="button"
            class="ctx-item"
            onclick={() => {
              close();
              store.recordingsView = {};
            }}
          >
            <span class="lbl">{tr("Recordings…")}</span>
          </button>

          <button
            type="button"
            class="ctx-item"
            onclick={() => {
              const target = tab;
              close();
              store.tabActionModal = { kind: "terminal_theme", tab: target };
            }}
          >
            <span class="lbl">{tr("Terminal Theme…")}</span>
          </button>
        </div>
      {/if}
    </div>

    <!-- Copy > -->
    <div
      class="sub-anchor"
      onmouseenter={() => openSub("copy")}
      onmouseleave={scheduleClearSub}
    >
      <button
        type="button"
        class={["ctx-item", activeSubmenu === "copy" && "sub-open"]}
        onclick={() => openSub("copy")}
      >
        <svg class="ico" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35">
          <rect x="3.2" y="3.5" width="9.6" height="10.5" rx="1.4" />
          <path d="M5.8 3.5V2.6A1 1 0 0 1 6.8 1.6h2.4a1 1 0 0 1 1 1v.9" />
        </svg>
        <span class="lbl">{tr("Copy")}</span>
        <span class="arrow">›</span>
      </button>

      {#if activeSubmenu === "copy"}
        <div
          {@attach keepInside}
          class={["ctx-submenu", position.flipLeft && "flip-left"]}
          onmouseenter={() => openSub("copy")}
          onmouseleave={scheduleClearSub}
        >
          {#if isTerminal}
            <button
              type="button"
              class="ctx-item"
              onclick={() => {
                const id = tab.id;
                close();
                void store.copyTabSelection(id);
              }}
            >
              <span class="lbl">{tr("Copy Selection")}</span>
            </button>
          {/if}

          {#if conn}
            <button
              type="button"
              class="ctx-item"
              onclick={() => {
                const host = conn.host;
                close();
                void store.copyText(tr("host"), host);
              }}
            >
              <span class="lbl">{tr("Copy Host / IP")}</span>
            </button>
            <button
              type="button"
              class="ctx-item"
              onclick={() => {
                const hp = `${conn.host}:${conn.port}`;
                close();
                void store.copyText(tr("host:port"), hp);
              }}
            >
              <span class="lbl">{tr("Copy Host:Port")}</span>
            </button>
            <button
              type="button"
              class="ctx-item"
              onclick={() => {
                const target = conn;
                close();
                void store.copyConnectionPassword(target);
              }}
            >
              <span class="lbl">{tr("Copy Password")}</span>
            </button>
            <button
              type="button"
              class="ctx-item"
              onclick={() => {
                const target = conn;
                close();
                void store.copyConnectionCommand(target);
              }}
            >
              <span class="lbl">{tr("Copy Connection Command")}</span>
            </button>
          {/if}

          <button
            type="button"
            class="ctx-item"
            onclick={() => {
              const title = tab.title;
              close();
              void store.copyText(tr("tab title"), title);
            }}
          >
            <span class="lbl">{tr("Copy Tab Title")}</span>
          </button>
        </div>
      {/if}
    </div>

    <div class="ctx-sep"></div>

    <!-- 4. Configuration & Close -->
    <button
      type="button"
      class="ctx-item"
      disabled={!conn}
      onmouseenter={() => openSub(null)}
      onclick={() => {
        const target = conn;
        close();
        if (target) store.openEditConnectionModal(target);
      }}
    >
      <svg class="ico" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35">
        <circle cx="8" cy="8" r="2.2" />
        <path d="M8 2.3v1.3M8 12.4v1.3M2.3 8h1.3M12.4 8h1.3M3.9 3.9l1 1M11.1 11.1l1 1M12.1 3.9l-1 1M4.9 11.1l-1 1" stroke-linecap="round" />
      </svg>
      <span class="lbl">{tr("Edit Connection…")}</span>
      <span class="kbd">{store.shortcutLabel("win.edit-connection")}</span>
    </button>

    {#if store.settings.ui_show_directional_tab_close && store.tabs.length > 1}
      <div class="ctx-sep"></div>
      <button
        type="button"
        class="ctx-item"
        onmouseenter={() => openSub(null)}
        onclick={() => {
          const id = tab.id;
          close();
          void store.closeTabsToSide(id, "left");
        }}
      >
        <span class="lbl">{tr("Close Tabs to the Left")}</span>
      </button>
      <button
        type="button"
        class="ctx-item"
        onmouseenter={() => openSub(null)}
        onclick={() => {
          const id = tab.id;
          close();
          void store.closeTabsToSide(id, "right");
        }}
      >
        <span class="lbl">{tr("Close Tabs to the Right")}</span>
      </button>
      <button
        type="button"
        class="ctx-item"
        onmouseenter={() => openSub(null)}
        onclick={() => {
          const id = tab.id;
          close();
          void store.closeOtherTabs(id);
        }}
      >
        <span class="lbl">{tr("Close Other Tabs")}</span>
      </button>
    {/if}

    <button
      type="button"
      class="ctx-item danger"
      disabled={Boolean(tab.pinned)}
      onmouseenter={() => openSub(null)}
      onclick={() => {
        const id = tab.id;
        close();
        void store.closeTab(id);
      }}
    >
      <svg class="ico" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.5">
        <path d="M4.2 4.2 11.8 11.8M11.8 4.2 4.2 11.8" stroke-linecap="round" />
      </svg>
      <span class="lbl">{tr("Close Tab")}</span>
      <span class="kbd">{store.shortcutLabel("win.close-tab")}</span>
    </button>
  </div>
{/if}

<style>
  .sub-title {
    padding: 4px 10px;
    font-size: 11px;
    color: var(--text-muted);
  }

  .tab-ctx-menu,
  .ctx-submenu {
    min-width: 228px;
    padding: 5px;
    border-radius: 10px;
    background: var(--bg-surface);
    border: 1px solid var(--border-strong);
    box-shadow:
      0 18px 42px rgba(0, 0, 0, 0.55),
      0 2px 8px rgba(0, 0, 0, 0.35);
    display: flex;
    flex-direction: column;
    gap: 1px;
    backdrop-filter: blur(14px);
  }

  .tab-ctx-menu {
    position: fixed;
    z-index: 95;
  }

  .sub-anchor {
    position: relative;
  }

  .ctx-submenu {
    position: absolute;
    top: -5px;
    left: calc(100% + 4px);
    min-width: 210px;
    z-index: 100;
  }

  .ctx-submenu.wide-sub {
    min-width: 242px;
  }

  .ctx-submenu.flip-left {
    left: auto;
    right: calc(100% + 4px);
  }

  .ctx-item {
    width: 100%;
    height: 30px;
    padding: 0 9px;
    border-radius: 6px;
    display: flex;
    align-items: center;
    gap: 9px;
    color: var(--text-primary);
    font-size: 12.5px;
    font-weight: 450;
    text-align: left;
    transition: background-color 90ms ease;
  }

  .ctx-item:hover:not(:disabled),
  .ctx-item.sub-open {
    background: var(--bg-active-row);
  }

  .ctx-item:disabled {
    opacity: 0.38;
    cursor: not-allowed;
  }

  .ico {
    width: 14px;
    height: 14px;
    color: var(--text-secondary);
    flex-shrink: 0;
  }

  .ico.accent-on {
    color: var(--accent-orange);
  }

  .lbl {
    flex: 1;
    min-width: 0;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .kbd {
    font-size: 11px;
    color: var(--text-muted);
    flex-shrink: 0;
  }

  .arrow {
    font-size: 15px;
    color: var(--text-muted);
    line-height: 1;
    flex-shrink: 0;
  }

  .check-slot {
    width: 14px;
    font-size: 12px;
    color: var(--accent-blue);
    text-align: center;
    flex-shrink: 0;
  }

  .grp-dot {
    width: 8px;
    height: 8px;
    border-radius: 50%;
    flex-shrink: 0;
  }

  .active-tag {
    font-size: 10px;
    font-weight: 700;
    padding: 1px 5px;
    border-radius: 4px;
    background: rgba(47, 109, 246, 0.2);
    color: var(--accent-blue);
  }

  .rec-tag {
    font-size: 10px;
    font-weight: 700;
    padding: 1px 5px;
    border-radius: 4px;
    background: rgba(241, 92, 92, 0.2);
    color: var(--status-red);
  }

  .sub-header {
    padding: 4px 9px 2px;
    font-size: 10.5px;
    font-weight: 600;
    color: var(--text-muted);
    text-transform: uppercase;
    letter-spacing: 0.04em;
  }

  .ctx-sep {
    height: 1px;
    background: var(--border-subtle);
    margin: 4px 6px;
  }

  .ctx-item.danger {
    color: var(--status-red);
  }

  .ctx-item.danger .ico,
  .ctx-item.danger .kbd {
    color: var(--status-red);
  }

  .ctx-item.danger:hover:not(:disabled) {
    background: rgba(241, 92, 92, 0.14);
  }
</style>
