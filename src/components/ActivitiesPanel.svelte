<script lang="ts">
  import { formatLocale, rich, tr, trBackend } from "../lib/i18n.svelte";
  import { cancelFileTransfer, type FileTransfer } from "../lib/fileTransfers.svelte";
  import { addressOf, isDesktopProtocol, isProxyTab as isTunnelTab, protocolLabel } from "../lib/protocol";
  import { quickTarget } from "../lib/quickTarget";
  import { store } from "../lib/stores.svelte";
  import type { AppTab, HistoryDto } from "../lib/types";

  let secSessions = $state(true);
  let secTunnels = $state(true);
  let secTasks = $state(true);
  let secHistory = $state(true);
  let secAlerts = $state(true);
  let nowMs = $state(Date.now());

  $effect(() => {
    const timer = setInterval(() => {
      nowMs = Date.now();
    }, 30_000);
    return () => clearInterval(timer);
  });

  /** The ports that a terminal forwards, such as `-L 8080:db:80`. */
  function forwardsOf(t: AppTab): string[] {
    if (t.kind !== "terminal" || !/^(mptcpize run )?ssh\s/.test(t.commandPreview ?? "")) return [];
    // No look-behind: before macOS 13.3 it keeps the whole program from being read.
    return (t.commandPreview ?? "").match(/\s-[DLR] \S+/g)?.map((found) => found.trim()) ?? [];
  }

  const activeTunnels = $derived(
    store
      .sessionTabs()
      .filter((t) => t.status !== "exited" && (isTunnelTab(t) || forwardsOf(t).length > 0)),
  );

  const liveSessions = $derived(
    store.sessionTabs().filter(
      (t) =>
        t.status !== "exited" &&
        (t.kind === "terminal" || t.kind === "desktop" || t.kind === "sftp" || t.kind === "web") &&
        !isTunnelTab(t),
    ),
  );

  const activeBgTasks = $derived.by(() => {
    const items: { id: string; title: string; subtitle: string; progress: number | null; copy?: FileTransfer }[] = [
      ...store.fileTransfers.map((copy) => ({
        id: copy.id,
        title: copy.title,
        subtitle: `${copy.status} · ${copy.destination}`,
        progress: copy.percent,
        copy,
      })),
      ...store.backgroundTasks,
    ];
    for (const [gid, busy] of Object.entries(store.refreshingGroups)) {
      if (!busy) continue;
      const g = store.groups.find((x) => x.id === gid);
      items.push({
        id: `refresh-${gid}`,
        title: tr("Refreshing: {name}", { name: g?.name ?? tr("Dynamic folder") }),
        subtitle: g?.cluster
          ? tr("Kubernetes Cluster · Running")
          : g?.is_proxmox ? tr("Proxmox VE Discovery · Running") : g?.is_docker ? tr("Docker Discovery · Running") : g?.mesh ? tr("Private Network · Running") : tr("Dynamic Folder · Running"),
        progress: null,
      });
    }
    return items;
  });

  function sessionEndpoint(tab: AppTab): string {
    const proto = protocolLabel(tab.protocol ?? tab.kind);
    if (tab.connectionId) {
      const conn = store.connections.find((c) => c.id === tab.connectionId);
      if (conn) {
        return `${proto} · ${conn.username ? `${conn.username}@` : ""}${conn.host}`;
      }
    }
    return tab.commandPreview ?? proto;
  }

  function formatDuration(startedAt?: string): string {
    if (!startedAt) return "";
    const diffMs = Math.max(0, nowMs - new Date(startedAt).getTime());
    const mins = Math.floor(diffMs / 60_000);
    const h = Math.floor(mins / 60);
    const m = mins % 60;
    return `${String(h).padStart(2, "0")}h ${String(m).padStart(2, "0")}m`;
  }

  function formatTime(iso: string): string {
    try {
      const d = new Date(iso);
      return d.toLocaleString(formatLocale(), {
        month: "short",
        day: "numeric",
        hour: "2-digit",
        minute: "2-digit",
      });
    } catch {
      return iso;
    }
  }

  function formatClock(iso: string): string {
    try {
      const d = new Date(iso);
      return d.toLocaleTimeString(formatLocale(), { hour: "2-digit", minute: "2-digit" });
    } catch {
      return "";
    }
  }

  async function reconnectHistory(item: HistoryDto): Promise<void> {
    if (!item.is_quick_connect) {
      const existing = store.connections.find((c) => c.id === item.connection_id);
      if (existing) {
        await store.openConnection(existing);
        return;
      }
    }
    const proto = item.protocol.toLowerCase();
    if (isDesktopProtocol(proto)) {
      const defaultPort = proto === "rdp" ? 3389 : 5900;
      const target = quickTarget(item.host, item.port === defaultPort ? null : item.port, item.username);
      store.openQuickDesktop(proto, target);
      return;
    }
    const defaultPort = proto === "telnet" ? 23 : 22;
    const target = quickTarget(item.host, item.port === defaultPort ? null : item.port, item.username);
    await store.openQuickConnect(target, proto);
  }

  /** How a past session ended: its duration, or why there was none. */
  function outcome(item: HistoryDto): { text: string; failed: boolean } {
    if (!item.ended_at) return { text: item.successful ? "" : tr("Not completed"), failed: false };
    if (!item.successful) return { text: item.error_message ? trBackend(item.error_message) : tr("Failed"), failed: true };
    const secs = Math.max(
      0,
      Math.round((Date.parse(item.ended_at) - Date.parse(item.started_at)) / 1000),
    );
    const lasted =
      secs < 60
        ? `${secs}s`
        : secs < 3600
          ? `${Math.floor(secs / 60)}m`
          : `${Math.floor(secs / 3600)}h ${Math.floor((secs % 3600) / 60)}m`;
    const reason =
      item.error_message ?? (item.exit_code ? tr("exit code {exit_code}", { exit_code: item.exit_code }) : null);
    return { text: reason ? `${lasted} · ${reason}` : lasted, failed: false };
  }

  async function clearAll(): Promise<void> {
    store.activityEvents = [];
    if (store.history.length > 0) {
      await store.wipeHistory();
    }
  }
</script>

<div class="panel">
  <div class="panel-header">
    <span class="panel-title">{tr("Activities")}</span>
    {#if store.history.length > 0 || store.activityEvents.length > 0}
      <button class="clear-btn" onclick={() => void clearAll()} title={tr("Clear history and notifications")}>
        <svg viewBox="0 0 16 16" width="12" height="12" fill="none" stroke="currentColor" stroke-width="1.35">
          <path d="M3 4.5h10M6 4.5V3.1a.8.8 0 0 1 .8-.8h2.4a.8.8 0 0 1 .8.8v1.4M4.3 4.5l.6 8.3a1.2 1.2 0 0 0 1.2 1.1h3.8a1.2 1.2 0 0 0 1.2-1.1l.6-8.3" stroke-linecap="round" stroke-linejoin="round" />
        </svg>
        <span>{tr("Clear")}</span>
      </button>
    {/if}
  </div>

  <div class="scroll">
    <!-- 1. ACTIVE SESSIONS -->
    <section class="act-section">
      <button class="sec-head" onclick={() => (secSessions = !secSessions)}>
        <span>{tr("Active Sessions ({count})", { count: liveSessions.length })}</span>
        <svg class={["sec-chev", !secSessions && "closed"]} viewBox="0 0 12 12" width="10" height="10" fill="none" stroke="currentColor" stroke-width="1.6">
          <path d="M2.8 4.2 6 7.8l3.2-3.6" stroke-linecap="round" stroke-linejoin="round" />
        </svg>
      </button>
      {#if secSessions}
        {#if liveSessions.length === 0}
          <div class="muted-note">{tr("No active sessions.")}</div>
        {:else}
          <div class="items">
            {#each liveSessions as tab (tab.id)}
              <div class={["session-card", store.activeTabId === tab.id && "focused"]}>
                <button class="row-main" onclick={() => store.focusTab(tab.id)}>
                  <span
                    class={[
                      "dot",
                      tab.status === "connected" && "connected",
                      tab.status === "connecting" && "connecting",
                    ]}
                  ></span>
                  <div class="row-text">
                    <span class="row-name">{tab.title}</span>
                    <span class="row-sub">{sessionEndpoint(tab)}</span>
                    {#if tab.startedAt}
                      <span class="row-meta">{formatDuration(tab.startedAt)}</span>
                    {/if}
                  </div>
                </button>
                <div class="card-actions">
                  <button
                    class="act-ico"
                    title={tr("Focus session")}
                    aria-label={tr("Focus {title}", { title: tab.title })}
                    onclick={() => store.focusTab(tab.id)}
                  >
                    <svg viewBox="0 0 16 16" width="12" height="12" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round">
                      <path d="M3.5 5.2 6.5 8l-3 2.8M8 10.8h4.5" />
                    </svg>
                  </button>
                  <button
                    class="act-ico danger"
                    title={tr("Close session")}
                    aria-label={tr("Close {title}", { title: tab.title })}
                    onclick={() => void store.closeTab(tab.id)}
                  >
                    ×
                  </button>
                </div>
              </div>
            {/each}
          </div>
        {/if}
      {/if}
    </section>

    <!-- 2. TUNNELS & PORT FORWARDS -->
    <section class="act-section">
      <button class="sec-head" onclick={() => (secTunnels = !secTunnels)}>
        <span>{tr("Tunnels & Port Forwards ({count})", { count: activeTunnels.length })}</span>
        <svg class={["sec-chev", !secTunnels && "closed"]} viewBox="0 0 12 12" width="10" height="10" fill="none" stroke="currentColor" stroke-width="1.6">
          <path d="M2.8 4.2 6 7.8l3.2-3.6" stroke-linecap="round" stroke-linejoin="round" />
        </svg>
      </button>
      {#if secTunnels}
        {#if activeTunnels.length === 0}
          <div class="muted-note">{tr("No active tunnels.")}</div>
        {:else}
          <div class="items">
            {#each activeTunnels as tab (tab.id)}
              <div class="tunnel-card">
                <button class="row-main" onclick={() => store.selectTab(tab.id)}>
                  <svg class="tunnel-ico" viewBox="0 0 16 16" width="13" height="13" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round">
                    <path d="M3 5.5h10M10.5 3 13 5.5 10.5 8M13 10.5H3M5.5 8 3 10.5 5.5 13" />
                  </svg>
                  <div class="row-text">
                    <span class="row-name">{tab.title}</span>
                    <span class="row-sub" title={forwardsOf(tab).join("\n")}>{#if isTunnelTab(tab)}{#each rich("SSH Tunnel · <1>Active</1>") as part}{#if part.tag === 1}<strong class="ok-txt">{part.text}</strong>{:else}{part.text}{/if}{/each}{:else}{forwardsOf(tab).join(" · ")}{/if}</span>
                  </div>
                </button>
                <div class="card-actions">
                  <button
                    class="act-ico"
                    title={tr("Inspect tunnel")}
                    onclick={() => store.selectTab(tab.id)}
                  >
                    ×
                  </button>
                  {#if isTunnelTab(tab)}
                    <button
                      class="stop-sq"
                      title={tr("Stop tunnel")}
                      aria-label={tr("Stop {title}", { title: tab.title })}
                      onclick={() => void store.closeTab(tab.id)}
                    ></button>
                  {/if}
                </div>
              </div>
            {/each}
          </div>
        {/if}
      {/if}
    </section>

    <!-- 3. BACKGROUND TASKS -->
    <section class="act-section">
      <button class="sec-head" onclick={() => (secTasks = !secTasks)}>
        <span>{tr("Background Tasks ({count})", { count: activeBgTasks.length })}</span>
        <svg class={["sec-chev", !secTasks && "closed"]} viewBox="0 0 12 12" width="10" height="10" fill="none" stroke="currentColor" stroke-width="1.6">
          <path d="M2.8 4.2 6 7.8l3.2-3.6" stroke-linecap="round" stroke-linejoin="round" />
        </svg>
      </button>
      {#if secTasks}
        {#if activeBgTasks.length === 0}
          <div class="muted-note">{tr("No background tasks running.")}</div>
        {:else}
          <div class="items">
            {#each activeBgTasks as task (task.id)}
              <div class="task-card">
                <div class="task-top">
                  <svg class="task-ico" viewBox="0 0 16 16" width="13" height="13" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round">
                    <path d="M5.5 3.5v9M3.5 5.5l2-2 2 2M10.5 12.5v-9M8.5 10.5l2 2 2-2" />
                  </svg>
                  <span class="row-name">{task.title}</span>
                  {#if task.copy}
                    <button
                      class="act-ico danger task-cancel"
                      title={tr("Cancel Copy")}
                      aria-label={tr("Cancel Copy")}
                      disabled={task.copy.cancelling}
                      onclick={() => task.copy && cancelFileTransfer(task.copy)}
                    >
                      ×
                    </button>
                  {/if}
                </div>
                <div class={["task-bar-row", task.copy && "stacked"]}>
                  <span class="row-sub" title={task.subtitle}>{task.subtitle}</span>
                  <div
                    class="prog-track"
                    role="progressbar"
                    aria-label={task.title}
                    aria-valuemin="0"
                    aria-valuemax="100"
                    aria-valuenow={task.progress}
                  >
                    <div
                      class={["prog-fill", task.progress === null && "indeterminate"]}
                      style={task.progress !== null ? `width: ${Math.min(100, Math.max(4, task.progress))}%` : undefined}
                    ></div>
                  </div>
                </div>
              </div>
            {/each}
          </div>
        {/if}
      {/if}
    </section>

    <!-- 4. RECENT HISTORY -->
    <section class="act-section">
      <button class="sec-head" onclick={() => (secHistory = !secHistory)}>
        <span>{tr("Recent History ({count})", { count: store.history.length })}</span>
        <svg class={["sec-chev", !secHistory && "closed"]} viewBox="0 0 12 12" width="10" height="10" fill="none" stroke="currentColor" stroke-width="1.6">
          <path d="M2.8 4.2 6 7.8l3.2-3.6" stroke-linecap="round" stroke-linejoin="round" />
        </svg>
      </button>
      {#if secHistory}
        {#if store.history.length === 0}
          <div class="muted-note">{tr("Connections you launch will appear here.")}</div>
        {:else}
          <div class="history-list">
            {#each store.history as item (item.id)}
              <button
                class="history-row"
                onclick={() => void reconnectHistory(item)}
                title={tr("Click to reconnect")}
              >
                <div class="row-text">
                  <span class="row-name">{trBackend(item.connection_name)}</span>
                  <span class="row-sub">
                    {protocolLabel(item.protocol)} · {item.username ? `${item.username}@` : ""}{addressOf(item)}
                  </span>
                  {#if outcome(item).text}
                    <span class={["row-meta", outcome(item).failed && "failed"]}>
                      {outcome(item).text}
                    </span>
                  {/if}
                </div>
                <span class="time">{formatTime(item.started_at)}</span>
              </button>
            {/each}
          </div>
        {/if}
      {/if}
    </section>

    <!-- 5. APP NOTIFICATIONS -->
    <section class="act-section">
      <button class="sec-head" onclick={() => (secAlerts = !secAlerts)}>
        <span>{tr("App Notifications ({count})", { count: store.activityEvents.length })}</span>
        <svg class={["sec-chev", !secAlerts && "closed"]} viewBox="0 0 12 12" width="10" height="10" fill="none" stroke="currentColor" stroke-width="1.6">
          <path d="M2.8 4.2 6 7.8l3.2-3.6" stroke-linecap="round" stroke-linejoin="round" />
        </svg>
      </button>
      {#if secAlerts}
        {#if store.activityEvents.length === 0}
          <div class="muted-note">{tr("No app notifications yet.")}</div>
        {:else}
          <div class="alerts-card">
            {#each store.activityEvents.slice(0, 10) as evt (evt.id)}
              <div class="alert-row">
                {#if evt.kind === "warn" || evt.kind === "error"}
                  <svg class={["alert-ico", evt.kind]} viewBox="0 0 16 16" width="13" height="13" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linejoin="round">
                    <path d="M8 2.4 14 13H2L8 2.4Z" />
                    <path d="M8 6.4v2.8" stroke-linecap="round" />
                    <circle cx="8" cy="11.2" r="0.6" fill="currentColor" stroke="none" />
                  </svg>
                {:else}
                  <svg class="alert-ico ok" viewBox="0 0 16 16" width="13" height="13" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round">
                    <path d="m3.2 8.4 3.1 3.1 6.5-6.8" />
                  </svg>
                {/if}
                <div class="row-text">
                  <span class="alert-title">{evt.title}</span>
                  <span class="row-meta">{evt.detail} · {formatClock(evt.timestamp)}</span>
                </div>
              </div>
            {/each}
          </div>
        {/if}
      {/if}
    </section>
  </div>
</div>

<style>
  .panel {
    display: flex;
    flex-direction: column;
    flex: 1;
    min-height: 0;
  }

  .panel-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 11px 10px 8px;
    border-bottom: 1px solid var(--border-subtle);
  }

  .panel-title {
    font-size: 11.5px;
    font-weight: 700;
    text-transform: uppercase;
    letter-spacing: 0.05em;
    color: var(--text-primary);
  }

  .clear-btn {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-size: 11.5px;
    color: var(--text-muted);
    padding: 3px 7px;
    border-radius: 5px;
  }

  .clear-btn:hover {
    background: var(--bg-elevated);
    color: var(--text-primary);
  }

  .scroll {
    flex: 1;
    overflow-y: auto;
    padding: 6px 8px 14px;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .act-section {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .sec-head {
    width: 100%;
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 3px 3px 2px;
    font-size: 10.5px;
    font-weight: 700;
    text-transform: uppercase;
    letter-spacing: 0.05em;
    color: var(--text-muted);
    text-align: left;
  }

  .sec-head:hover {
    color: var(--text-secondary);
  }

  .sec-chev {
    transition: transform 140ms ease;
    flex-shrink: 0;
  }

  .sec-chev.closed {
    transform: rotate(-90deg);
  }

  .muted-note {
    font-size: 11.5px;
    color: var(--text-muted);
    padding: 4px 6px 6px;
  }

  .items {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .session-card,
  .tunnel-card {
    display: flex;
    align-items: flex-start;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    border-radius: 8px;
    padding: 8px 8px 8px 10px;
    gap: 6px;
  }

  .session-card.focused {
    border-color: var(--border-strong);
    background: color-mix(in srgb, var(--text-primary) 3%, transparent);
  }

  .row-main {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: flex-start;
    gap: 8px;
    text-align: left;
  }

  .dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--status-amber);
    flex-shrink: 0;
    margin-top: 5px;
  }

  .dot.connected {
    background: var(--status-green);
    box-shadow: 0 0 6px rgba(56, 211, 153, 0.4);
  }

  .dot.connecting {
    background: var(--status-amber);
  }

  .tunnel-ico {
    color: var(--text-secondary);
    flex-shrink: 0;
    margin-top: 3px;
  }

  .row-text {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
    flex: 1;
  }

  .row-name {
    font-size: 12.4px;
    font-weight: 600;
    color: var(--text-primary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .row-sub {
    font-size: 11px;
    color: var(--text-secondary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .row-meta {
    font-size: 10.5px;
    color: var(--text-muted);
  }

  .row-meta.failed {
    color: var(--status-red);
    overflow-wrap: anywhere;
  }

  .ok-txt {
    color: var(--status-green);
    font-weight: 500;
  }

  .card-actions {
    display: flex;
    align-items: center;
    gap: 3px;
    flex-shrink: 0;
  }

  .act-ico {
    width: 22px;
    height: 22px;
    border-radius: 5px;
    color: var(--text-muted);
    font-size: 14px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
  }

  .act-ico:hover {
    background: var(--bg-elevated);
    color: var(--text-primary);
  }

  .act-ico.danger:hover {
    background: rgba(241, 92, 92, 0.16);
    color: var(--status-red);
  }

  .stop-sq {
    width: 11px;
    height: 11px;
    border-radius: 2px;
    background: var(--status-red);
    margin: 0 3px;
    flex-shrink: 0;
  }

  .stop-sq:hover {
    filter: brightness(1.15);
  }

  .task-card {
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    border-radius: 8px;
    padding: 8px 10px;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .task-top {
    display: flex;
    align-items: center;
    gap: 7px;
    min-width: 0;
  }

  .task-ico {
    color: var(--text-secondary);
    flex-shrink: 0;
  }

  .task-bar-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }

  .task-bar-row.stacked {
    flex-direction: column;
    align-items: stretch;
  }

  .stacked .prog-track {
    width: 100%;
  }

  .task-cancel {
    margin-left: auto;
    flex-shrink: 0;
  }

  .prog-track {
    width: 90px;
    height: 5px;
    border-radius: 999px;
    background: var(--bg-elevated);
    overflow: hidden;
    flex-shrink: 0;
  }

  .prog-fill {
    height: 100%;
    border-radius: 999px;
    background: var(--accent-blue);
    transition: width 180ms ease;
  }

  .prog-fill.indeterminate {
    width: 45%;
    animation: task-slide 1.1s ease-in-out infinite alternate;
  }

  @keyframes task-slide {
    from {
      transform: translateX(0%);
    }
    to {
      transform: translateX(125%);
    }
  }

  .history-list {
    display: flex;
    flex-direction: column;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    border-radius: 8px;
    overflow: hidden;
  }

  .history-row {
    width: 100%;
    padding: 8px 10px;
    border-top: 1px solid color-mix(in srgb, var(--text-primary) 4%, transparent);
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 8px;
    text-align: left;
  }

  .history-row:first-child {
    border-top: none;
  }

  .history-row:hover {
    background: var(--bg-hover);
  }

  .time {
    font-size: 10.5px;
    color: var(--text-muted);
    flex-shrink: 0;
    margin-top: 2px;
  }

  .alerts-card {
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    border-radius: 8px;
    overflow: hidden;
  }

  .alert-row {
    display: flex;
    align-items: flex-start;
    gap: 8px;
    padding: 8px 10px;
    border-top: 1px solid color-mix(in srgb, var(--text-primary) 4%, transparent);
  }

  .alert-row:first-child {
    border-top: none;
  }

  .alert-ico {
    flex-shrink: 0;
    margin-top: 2px;
  }

  .alert-ico.warn {
    color: var(--status-amber);
  }

  .alert-ico.error {
    color: var(--status-red);
  }

  .alert-ico.ok {
    color: var(--status-green);
  }

  .alert-title {
    font-size: 12px;
    font-weight: 500;
    color: var(--text-primary);
    line-height: 1.3;
  }
</style>
