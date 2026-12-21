<script lang="ts">
  import { store } from "../lib/stores.svelte";

  const features = [
    { icon: "terminal", label: "Embedded SSH, RDP, VNC, SPICE" },
    { icon: "shield", label: "Secure credential storage" },
    { icon: "pulse", label: "Remote host monitoring" },
    { icon: "cloud", label: "Cloud Sync across devices" },
    { icon: "spark", label: "Expect automation & tasks" },
    { icon: "folder", label: "Groups, tags, and templates" },
    { icon: "tunnel", label: "Zero Trust tunnels" },
    { icon: "code", label: "Command snippets & clusters" },
  ] as const;

  const isMac = $derived(store.platform === "macos");

  const shortcuts = $derived([
    { label: "New connection", keys: isMac ? "^N" : "Ctrl+N" },
    { label: "Quick Connect", keys: isMac ? "⌥^Q" : "Ctrl+Shift+Q" },
    { label: "Command Palette", keys: isMac ? "^P" : "Ctrl+P" },
    { label: "Local Shell", keys: isMac ? "⌥^T" : "Ctrl+Shift+T" },
    { label: "Search", keys: isMac ? "^F" : "Ctrl+F" },
    { label: "Split Down", keys: isMac ? "⇧^H" : "Ctrl+Shift+H" },
    { label: "Split Right", keys: isMac ? "⇧^S" : "Ctrl+Shift+S" },
    { label: "Disable shortcuts", keys: isMac ? "⇧⌥^" : "Ctrl+Alt+Shift" },
  ]);
</script>

<section class="welcome">
  <div class="welcome-inner">
    <h2 class="page-heading">Welcome</h2>

    <div class="hero-card">
      <div class="hero-glow-left"></div>
      <div class="hero-glow-right"></div>

      <div class="hero-content">
        <!-- Nook bold orange arch + center dot logo -->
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
          <p>Every server, right where it belongs.</p>
        </div>
      </div>
    </div>

    <div class="actions-row">
      <button
        class="action-btn primary"
        onclick={() => store.openNewConnectionModal()}
      >
        <svg viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.8">
          <path d="M8 3.2v9.6M3.2 8h9.6" stroke-linecap="round" />
        </svg>
        <span>New Connection</span>
      </button>

      <button class="action-btn" onclick={() => (store.quickConnectOpen = true)}>
        <svg viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linejoin="round">
          <path d="M8.8 2 4 8.8h4L7.2 14 12 7.2H8L8.8 2Z" />
        </svg>
        <span>Quick Connect</span>
      </button>

      <button class="action-btn" onclick={() => void store.openLocalShell()}>
        <svg viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round">
          <path d="M3.5 5 6.8 8 3.5 11M8.2 11h4.3" />
        </svg>
        <span>Local Shell</span>
      </button>

      <button
        class="action-btn"
        onclick={() => (store.importModalOpen = true)}
      >
        <svg viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round">
          <path d="M8 2.8v7.2M5.2 7.6 8 10.4l2.8-2.8M3 12.6h10" />
        </svg>
        <span>Import</span>
      </button>
    </div>

    <div class="cards-grid">
      <div class="info-card">
        <div class="card-header">
          <h3>Features</h3>
          <p>Core capabilities &amp; tools</p>
        </div>

        <ul class="list">
          {#each features as item (item.label)}
            <li class="list-row">
              <span class="feat-icon">
                {#if item.icon === "terminal"}
                  <svg viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round">
                    <rect x="2" y="3" width="12" height="10" rx="1.6" />
                    <path d="M4.8 6.5 6.8 8l-2 1.5M8.2 9.5h2.6" />
                  </svg>
                {:else if item.icon === "shield"}
                  <svg viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linejoin="round">
                    <path d="M8 2.2 13 4v3.8c0 3-2.1 5-5 6-2.9-1-5-3-5-6V4l5-1.8Z" />
                  </svg>
                {:else if item.icon === "pulse"}
                  <svg viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round">
                    <path d="M2 8.5h2.6l1.7-4 2.6 7 1.7-3H14" />
                  </svg>
                {:else if item.icon === "cloud"}
                  <svg viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linejoin="round">
                    <path d="M4.5 12h7a2.5 2.5 0 0 0 .3-4.98A3.8 3.8 0 0 0 4.6 6a2.8 2.8 0 0 0-.1 6Z" />
                  </svg>
                {:else if item.icon === "spark"}
                  <svg viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round">
                    <rect x="2.5" y="2.5" width="11" height="11" rx="2" />
                    <path d="M5.5 8h5M8 5.5v5" />
                  </svg>
                {:else if item.icon === "folder"}
                  <svg viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linejoin="round">
                    <path d="M2 4.5A1.2 1.2 0 0 1 3.2 3.3h3l1.4 1.4h5.2A1.2 1.2 0 0 1 14 5.9v5.9a1.2 1.2 0 0 1-1.2 1.2H3.2A1.2 1.2 0 0 1 2 11.8V4.5Z" />
                  </svg>
                {:else if item.icon === "tunnel"}
                  <svg viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round">
                    <path d="M3 11.5a5 5 0 0 1 10 0M5.5 11.5a2.5 2.5 0 0 1 5 0" />
                    <circle cx="8" cy="11.5" r="0.8" fill="currentColor" stroke="none" />
                  </svg>
                {:else}
                  <svg viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round">
                    <path d="M5.5 5 2.5 8l3 3M10.5 5l3 3-3 3M9 3.5 7 12.5" />
                  </svg>
                {/if}
              </span>
              <span>{item.label}</span>
            </li>
          {/each}
        </ul>
      </div>

      <div class="info-card">
        <div class="card-header">
          <h3>Keyboard Shortcuts</h3>
          <p>Productivity keybindings</p>
        </div>

        <ul class="list">
          {#each shortcuts as sc (sc.label)}
            <li class="list-row shortcut-row">
              <span>{sc.label}</span>
              <kbd>{sc.keys}</kbd>
            </li>
          {/each}
        </ul>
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
    padding: 18px 20px 10px;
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

  .list {
    list-style: none;
    margin: 0;
    padding: 0;
  }

  .list-row {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 10px 2px;
    border-top: 1px solid rgba(255, 255, 255, 0.05);
    color: var(--text-secondary);
    font-size: 13px;
  }

  .list-row:first-child {
    border-top: none;
  }

  .feat-icon {
    color: var(--text-muted);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }

  .shortcut-row {
    justify-content: space-between;
  }

  kbd {
    font-family: var(--font-mono);
    font-size: 11.5px;
    color: var(--text-secondary);
    letter-spacing: 0.04em;
  }
</style>
