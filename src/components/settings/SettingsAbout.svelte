<script lang="ts">
  import { store } from "../../lib/stores.svelte";
  import ToggleSwitch from "./ToggleSwitch.svelte";

  interface Props {
    appVersion: string;
  }

  let { appVersion }: Props = $props();

  const RELEASE_NOTES: string[] = [
    "New About & Updates section in Settings with startup update checks, release notes, and credits",
    "Sticky '+' button, auto-scroll, and All Tabs dropdown switcher when many tabs are open",
    "Exposed Shortcuts editor in Settings and disabled Start Agent when SSH Agent is already running",
    "Prevented accidental modal closes on backdrop click, added input autofocus and modal a11y inert",
    "Snippet variable prompting (${name} / ${name:-default}) before sending commands to terminals",
    "VNC automatic resolution fit on connect, clearer RDP/VNC placeholders, and UI copy polish",
  ];

  const channelLabel = $derived(store.releaseChannel === "beta" ? "Beta" : "Stable");

  const formattedLastChecked = $derived.by(() => {
    const ts = store.lastUpdateCheckAt;
    if (!ts) return null;
    const d = new Date(ts);
    const now = new Date();
    const sameDay =
      d.getFullYear() === now.getFullYear() &&
      d.getMonth() === now.getMonth() &&
      d.getDate() === now.getDate();
    const hh = String(d.getHours()).padStart(2, "0");
    const mm = String(d.getMinutes()).padStart(2, "0");
    if (sameDay) return `Today at ${hh}:${mm}`;
    return `${d.toLocaleDateString()} at ${hh}:${mm}`;
  });

  const changelogUrl = $derived(
    appVersion && appVersion !== "…"
      ? `https://github.com/giuliolibrando/nook/releases/tag/v${appVersion}`
      : "https://github.com/giuliolibrando/nook/releases",
  );
</script>

<div class="sec-head">
  <div>
    <h3>About &amp; Updates</h3>
    <p class="sec-sub">Check for updates, view release details, and project credits</p>
  </div>
</div>

<!-- App Update Card -->
<div class="s-card">
  <div class="s-card-title">App Update</div>

  <div class="about-block">
    <div class="app-identity-row">
      <div class="app-brand">
        <div class="app-logo-box" aria-hidden="true">
          <svg viewBox="0 0 32 32" width="24" height="24" fill="none">
            <path
              d="M7 24V14.5C7 9.8 10.8 6 15.5 6H16.5C21.2 6 25 9.8 25 14.5V24"
              stroke="#ff5200"
              stroke-width="4.2"
              stroke-linecap="round"
            />
            <circle cx="16" cy="21" r="2.6" fill="#ff5200" />
          </svg>
        </div>
        <div class="app-meta">
          <strong>Nook</strong>
          <span>Version {appVersion} ({channelLabel})</span>
        </div>
      </div>

      <button
        type="button"
        class="s-btn-subtle"
        disabled={store.checkingUpdate}
        onclick={() => void store.checkForUpdates(false)}
      >
        {store.checkingUpdate ? "Checking…" : "Check for Updates"}
      </button>
    </div>

    {#if store.updateCheck?.update_available}
      <div class="status-banner update">
        <span class="status-ico" aria-hidden="true">
          <svg viewBox="0 0 16 16" width="16" height="16" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round">
            <circle cx="8" cy="8" r="6.2" />
            <path d="M8 5v6M5.5 7.5 8 5l2.5 2.5" />
          </svg>
        </span>
        <div class="status-copy">
          <strong>Update available: v{store.updateCheck.latest_version}</strong>
          {#if formattedLastChecked}
            <span>Last checked: {formattedLastChecked}</span>
          {/if}
        </div>
        <button
          type="button"
          class="s-btn-primary"
          onclick={() =>
            store.updateCheck && void store.openReleaseUrl(store.updateCheck.release_url)}
        >
          Download Release
        </button>
      </div>
    {:else if store.updateCheck}
      <div class="status-banner ok">
        <span class="status-ico" aria-hidden="true">
          <svg viewBox="0 0 16 16" width="16" height="16" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round">
            <circle cx="8" cy="8" r="6.2" />
            <path d="m5.4 8.2 1.8 1.8 3.5-3.8" />
          </svg>
        </span>
        <div class="status-copy">
          <strong>Nook is up to date</strong>
          {#if formattedLastChecked}
            <span>Last checked: {formattedLastChecked}</span>
          {/if}
        </div>
      </div>
    {:else if store.updateCheckError}
      <div class="status-banner err">
        <span class="status-ico" aria-hidden="true">
          <svg viewBox="0 0 16 16" width="16" height="16" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round">
            <circle cx="8" cy="8" r="6.2" />
            <path d="M8 5v3.5M8 11h.01" />
          </svg>
        </span>
        <div class="status-copy">
          <strong>Could not check for updates</strong>
          <span>{store.updateCheckError}</span>
        </div>
      </div>
    {:else}
      <div class="status-banner idle">
        <span class="status-ico" aria-hidden="true">
          <svg viewBox="0 0 16 16" width="16" height="16" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round">
            <circle cx="8" cy="8" r="6.2" />
            <path d="M8 7.2v3.3M8 5.2h.01" />
          </svg>
        </span>
        <div class="status-copy">
          <strong>Ready to check for updates</strong>
          <span>Click "Check for Updates" to check GitHub Releases for a newer version</span>
        </div>
      </div>
    {/if}

    <div class="update-pref-row">
      <span class="pref-label">Check for updates on startup</span>
      <ToggleSwitch
        checked={store.checkUpdatesOnStartup}
        ariaLabel="Check for updates on startup"
        onchange={(val) => store.setCheckUpdatesOnStartup(val)}
      />
    </div>

    <div class="channel-row">
      <label class="pref-label" for="about-release-channel">Release Channel:</label>
      <select
        id="about-release-channel"
        class="s-select channel-select"
        value={store.releaseChannel}
        onchange={(e) =>
          store.setReleaseChannel(
            (e.currentTarget as HTMLSelectElement).value === "beta" ? "beta" : "stable",
          )}
      >
        <option value="stable">Stable</option>
        <option value="beta">Beta</option>
      </select>
    </div>
  </div>
</div>

<!-- Release Notes Card -->
<div class="s-card">
  <div class="s-card-title">Release Notes (v{appVersion})</div>
  <div class="about-block">
    <div class="notes-heading">What's New in This Version</div>
    <ul class="notes-list">
      {#each RELEASE_NOTES as item (item)}
        <li>{item}</li>
      {/each}
    </ul>
    <div>
      <button
        type="button"
        class="link-pill"
        onclick={() => void store.openReleaseUrl(changelogUrl)}
      >
        <svg viewBox="0 0 16 16" width="13" height="13" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
          <path d="M6.5 3.5H3.8A1.3 1.3 0 0 0 2.5 4.8v7.4a1.3 1.3 0 0 0 1.3 1.3h7.4a1.3 1.3 0 0 0 1.3-1.3V9.5" />
          <path d="M9.2 2.5h4.3v4.3M13.5 2.5 7.5 8.5" />
        </svg>
        <span>View Full Changelog on GitHub</span>
      </button>
    </div>
  </div>
</div>

<!-- Credits Card -->
<div class="s-card">
  <div class="s-card-title">Credits</div>
  <div class="about-block credits-block">
    <p class="credit-line">
      <span class="credit-key">Development:</span>
      <strong>Giulio Librando</strong>
    </p>
    <p class="credit-line">
      <span class="credit-key">Open Source Acknowledgements:</span>
      <strong>RustConn, Svelte, Tauri 2</strong>
    </p>
    <div class="credits-links">
      <button
        type="button"
        class="link-pill"
        onclick={() => void store.openReleaseUrl("https://github.com/giuliolibrando/nook")}
      >
        <svg viewBox="0 0 16 16" width="13" height="13" fill="currentColor" aria-hidden="true">
          <path
            d="M8 1.5a6.5 6.5 0 0 0-2.05 12.67c.32.06.44-.14.44-.31v-1.1c-1.8.39-2.18-.77-2.18-.77-.3-.75-.72-.95-.72-.95-.59-.4.04-.39.04-.39.65.05 1 .67 1 .67.58 1 1.52.71 1.9.54.06-.42.23-.71.41-.87-1.44-.16-2.95-.72-2.95-3.2 0-.71.25-1.29.67-1.74-.07-.17-.29-.83.06-1.72 0 0 .55-.18 1.79.66a6.2 6.2 0 0 1 3.26 0c1.24-.84 1.79-.66 1.79-.66.35.9.13 1.55.06 1.72.42.45.67 1.03.67 1.74 0 2.49-1.52 3.04-2.96 3.2.23.2.44.6.44 1.21v1.79c0 .17.12.37.45.31A6.5 6.5 0 0 0 8 1.5Z"
          />
        </svg>
        <span>GitHub Repository</span>
      </button>

      <button
        type="button"
        class="link-pill"
        onclick={() => void store.openReleaseUrl("https://github.com/giuliolibrando/nook#readme")}
      >
        <svg viewBox="0 0 16 16" width="13" height="13" fill="none" stroke="currentColor" stroke-width="1.35" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
          <rect x="3" y="2" width="10" height="12" rx="1.5" />
          <path d="M5.5 5.5h5M5.5 8h5M5.5 10.5h3.2" />
        </svg>
        <span>Documentation</span>
      </button>

      <button
        type="button"
        class="link-pill"
        onclick={() =>
          void store.openReleaseUrl("https://github.com/giuliolibrando/nook/blob/main/LICENSE")}
      >
        <svg viewBox="0 0 16 16" width="13" height="13" fill="none" stroke="currentColor" stroke-width="1.35" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
          <path d="M8 2.5v11M4.5 13.5h7M3 5.5h10" />
          <path d="m3 5.5-1.5 3.2h3L3 5.5ZM13 5.5l-1.5 3.2h3L13 5.5Z" />
        </svg>
        <span>License (GPL 3.0)</span>
      </button>
    </div>
  </div>
</div>

<style>
  .about-block {
    padding: 12px 16px 16px;
    display: flex;
    flex-direction: column;
    gap: 14px;
  }

  .app-identity-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 14px;
  }

  .app-brand {
    display: flex;
    align-items: center;
    gap: 12px;
  }

  .app-logo-box {
    width: 40px;
    height: 40px;
    border-radius: 10px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-subtle);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }

  .app-meta {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .app-meta strong {
    font-size: 14px;
    font-weight: 600;
    color: var(--text-primary);
  }

  .app-meta span {
    font-size: 12px;
    color: var(--text-muted);
  }

  .status-banner {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 11px 14px;
    border-radius: 8px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-app);
  }

  .status-banner.ok {
    background: color-mix(in srgb, var(--status-green) 11%, var(--bg-app));
    border-color: color-mix(in srgb, var(--status-green) 38%, transparent);
  }

  .status-banner.ok .status-ico {
    color: var(--status-green);
  }

  .status-banner.update {
    background: color-mix(in srgb, var(--accent-blue) 12%, var(--bg-app));
    border-color: color-mix(in srgb, var(--accent-blue) 42%, transparent);
  }

  .status-banner.update .status-ico {
    color: var(--accent-blue);
  }

  .status-banner.err {
    background: color-mix(in srgb, var(--status-red) 11%, var(--bg-app));
    border-color: color-mix(in srgb, var(--status-red) 38%, transparent);
  }

  .status-banner.err .status-ico {
    color: var(--status-red);
  }

  .status-banner.idle .status-ico {
    color: var(--text-muted);
  }

  .status-ico {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }

  .status-copy {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .status-copy strong {
    font-size: 13px;
    font-weight: 600;
    color: var(--text-primary);
  }

  .status-copy span {
    font-size: 11.5px;
    color: var(--text-muted);
  }

  .update-pref-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding-top: 2px;
  }

  .channel-row {
    display: flex;
    align-items: center;
    gap: 10px;
  }

  .pref-label {
    font-size: 13px;
    color: var(--text-secondary);
  }

  .channel-select {
    min-width: 110px !important;
    width: auto !important;
  }

  .notes-heading {
    font-size: 13px;
    font-weight: 600;
    color: var(--text-primary);
  }

  .notes-list {
    margin: 0;
    padding-left: 18px;
    display: flex;
    flex-direction: column;
    gap: 6px;
    font-size: 12.5px;
    color: var(--text-secondary);
    line-height: 1.45;
  }

  .credits-block {
    gap: 10px;
  }

  .credit-line {
    margin: 0;
    font-size: 12.5px;
    color: var(--text-secondary);
  }

  .credit-key {
    color: var(--text-muted);
    margin-right: 4px;
  }

  .credit-line strong {
    color: var(--text-primary);
    font-weight: 500;
  }

  .credits-links {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    padding-top: 4px;
  }

  .link-pill {
    height: 30px;
    padding: 0 11px;
    border-radius: 7px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-strong);
    color: var(--text-primary);
    font-size: 12px;
    font-weight: 500;
    display: inline-flex;
    align-items: center;
    gap: 7px;
    transition: background-color 120ms ease, border-color 120ms ease;
  }

  .link-pill:hover {
    background: var(--bg-active-row);
    border-color: var(--accent-blue);
  }
</style>
