<script lang="ts">
  import { tr, trn } from "../lib/i18n.svelte";
  import { onMount } from "svelte";
  import ConnectionIcon from "./ConnectionIcon.svelte";
  import { store } from "../lib/stores.svelte";
  import type { ConnectionDto, HistoryDto, WorkspaceLayout } from "../lib/types";

  onMount(() => {
    void store.loadHistory();
  });

  const connById = $derived(new Map(store.connections.map((c) => [c.id, c])));

  interface RecentItem {
    key: string;
    name: string;
    subtitle: string;
    timeLabel: string;
    conn: ConnectionDto | null;
    isLocal: boolean;
  }

  function formatRelativeTime(iso: string): string {
    const ms = Date.parse(iso);
    if (Number.isNaN(ms)) return "";
    const diffSec = Math.max(0, Math.floor((Date.now() - ms) / 1000));
    if (diffSec < 60) return tr("Just now");
    const diffMin = Math.floor(diffSec / 60);
    if (diffMin < 60) return tr("{diffMin}m ago", { diffMin });
    const diffHr = Math.floor(diffMin / 60);
    if (diffHr < 24) return tr("{diffHr}h ago", { diffHr });
    const diffDays = Math.floor(diffHr / 24);
    if (diffDays === 1) return tr("Yesterday");
    if (diffDays < 30) return tr("{diffDays} days ago", { diffDays });
    const diffMonths = Math.floor(diffDays / 30);
    return tr("{diffMonths}mo ago", { diffMonths });
  }

  const recentItems = $derived.by((): RecentItem[] => {
    const seen = new Set<string>();
    const out: RecentItem[] = [];
    for (const h of store.history as HistoryDto[]) {
      const key = h.connection_id || `${h.protocol}:${h.host}:${h.port}`;
      if (seen.has(key)) continue;
      seen.add(key);
      const conn = h.connection_id ? (connById.get(h.connection_id) ?? null) : null;
      const isLocal = h.protocol.toLowerCase() === "local";
      const rawProto = (conn?.protocol ?? h.protocol).toLowerCase();
      const protoLabel = rawProto === "zerotrust" ? "CUSTOM" : rawProto.toUpperCase();
      const hostLabel = (conn?.host ?? h.host ?? "").trim();
      const subtitle = isLocal
        ? tr("Local shell")
        : hostLabel
          ? `${hostLabel} · ${protoLabel}`
          : protoLabel;
      out.push({
        key,
        name: conn?.name || h.connection_name || hostLabel || protoLabel,
        subtitle,
        timeLabel: formatRelativeTime(h.started_at),
        conn,
        isLocal,
      });
      if (out.length >= 6) break;
    }
    return out;
  });

  const favoriteConnections = $derived(
    store.connections.filter((c) => c.is_pinned),
  );

  const favoriteWorkspaces = $derived(
    store.workspaces.filter((w) => w.favorite),
  );

  function layoutSubtitle(layout: WorkspaceLayout, count: number): string {
    const label =
      layout === "dual_horizontal"
        ? tr("Dual Horizontal Split")
        : layout === "triple_horizontal"
          ? tr("Triple Horizontal Split")
          : layout === "grid_2x2"
            ? tr("2x2 Grid Layout")
            : layout === "custom"
              ? tr("Custom Layout")
              : tr("Split Stack Layout");
    return trn(count, "{label} · {n} pane", "{label} · {n} panes", { label });
  }

  function openRecent(item: RecentItem): void {
    if (item.conn) {
      void store.openConnection(item.conn);
    } else if (item.isLocal) {
      void store.openLocalShell();
    } else {
      store.quickConnectOpen = true;
    }
  }
</script>

<section class="welcome">
  <div class="welcome-inner">
    <h2 class="page-heading">{tr("Welcome")}</h2>

    <div class="hero-card">
      <div class="hero-glow-left"></div>
      <div class="hero-glow-right"></div>

      <div class="hero-content">
        <svg class="nook-logo" viewBox="0 0 100 100" width="84" height="84" aria-hidden="true">
          <path
            d="M22 76V46C22 30.536 34.536 18 50 18C65.464 18 78 30.536 78 46V76"
            fill="none"
            stroke="#ff5200"
            stroke-width="16"
            stroke-linecap="round"
          />
          <circle cx="50" cy="54" r="9" fill="#ff5200" />
        </svg>

        <div class="hero-copy">
          <h1>Nook</h1>
          <p>{tr("Every server, right where it belongs.")}</p>
        </div>
      </div>
    </div>

    <div class="actions-row">
      <button
        type="button"
        class="action-btn primary"
        onclick={() => store.openNewConnectionModal()}
      >
        <svg viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.8">
          <path d="M8 3.2v9.6M3.2 8h9.6" stroke-linecap="round" />
        </svg>
        <span>{tr("New Connection")}</span>
      </button>

      <button type="button" class="action-btn" onclick={() => (store.quickConnectOpen = true)}>
        <svg viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linejoin="round">
          <path d="M8.8 2 4 8.8h4L7.2 14 12 7.2H8L8.8 2Z" />
        </svg>
        <span>{tr("Quick Connect")}</span>
      </button>

      <button type="button" class="action-btn" onclick={() => void store.openLocalShell()}>
        <svg viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round">
          <path d="M3.5 5 6.8 8 3.5 11M8.2 11h4.3" />
        </svg>
        <span>{tr("Local Shell")}</span>
      </button>

      <button
        type="button"
        class="action-btn"
        onclick={() => (store.importModalOpen = true)}
      >
        <svg viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round">
          <path d="M8 2.8v7.2M5.2 7.6 8 10.4l2.8-2.8M3 12.6h10" />
        </svg>
        <span>{tr("Import")}</span>
      </button>
    </div>

    <div class="cards-grid">
      <div class="info-card">
        <div class="card-header">
          <h3>{tr("Recent Connections")}</h3>
          <p>{tr("Quickly reconnect to recently accessed hosts")}</p>
        </div>

        {#if recentItems.length === 0}
          <div class="empty-card">
            {tr("No recent connections yet. Double-click any host in Connections to get started.")}
          </div>
        {:else}
          <div class="card-list">
            {#each recentItems as item, idx (item.key)}
              <button
                type="button"
                class="item-row"
                onclick={() => openRecent(item)}
              >
                <span class="item-ico" aria-hidden="true">
                  {#if item.conn}
                    <ConnectionIcon conn={item.conn} />
                  {:else}
                    <svg viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.45" stroke-linecap="round" stroke-linejoin="round">
                      <path d="M3.5 5 6.8 8 3.5 11M8.2 11h4.3" />
                    </svg>
                  {/if}
                </span>
                <span class="item-meta">
                  <strong>{item.name}</strong>
                  <span>{item.subtitle}</span>
                </span>
                <span class="item-time">
                  {#if idx === 0}
                    <svg class="reconn-ico" viewBox="0 0 16 16" width="12" height="12" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                      <path d="M13 8a5 5 0 1 1-1.3-3.4L13 6" />
                      <path d="M13 2.8V6H9.8" />
                    </svg>
                  {/if}
                  <span>{item.timeLabel}</span>
                </span>
              </button>
            {/each}
          </div>
        {/if}
      </div>

      <div class="info-card">
        <div class="card-header">
          <h3>{tr("Favorites")}</h3>
          <p>{tr("Starred connections and workspaces")}</p>
        </div>

        {#if favoriteConnections.length === 0 && favoriteWorkspaces.length === 0}
          <div class="empty-card">
            {tr("No favorites yet. Right-click a connection or workspace and add it to Favorites to pin it here.")}
          </div>
        {:else}
          {#if favoriteConnections.length > 0}
            <div class="fav-subhead">{tr("Connections")}</div>
            <div class="card-list">
              {#each favoriteConnections as conn (conn.id)}
                <button
                  type="button"
                  class="item-row"
                  onclick={() => void store.openConnection(conn)}
                >
                  <span class="fav-star" aria-hidden="true">★</span>
                  <span class="item-meta">
                    <strong>{conn.name}</strong>
                    <span>
                      {conn.host.trim()
                        ? `${conn.host.trim()} · ${conn.protocol === "zerotrust" ? "CUSTOM" : conn.protocol.toUpperCase()}`
                        : conn.protocol === "zerotrust"
                          ? "CUSTOM"
                          : conn.protocol.toUpperCase()}
                    </span>
                  </span>
                </button>
              {/each}
            </div>
          {/if}

          {#if favoriteWorkspaces.length > 0}
            <div class={["fav-subhead", favoriteConnections.length > 0 && "spaced"]}>{tr("Workspaces")}</div>
            <div class="card-list">
              {#each favoriteWorkspaces as ws (ws.id)}
                <button
                  type="button"
                  class="item-row"
                  onclick={() => void store.openWorkspace(ws)}
                >
                  <span class="fav-star" aria-hidden="true">★</span>
                  <span class="item-meta">
                    <strong>{ws.name}</strong>
                    <span>{layoutSubtitle(ws.layout, ws.connectionIds.length)}</span>
                  </span>
                </button>
              {/each}
            </div>
          {/if}
        {/if}
      </div>
    </div>
  </div>
</section>

<style>
  .welcome {
    flex: 1;
    overflow-y: auto;
    padding: 20px 28px 36px;
    background: var(--bg-app);
  }

  .welcome-inner {
    max-width: 820px;
    margin: 0 auto;
    display: flex;
    flex-direction: column;
    gap: 20px;
  }

  .page-heading {
    margin: 0 0 4px;
    font-size: 16px;
    font-weight: 600;
    color: var(--text-primary);
    letter-spacing: -0.01em;
  }

  .hero-card {
    position: relative;
    overflow: hidden;
    border-radius: 12px;
    border: 1px solid var(--border-subtle);
    background: linear-gradient(125deg, #1b1716 0%, #17171a 48%, #1d1614 100%);
    min-height: 158px;
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 28px 36px;
  }

  .hero-glow-left {
    position: absolute;
    left: -40px;
    top: -40px;
    width: 320px;
    height: 220px;
    background: radial-gradient(circle, rgba(255, 82, 0, 0.22) 0%, rgba(255, 82, 0, 0) 70%);
    pointer-events: none;
  }

  .hero-glow-right {
    position: absolute;
    right: -30px;
    bottom: -60px;
    width: 340px;
    height: 220px;
    background: radial-gradient(circle, rgba(255, 92, 24, 0.26) 0%, rgba(255, 92, 24, 0) 72%);
    pointer-events: none;
  }

  .hero-content {
    position: relative;
    z-index: 1;
    display: flex;
    align-items: center;
    gap: 24px;
  }

  .nook-logo {
    flex-shrink: 0;
    filter: drop-shadow(0 6px 18px rgba(255, 82, 0, 0.28));
  }

  .hero-copy h1 {
    margin: 0;
    font-size: 32px;
    font-weight: 700;
    letter-spacing: -0.03em;
    color: #ffffff;
    line-height: 1.1;
  }

  .hero-copy p {
    margin: 6px 0 0;
    font-size: 14.5px;
    color: #a0a0aa;
  }

  :global(:root[data-theme="light"]) .hero-card {
    background: linear-gradient(125deg, #fff3ec 0%, #ffffff 48%, #fff0e8 100%);
  }

  :global(:root[data-theme="light"]) .hero-copy h1 {
    color: var(--text-primary);
  }

  :global(:root[data-theme="light"]) .hero-copy p {
    color: var(--text-secondary);
  }

  .actions-row {
    display: flex;
    align-items: center;
    justify-content: center;
    flex-wrap: wrap;
    gap: 10px;
  }

  .action-btn {
    height: 36px;
    padding: 0 16px;
    border-radius: 8px;
    background: var(--bg-surface);
    border: 1px solid var(--border-strong);
    color: var(--text-primary);
    font-size: 13px;
    font-weight: 500;
    display: inline-flex;
    align-items: center;
    gap: 8px;
    cursor: pointer;
    transition: background-color 0.12s ease, border-color 0.12s ease, transform 0.08s ease;
  }

  .action-btn:hover {
    background: var(--bg-elevated);
    border-color: #3f3f4a;
  }

  .action-btn:active {
    transform: translateY(0.5px);
  }

  .action-btn.primary {
    background: var(--accent-blue);
    border-color: var(--accent-blue);
    color: #ffffff;
  }

  .action-btn.primary:hover {
    background: var(--accent-blue-hover);
    border-color: var(--accent-blue-hover);
  }

  .cards-grid {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 16px;
    align-items: start;
  }

  @media (max-width: 720px) {
    .cards-grid {
      grid-template-columns: 1fr;
    }
  }

  .info-card {
    background: var(--bg-card);
    border: 1px solid var(--border-subtle);
    border-radius: 12px;
    padding: 18px 20px 14px;
  }

  .card-header h3 {
    margin: 0;
    font-size: 14.5px;
    font-weight: 600;
    color: var(--text-primary);
  }

  .card-header p {
    margin: 3px 0 12px;
    font-size: 12px;
    color: var(--text-muted);
  }

  .fav-subhead {
    font-size: 10.5px;
    font-weight: 700;
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--text-muted);
    margin: 4px 0 6px;
  }

  .fav-subhead.spaced {
    margin-top: 14px;
    padding-top: 10px;
    border-top: 1px solid color-mix(in srgb, var(--text-primary) 5%, transparent);
  }

  .card-list {
    display: flex;
    flex-direction: column;
  }

  .item-row {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 11px;
    padding: 9px 8px;
    margin: 0 -8px;
    width: calc(100% + 16px);
    border-radius: 8px;
    border: none;
    border-top: 1px solid color-mix(in srgb, var(--text-primary) 5%, transparent);
    background: transparent;
    color: var(--text-primary);
    text-align: left;
    cursor: pointer;
    transition: background-color 110ms ease;
  }

  .item-row:first-child {
    border-top: none;
  }

  .item-row:hover {
    background: color-mix(in srgb, var(--text-primary) 4.5%, transparent);
  }

  .item-ico {
    width: 20px;
    height: 20px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: var(--text-secondary);
    flex-shrink: 0;
  }

  .fav-star {
    width: 20px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: #f5b942;
    font-size: 14px;
    flex-shrink: 0;
  }

  .item-meta {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .item-meta strong {
    font-size: 13px;
    font-weight: 500;
    color: var(--text-primary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .item-meta span {
    font-size: 11.5px;
    color: var(--text-muted);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .item-time {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-size: 11.5px;
    color: var(--text-muted);
    white-space: nowrap;
    flex-shrink: 0;
  }

  .reconn-ico {
    color: var(--text-secondary);
  }

  .empty-card {
    padding: 18px 6px 10px;
    font-size: 12.5px;
    line-height: 1.5;
    color: var(--text-muted);
  }
</style>
