<script lang="ts">
  import { keepInside } from "../lib/keepInside";
  import { tr, trn } from "../lib/i18n.svelte";
  import { isCloudProtocol, isProxyTab } from "../lib/protocol";
  import { store } from "../lib/stores.svelte";
  import type { ConnectionDto } from "../lib/types";
  import ShareMenuItems from "./ShareMenuItems.svelte";

  type SubmenuId = "duplicate" | "copy" | "activity" | "share" | "tools" | null;

  let activeSubmenu = $state<SubmenuId>(null);
  let closeTimer: ReturnType<typeof setTimeout> | null = null;

  const menu = $derived(store.contextMenu);
  const conn = $derived<ConnectionDto | null>(menu?.connection ?? null);
  const hasLogs = $derived(
    conn !== null && (conn.docker_container || store.clusterOfPod(conn) !== null),
  );
  const several = $derived(menu ? store.selectedConnections() : []);
  const activeTab = $derived(
    conn
      ? (store.tabs.find((t) => t.connectionId === conn.id && t.status === "connected") ?? null)
      : null,
  );
  const shareTab = $derived(
    conn
      ? (store.tabs.find(
          (t) => t.connectionId === conn.id && t.kind === "terminal" && t.status === "connected",
        ) ?? null)
      : null,
  );
  const activeTunnelTab = $derived(
    conn
      ? (store.tabs.find(
          (t) =>
            t.connectionId === conn.id &&
            t.status !== "exited" &&
            isProxyTab(t),
        ) ?? null)
      : null,
  );
  const isSshLike = $derived(
    conn !== null && ["ssh", "sftp", "mosh"].includes(conn.protocol.toLowerCase()),
  );

  const position = $derived.by(() => {
    if (!menu) return { left: 0, top: 0, flipLeft: false };
    const vw = typeof window !== "undefined" ? window.innerWidth : 1280;
    const vh = typeof window !== "undefined" ? window.innerHeight : 800;
    const menuW = 228;
    const menuH =
      several.length > 1 ? 170 : (activeTab ? 468 : 408) + (conn?.docker_container ? 126 : hasLogs ? 38 : 0);
    const left = Math.min(Math.max(8, menu.x), Math.max(8, vw - menuW - 8));
    const top = Math.min(Math.max(8, menu.y), Math.max(8, vh - menuH - 8));
    const flipLeft = left + menuW + 236 > vw;
    return { left, top, flipLeft };
  });

  $effect(() => {
    if (menu) {
      activeSubmenu = null;
    }
  });

  /** Its real height depends on the entries. Measured again for each opening. */
  function placed(node: HTMLElement): () => void {
    void menu;
    return keepInside(node);
  }

  function close(): void {
    activeSubmenu = null;
    store.contextMenu = null;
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

{#if menu && conn && several.length > 1}
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div
    class="ctx-menu"
    style="left: {position.left}px; top: {position.top}px"
    {@attach placed}
    onclick={(e) => e.stopPropagation()}
    oncontextmenu={(e) => e.preventDefault()}
  >
    <button
      type="button"
      class="ctx-item"
      onclick={() => {
        const targets = several;
        close();
        void store.openConnections(targets);
      }}
    >
      <svg class="ico" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35">
        <path d="M4.5 3.3 12.2 8l-7.7 4.7V3.3Z" stroke-linecap="round" stroke-linejoin="round" />
      </svg>
      <span class="lbl">{trn(several.length, "Connect {n}", "Connect {n}")}</span>
    </button>
    <button
      type="button"
      class="ctx-item"
      onclick={() => {
        const target = conn;
        close();
        store.openConnectionActionModal("change_several", target);
      }}
    >
      <svg class="ico" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35">
        <path d="M3 13l.7-2.9 7-7 2.2 2.2-7 7L3 13Z" stroke-linecap="round" stroke-linejoin="round" />
      </svg>
      <span class="lbl">{tr("Edit Together…")}</span>
    </button>
    <button
      type="button"
      class="ctx-item"
      onclick={() => {
        const target = conn;
        close();
        store.openConnectionActionModal("move_several", target);
      }}
    >
      <svg class="ico" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35">
        <path d="M2 4.2A1.2 1.2 0 0 1 3.2 3h3.2l1.4 1.5h5A1.2 1.2 0 0 1 14 5.7v6.1a1.2 1.2 0 0 1-1.2 1.2H3.2A1.2 1.2 0 0 1 2 11.8V4.2Z" stroke-linecap="round" stroke-linejoin="round" />
      </svg>
      <span class="lbl">{tr("Move to Group…")}</span>
    </button>
    <button
      type="button"
      class="ctx-item"
      onclick={() => {
        const connectionIds = several.map((c) => c.id);
        close();
        store.exportTarget = { connectionIds };
      }}
    >
      <svg class="ico" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35">
        <path d="M8 10V2.8M5.2 5.4 8 2.6l2.8 2.8M3 9.8v2.4a1.2 1.2 0 0 0 1.2 1.2h7.6a1.2 1.2 0 0 0 1.2-1.2V9.8" stroke-linecap="round" stroke-linejoin="round" />
      </svg>
      <span class="lbl">{tr("Export…")}</span>
    </button>

    <div class="ctx-sep"></div>

    <button
      type="button"
      class="ctx-item danger"
      onclick={() => {
        const targets = several;
        close();
        void store.removeConnections(targets);
      }}
    >
      <svg class="ico" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35">
        <path d="M3 4.5h10M6 4.5V3.1a.8.8 0 0 1 .8-.8h2.4a.8.8 0 0 1 .8.8v1.4M4.3 4.5l.6 8.3a1.2 1.2 0 0 0 1.2 1.1h3.8a1.2 1.2 0 0 0 1.2-1.1l.6-8.3" stroke-linecap="round" stroke-linejoin="round" />
      </svg>
      <span class="lbl">{trn(several.length, "Delete {n} connection", "Delete {n} connections")}</span>
    </button>
  </div>
{:else if menu && conn}
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div
    class="ctx-menu"
    style="left: {position.left}px; top: {position.top}px"
    {@attach placed}
    onclick={(e) => e.stopPropagation()}
    oncontextmenu={(e) => e.preventDefault()}
  >
    <!-- 1. Quick Actions -->
    {#if !activeTab}
      <button
        type="button"
        class="ctx-item"
        onmouseenter={() => openSub(null)}
        onclick={() => {
          const target = conn;
          close();
          void store.openConnection(target);
        }}
      >
        <svg class="ico" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35">
          <path d="M4.5 3.3 12.2 8l-7.7 4.7V3.3Z" stroke-linejoin="round" />
        </svg>
        <span class="lbl">{tr("Connect")}</span>
        <span class="kbd">↵</span>
      </button>
    {/if}

    <button
      type="button"
      class="ctx-item"
      onmouseenter={() => openSub(null)}
      onclick={() => {
        const target = conn;
        close();
        void store.toggleFavorite(target);
      }}
    >
      <svg
        class={["ico", conn.is_pinned && "star-on"]}
        viewBox="0 0 16 16"
        fill={conn.is_pinned ? "currentColor" : "none"}
        stroke="currentColor"
        stroke-width="1.35"
      >
        <path
          d="m8 2.2 1.75 3.55 3.92.57-2.83 2.76.67 3.9L8 11.14 4.49 12.98l.67-3.9L2.33 6.32l3.92-.57L8 2.2Z"
          stroke-linejoin="round"
        />
      </svg>
      <span class="lbl">{conn.is_pinned ? tr("Remove from Favorites") : tr("Add to Favorites")}</span>
    </button>

    {#if !activeTab}
      {#if !isCloudProtocol(conn.protocol)}
        <button
          type="button"
          class="ctx-item"
          onmouseenter={() => openSub(null)}
          onclick={() => {
            const target = conn;
            close();
            void store.checkOnline(target);
          }}
        >
          <svg class="ico" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35">
            <path d="M1.8 8.5h2.7l1.6-4.1 2.4 7.2 1.8-4.1h3.9" stroke-linecap="round" stroke-linejoin="round" />
          </svg>
          <span class="lbl">{tr("Check if Online")}</span>
        </button>
      {/if}
      <button
        type="button"
        class="ctx-item"
        onmouseenter={() => openSub(null)}
        onclick={() => {
          const target = conn;
          close();
          store.diagnosing = target;
        }}
      >
        <svg class="ico" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35" stroke-linecap="round">
          <path d="M4 2v3.2a2.8 2.8 0 0 0 5.6 0V2M6.8 8v2.4a3 3 0 0 0 6 0V9" />
          <circle cx="12.8" cy="7.6" r="1.3" />
        </svg>
        <span class="lbl">{tr("Diagnose…")}</span>
      </button>
      {#if conn.can_wake}
        <button
          type="button"
          class="ctx-item"
          onmouseenter={() => openSub(null)}
          onclick={() => {
            const target = conn;
            close();
            void store.wake(target);
          }}
        >
          <svg class="ico" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35">
            <path d="M8 2v5.5M4.9 4.3a5 5 0 1 0 6.2 0" stroke-linecap="round" />
          </svg>
          <span class="lbl">{tr("Wake Up")}</span>
        </button>
      {/if}
    {/if}

    {#if conn.is_dynamic && store.meshOf(conn)}
      <div class="ctx-sep"></div>
      <div class="ctx-title">{tr("Open This Device With")}</div>
      {#each ["ssh", "rdp", "vnc"] as protocol (protocol)}
        <button
          type="button"
          class="ctx-item"
          aria-pressed={protocol === conn.protocol}
          onmouseenter={() => openSub(null)}
          onclick={() => {
            const target = conn;
            close();
            if (protocol !== target.protocol) void store.setDeviceProtocol(target, protocol);
          }}
        >
          <svg class="ico" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round">
            {#if protocol === conn.protocol}<path d="m3.5 8.5 3 3 6-7" />{/if}
          </svg>
          <span class="lbl">{protocol.toUpperCase()}</span>
        </button>
      {/each}
      {#if conn.protocol === "ssh"}
        <button
          type="button"
          class="ctx-item"
          aria-pressed={conn.password_source === "inherit"}
          onmouseenter={() => openSub(null)}
          onclick={() => {
            const target = conn;
            close();
            void store.setDeviceLogin(target, target.password_source !== "inherit");
          }}
        >
          <svg class="ico" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round">
            {#if conn.password_source === "inherit"}<path d="m3.5 8.5 3 3 6-7" />{/if}
          </svg>
          <span class="lbl">{tr("Use the Folder Login")}</span>
        </button>
      {/if}
    {/if}

    {#if hasLogs}
      <div class="ctx-sep"></div>

      <button
        type="button"
        class="ctx-item"
        onmouseenter={() => openSub(null)}
        onclick={() => {
          const target = conn;
          close();
          void store.openContainerLogs(target);
        }}
      >
        <svg class="ico" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35">
          <path d="M3 4h10M3 6.7h7M3 9.4h10M3 12.1h5" stroke-linecap="round" />
        </svg>
        <span class="lbl">{tr("Container Logs")}</span>
      </button>
      {#if conn.docker_container}
        {#each [
          { id: "start", label: tr("Start Container"), path: "M4.5 3.3 12.2 8l-7.7 4.7V3.3Z" },
          { id: "stop", label: tr("Stop Container…"), path: "M4 4h8v8H4z" },
          { id: "restart", label: tr("Restart Container…"), path: "M13 8a5 5 0 1 1-1.6-3.7M13 2.6v2.6h-2.6" },
        ] as const as action (action.id)}
          <button
            type="button"
            class="ctx-item"
            onmouseenter={() => openSub(null)}
            onclick={() => {
              const target = conn;
              close();
              void store.containerAction(target, action.id);
            }}
          >
            <svg class="ico" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35">
              <path d={action.path} stroke-linecap="round" stroke-linejoin="round" />
            </svg>
            <span class="lbl">{action.label}</span>
          </button>
        {/each}
      {/if}
    {/if}

    <div class="ctx-sep"></div>

    <!-- 2. Connection Management -->
    <button
      type="button"
      class="ctx-item"
      onmouseenter={() => openSub(null)}
      onclick={() => {
        const target = conn;
        close();
        store.openEditConnectionModal(target);
      }}
    >
      <svg class="ico" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35">
        <path d="M11.2 2.6a1.6 1.6 0 0 1 2.2 2.2L5.6 12.6l-3 .8.8-3 7.8-7.8Z" stroke-linejoin="round" />
      </svg>
      <span class="lbl">{tr("Edit")}</span>
      <span class="kbd">{store.shortcutLabel("win.edit-connection")}</span>
    </button>

    <button
      type="button"
      class="ctx-item"
      onmouseenter={() => openSub(null)}
      onclick={() => {
        const target = conn;
        close();
        store.openConnectionActionModal("rename", target);
      }}
    >
      <svg class="ico" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35">
        <path d="M5.5 3h5M5.5 13h5M8 3v10" stroke-linecap="round" />
      </svg>
      <span class="lbl">{tr("Rename…")}</span>
      <span class="kbd">{store.shortcutLabel("win.rename-connection")}</span>
    </button>

    {#if !conn.is_dynamic}
      <button
        type="button"
        class="ctx-item"
        onmouseenter={() => openSub(null)}
        onclick={() => {
          const target = conn;
          close();
          store.openConnectionActionModal("move", target);
        }}
      >
        <svg class="ico" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35">
          <path d="M2.2 4.3A1.3 1.3 0 0 1 3.5 3h2.8l1.3 1.5h4.9a1.3 1.3 0 0 1 1.3 1.3v6a1.3 1.3 0 0 1-1.3 1.3h-9a1.3 1.3 0 0 1-1.3-1.3V4.3Z" />
          <path d="M6.3 8.8h3.4M8.4 7.3 9.9 8.8l-1.5 1.5" stroke-linecap="round" stroke-linejoin="round" />
        </svg>
        <span class="lbl">{tr("Move to Group…")}</span>
        <span class="kbd">{store.shortcutLabel("win.move-to-group")}</span>
      </button>
    {/if}

    <!-- Duplicate > Submenu -->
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
        <span class="lbl">{tr("Duplicate")}</span>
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
              const target = conn;
              close();
              void store.duplicateConnectionById(target);
            }}
          >
            <svg class="ico" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35">
              <rect x="5.3" y="5.3" width="8" height="8" rx="1.4" />
              <path d="M10.7 5.3V3.8A1.3 1.3 0 0 0 9.4 2.5H3.8a1.3 1.3 0 0 0-1.3 1.3v5.6a1.3 1.3 0 0 0 1.3 1.3h1.5" />
            </svg>
            <span class="lbl">{tr("Duplicate")}</span>
            <span class="kbd">{store.shortcutLabel("win.duplicate-connection")}</span>
          </button>

          <button
            type="button"
            class="ctx-item"
            onclick={() => {
              const target = conn;
              close();
              store.openConnectionActionModal("duplicate_range", target);
            }}
          >
            <svg class="ico" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35">
              <path d="M3 4.5h10M3 8h10M3 11.5h6" stroke-linecap="round" />
              <path d="M11.8 10.2v3M10.3 11.7h3" stroke-linecap="round" />
            </svg>
            <span class="lbl">{tr("Duplicate as Range…")}</span>
          </button>

          <button
            type="button"
            class="ctx-item"
            onclick={() => {
              const target = conn;
              close();
              store.openDuplicateWizardModal(target);
            }}
          >
            <svg class="ico" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35">
              <path d="m3 13 6.2-6.2M10.5 3.2v2.2M9.4 4.3h2.2M12.6 6.6v1.6M11.8 7.4h1.6" stroke-linecap="round" />
            </svg>
            <span class="lbl">{tr("Duplicate via Wizard…")}</span>
          </button>
        </div>
      {/if}
    </div>

    <!-- Copy > Submenu -->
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
            <span class="val-hint">{conn.host}</span>
          </button>

          {#if !isCloudProtocol(conn.protocol)}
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
              <span class="val-hint">:{conn.port}</span>
            </button>
          {/if}

          {#if conn.username}
            <button
              type="button"
              class="ctx-item"
              onclick={() => {
                const user = conn.username ?? "";
                close();
                void store.copyText(tr("username"), user);
              }}
            >
              <span class="lbl">{tr("Copy Username")}</span>
              <span class="val-hint">{conn.username}</span>
            </button>
          {/if}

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

          <button
            type="button"
            class="ctx-item"
            onclick={() => {
              const name = conn.name;
              close();
              void store.copyText(tr("name"), name);
            }}
          >
            <span class="lbl">{tr("Copy Connection Name")}</span>
          </button>
        </div>
      {/if}
    </div>

    {#if activeTab && activeTab.kind === "terminal"}
      <div class="ctx-sep"></div>

      <!-- Live Session Controls -->
      <button
        type="button"
        class="ctx-item"
        onmouseenter={() => openSub(null)}
        onclick={() => {
          const id = activeTab.id;
          close();
          store.toggleTabBroadcast(id);
        }}
      >
        <svg class={["ico", activeTab.broadcast && "accent-on"]} viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35">
          <circle cx="8" cy="8" r="1.4" fill="currentColor" stroke="none" />
          <path d="M5.4 5.4a3.7 3.7 0 0 0 0 5.2M10.6 5.4a3.7 3.7 0 0 1 0 5.2M3.4 3.4a6.5 6.5 0 0 0 0 9.2M12.6 3.4a6.5 6.5 0 0 1 0 9.2" stroke-linecap="round" />
        </svg>
        <span class="lbl">{tr("Broadcast Input")}</span>
        {#if activeTab.broadcast}
          <span class="on-dot" title={tr("Active")}></span>
        {/if}
      </button>

      <!-- Activity Monitor > Submenu -->
      <div
        class="sub-anchor"
        onmouseenter={() => openSub("activity")}
        onmouseleave={scheduleClearSub}
      >
        <button
          type="button"
          class={["ctx-item", activeSubmenu === "activity" && "sub-open"]}
          onclick={() => openSub("activity")}
        >
          <svg
            class={["ico", activeTab.activityMonitorMode && activeTab.activityMonitorMode !== "off" && "accent-on"]}
            viewBox="0 0 16 16"
            fill="none"
            stroke="currentColor"
            stroke-width="1.35"
          >
            <path d="M1.8 8.5h2.7l1.6-4.1 2.4 7.2 1.8-4.1h3.9" stroke-linecap="round" stroke-linejoin="round" />
          </svg>
          <span class="lbl">{tr("Activity Monitor")}</span>
          <span class="arrow">›</span>
        </button>

        {#if activeSubmenu === "activity"}
          <div
            {@attach keepInside}
            class={["ctx-submenu", position.flipLeft && "flip-left"]}
            onmouseenter={() => openSub("activity")}
            onmouseleave={scheduleClearSub}
          >
            {#each [
              { id: "off", label: tr("Off") },
              { id: "activity", label: tr("Monitor for Activity") },
              { id: "silence", label: tr("Monitor for Silence") },
            ] as const as mode (mode.id)}
              <button
                type="button"
                class="ctx-item"
                onclick={() => {
                  const id = activeTab.id;
                  close();
                  store.setTabActivityMonitor(id, mode.id);
                }}
              >
                <span class="lbl">{mode.label}</span>
                {#if (activeTab.activityMonitorMode ?? "off") === mode.id}
                  <span class="check-mark">✓</span>
                {/if}
              </button>
            {/each}
          </div>
        {/if}
      </div>

      <!-- Share Session > Submenu -->
      {#if shareTab && (store.sharesWithAi || store.sharesWithPeople)}
        <div
          class="sub-anchor"
          onmouseenter={() => openSub("share")}
          onmouseleave={scheduleClearSub}
        >
          <button
            type="button"
            class={["ctx-item", activeSubmenu === "share" && "sub-open"]}
            onclick={() => openSub("share")}
          >
            <svg
              class={["ico", (shareTab.shareMode ?? "none") !== "none" && "accent-on"]}
              viewBox="0 0 16 16"
              fill="none"
              stroke="currentColor"
              stroke-width="1.35"
            >
              <circle cx="4" cy="8" r="1.7" />
              <circle cx="12" cy="4" r="1.7" />
              <circle cx="12" cy="12" r="1.7" />
              <path d="m5.5 7.2 5-2.4M5.5 8.8l5 2.4" />
            </svg>
            <span class="lbl">{tr("Share Session")}</span>
            <span class="arrow">›</span>
          </button>

          {#if activeSubmenu === "share"}
            <div
              {@attach keepInside}
              class={["ctx-submenu tools-sub", position.flipLeft && "flip-left"]}
              onmouseenter={() => openSub("share")}
              onmouseleave={scheduleClearSub}
            >
              <ShareMenuItems tab={shareTab} onclose={close} />
            </div>
          {/if}
        </div>
      {/if}
    {/if}

    <div class="ctx-sep"></div>

    <!-- 3. Tools & Session Log -->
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
          class={["ctx-submenu tools-sub", position.flipLeft && "flip-left"]}
          onmouseenter={() => openSub("tools")}
          onmouseleave={scheduleClearSub}
        >
          <button
            type="button"
            class="ctx-item"
            disabled={!isSshLike}
            onclick={() => {
              const target = conn;
              close();
              void store.openSftpBrowser(target);
            }}
          >
            <svg class="ico" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35">
              <path d="M2.2 4.3A1.3 1.3 0 0 1 3.5 3h2.8l1.3 1.5h4.9a1.3 1.3 0 0 1 1.3 1.3v6a1.3 1.3 0 0 1-1.3 1.3h-9a1.3 1.3 0 0 1-1.3-1.3V4.3Z" />
            </svg>
            <span class="lbl">{tr("Open SFTP")}</span>
          </button>

          <button
            type="button"
            class="ctx-item"
            disabled={!isSshLike}
            onclick={() => {
              const target = conn;
              close();
              store.openConnectionActionModal("edit_remote_file", target);
            }}
          >
            <svg class="ico" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35">
              <path d="M3.5 2.5h5.8L12.5 5.7v7.8h-9v-11Z" stroke-linejoin="round" />
              <path d="M6 9.5h4M6 7.2h2.2" stroke-linecap="round" />
            </svg>
            <span class="lbl">{tr("Edit Remote File…")}</span>
          </button>

          <button
            type="button"
            class="ctx-item"
            disabled={!isSshLike}
            onclick={() => {
              const target = conn;
              close();
              store.openConnectionActionModal("setup_key_auth", target);
            }}
          >
            <svg class="ico" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35">
              <circle cx="5.8" cy="6.2" r="2.5" />
              <path d="m7.7 8.1 5.6 5.6M11.1 11.5l1.5-1.5" stroke-linecap="round" />
            </svg>
            <span class="lbl">{tr("Set Up Key Authentication…")}</span>
          </button>

          <button
            type="button"
            class="ctx-item"
            disabled={!isSshLike}
            onclick={() => {
              const target = conn;
              close();
              void store.browseThrough(target);
            }}
          >
            <svg class="ico" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35">
              <rect x="2" y="3" width="12" height="10" rx="1.6" />
              <path d="M2 6.2h12M4.2 4.6h.01M6.2 4.6h.01" stroke-linecap="round" />
            </svg>
            <span class="lbl">{tr("Browse Through This Server")}</span>
          </button>

          {#if activeTunnelTab}
            <button
              type="button"
              class="ctx-item danger"
              onclick={() => {
                const tid = activeTunnelTab.id;
                close();
                void store.closeTab(tid);
              }}
            >
              <svg class="ico" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35">
                <rect x="4" y="4" width="8" height="8" rx="1.4" />
              </svg>
              <span class="lbl">{tr("Stop SOCKS Proxy")}</span>
            </button>
          {:else}
            <button
              type="button"
              class="ctx-item"
              disabled={!isSshLike}
              onclick={() => {
                const target = conn;
                close();
                void store.openConnectionTool(target, "browser_tunnel");
              }}
            >
              <svg class="ico" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35">
                <circle cx="8" cy="8" r="5.8" />
                <path d="M2.3 8h11.4M8 2.2a8.5 8.5 0 0 1 0 11.6M8 2.2a8.5 8.5 0 0 0 0 11.6" />
              </svg>
              <span class="lbl">{tr("Start SOCKS Proxy")}</span>
            </button>
          {/if}

          <button
            type="button"
            class="ctx-item"
            onclick={() => {
              const target = conn;
              close();
              store.openConnectionActionModal("execute_snippet", target);
            }}
          >
            <svg class="ico" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35">
              <rect x="2" y="2.8" width="12" height="10.4" rx="1.8" />
              <path d="m4.8 6.4 2 1.6-2 1.6M8.2 9.6h2.8" stroke-linecap="round" stroke-linejoin="round" />
            </svg>
            <span class="lbl">{tr("Execute Snippet…")}</span>
          </button>

          <button
            type="button"
            class="ctx-item"
            disabled={!isSshLike}
            onclick={() => {
              const target = conn;
              close();
              store.openConnectionActionModal("run_local_script", target);
            }}
          >
            <svg class="ico" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35">
              <path d="M4.5 3.3 12.2 8l-7.7 4.7V3.3Z" stroke-linejoin="round" />
            </svg>
            <span class="lbl">{tr("Run Local Script…")}</span>
          </button>
        </div>
      {/if}
    </div>

    <button
      type="button"
      class="ctx-item"
      onmouseenter={() => openSub(null)}
      onclick={() => {
        const target = conn;
        close();
        store.openConnectionActionModal("session_log", target);
      }}
    >
      <svg class="ico" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35">
        <path d="M3.5 2.5h6l3 3v8h-9v-11Z" stroke-linejoin="round" />
        <path d="M5.7 7.5h4.6M5.7 10h3.2" stroke-linecap="round" />
      </svg>
      <span class="lbl">{tr("Session Log…")}</span>
    </button>

    <button
      type="button"
      class="ctx-item"
      onmouseenter={() => openSub(null)}
      onclick={() => {
        const name = conn.name;
        close();
        store.recordingsView = { name };
      }}
    >
      <svg class="ico" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35">
        <circle cx="8" cy="8" r="5.7" />
        <circle cx="8" cy="8" r="2" fill="currentColor" stroke="none" />
      </svg>
      <span class="lbl">{tr("Recordings…")}</span>
    </button>

    {#if !conn.is_dynamic}
      <div class="ctx-sep"></div>

      <!-- 4. Destructive -->
      <button
        type="button"
        class="ctx-item danger"
        onmouseenter={() => openSub(null)}
        onclick={() => {
          const target = conn;
          close();
          void store.removeConnection(target);
        }}
      >
        <svg class="ico" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35">
          <path d="M3 4.5h10M6 4.5V3.1a.8.8 0 0 1 .8-.8h2.4a.8.8 0 0 1 .8.8v1.4M4.3 4.5l.6 8.3a1.2 1.2 0 0 0 1.2 1.1h3.8a1.2 1.2 0 0 0 1.2-1.1l.6-8.3" stroke-linecap="round" stroke-linejoin="round" />
        </svg>
        <span class="lbl">{tr("Delete")}</span>
        <span class="kbd">{store.platform === "macos" ? "⌫" : tr("Del")}</span>
      </button>
    {/if}
  </div>
{/if}

<style>
  .ctx-menu,
  .ctx-submenu {
    min-width: 224px;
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
  }

  .ctx-menu {
    position: fixed;
    z-index: 90;
  }

  /* The longest menu has to fit in the smallest window. */
  @media (max-height: 640px) {
    .ctx-menu > .ctx-item,
    .ctx-menu > .sub-anchor > .ctx-item {
      height: 25px;
    }

    .ctx-menu > .ctx-sep {
      margin-top: 2px;
      margin-bottom: 2px;
    }
  }

  .sub-anchor {
    position: relative;
  }

  .ctx-submenu {
    position: absolute;
    top: -5px;
    left: calc(100% + 4px);
    min-width: 220px;
    z-index: 95;
  }

  .ctx-submenu.tools-sub {
    min-width: 236px;
  }

  .ctx-submenu.flip-left {
    left: auto;
    right: calc(100% + 4px);
  }

  .ctx-title {
    padding: 4px 9px 3px;
    font-size: 11px;
    color: var(--text-muted);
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

  .ico.star-on {
    color: var(--status-amber);
  }

  .ico.accent-on {
    color: var(--accent-blue);
  }

  .on-dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--accent-orange);
    flex-shrink: 0;
  }

  .check-mark {
    font-size: 12px;
    color: var(--accent-blue);
    font-weight: 700;
    flex-shrink: 0;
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
    font-family: var(--font-sans);
    letter-spacing: 0.02em;
    flex-shrink: 0;
  }

  .arrow {
    font-size: 15px;
    color: var(--text-muted);
    line-height: 1;
    flex-shrink: 0;
  }

  .val-hint {
    font-size: 11px;
    font-family: var(--font-mono);
    color: var(--text-muted);
    max-width: 96px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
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

  .ctx-item.danger:hover {
    background: rgba(241, 92, 92, 0.14);
  }
</style>
