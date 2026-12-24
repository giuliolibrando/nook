<script lang="ts">
  import { onMount } from "svelte";
  import { tr, trBackend } from "../lib/i18n.svelte";
  import {
    browseStep,
    browseTo,
    getServerBrowserState,
    logIn,
    onServerBrowserState,
    recentAddresses,
    rememberAddress,
    setBarHeight,
    trustCertificate,
    type ServerBrowserState,
    type ServerBrowserStep,
  } from "../lib/serverBrowser";
  import { store } from "../lib/stores.svelte";

  let page = $state<ServerBrowserState | null>(null);
  let typed = $state("");
  let editing = $state(false);
  let error = $state<string | null>(null);
  let dismissed = $state<string | null>(null);
  let user = $state("");
  let password = $state("");
  let bar = $state<HTMLElement | null>(null);
  let addressInput = $state<HTMLInputElement | null>(null);
  let recent = $state<string[]>([]);

  const cert = $derived(page?.certificate ?? null);
  const loginKey = $derived(page?.login ? `login ${page.login.host}` : null);
  const downloadKey = $derived(
    page?.download ? `${page.download.name} ${page.download.done} ${page.download.failed}` : null,
  );

  function show(next: ServerBrowserState): void {
    const arrived = page?.loading === true && !next.loading && !next.failure && !next.certificate;
    if (page && page.url !== next.url) error = null;
    // Asked again after a wrong password.
    if (next.login?.refused && !page?.login) dismissed = null;
    page = next;
    if (!editing) typed = next.url;
    if (arrived && next.url) {
      rememberAddress(next.connection_id, next.url);
      recent = recentAddresses(next.connection_id);
    }
  }

  async function run(action: Promise<void>): Promise<void> {
    error = null;
    try {
      await action;
    } catch (err) {
      error = trBackend(err instanceof Error ? err.message : String(err));
    }
  }

  function step(name: ServerBrowserStep): void {
    void run(browseStep(name));
  }

  function go(event: SubmitEvent): void {
    event.preventDefault();
    editing = false;
    addressInput?.blur();
    void run(browseTo(typed));
  }

  function submitLogin(event: SubmitEvent): void {
    event.preventDefault();
    if (!page?.login) return;
    const secret = password;
    password = "";
    void run(logIn(page.login.host, user, secret));
  }

  onMount(() => {
    let gone = false;
    let unlisten: (() => void) | null = null;
    void store.loadSettings();
    void (async () => {
      const stop = await onServerBrowserState(show);
      if (gone) return stop();
      unlisten = stop;
      const first = await getServerBrowserState();
      recent = recentAddresses(first.connection_id);
      show(first);
      addressInput?.focus();
    })().catch((err) => (error = trBackend(err instanceof Error ? err.message : String(err))));
    // The page starts where the bar ends.
    const sizes = new ResizeObserver(() => {
      if (bar) void setBarHeight(Math.ceil(bar.offsetHeight)).catch(() => undefined);
    });
    if (bar) sizes.observe(bar);
    return () => {
      gone = true;
      unlisten?.();
      sizes.disconnect();
    };
  });
</script>

<svelte:window onfocus={() => void store.loadSettings()} />

<div class="browser-bar" bind:this={bar}>
  <form class="row" onsubmit={go}>
    <button type="button" class="nav" aria-label={tr("Back")} title={tr("Back")} disabled={!page?.can_go_back} onclick={() => step("back")}>
      <i class="fa-solid fa-arrow-left"></i>
    </button>
    <button type="button" class="nav" aria-label={tr("Forward")} title={tr("Forward")} disabled={!page?.can_go_forward} onclick={() => step("forward")}>
      <i class="fa-solid fa-arrow-right"></i>
    </button>
    {#if page?.loading}
      <button type="button" class="nav" aria-label={tr("Stop")} title={tr("Stop")} onclick={() => step("stop")}>
        <i class="fa-solid fa-xmark"></i>
      </button>
    {:else}
      <button type="button" class="nav" aria-label={tr("Reload")} title={tr("Reload")} disabled={!page?.url} onclick={() => step("reload")}>
        <i class="fa-solid fa-rotate-right"></i>
      </button>
    {/if}
    <input
      class="address"
      bind:this={addressInput}
      bind:value={typed}
      aria-label={tr("Address")}
      placeholder={tr("Address as the server sees it, such as localhost:3000")}
      list="recent-addresses"
      autocapitalize="off"
      autocomplete="off"
      autocorrect="off"
      spellcheck="false"
      onfocus={(e) => {
        editing = true;
        e.currentTarget.select();
      }}
      onblur={() => (editing = false)}
      onkeydown={(e) => {
        if (e.key === "Escape") typed = page?.url ?? "";
      }}
    />
    <datalist id="recent-addresses">
      {#each recent as address (address)}
        <option value={address}></option>
      {/each}
    </datalist>
  </form>

  {#if page?.tunnel_closed}
    <p class="notice bad" role="alert">
      {tr("The connection to the server is closed. Reconnect its tab in the main window, then reload.")}
    </p>
  {:else if error}
    <p class="notice bad" role="alert">{error}</p>
  {:else if cert}
    <div class={["notice", cert.previous ? "bad" : "warn"]} role="alert">
      <div class="text">
        <strong>
          {cert.previous
            ? tr("The certificate of {host} has changed", { host: cert.host })
            : tr("The certificate of {host} is not trusted", { host: cert.host })}
        </strong>
        <span>
          {cert.previous
            ? tr("Someone may be pretending to be this site. Go on only if you know why it changed.")
            : tr("This is normal for devices that sign their own. Go on only if you know this site.")}
        </span>
        <code>SHA-256 {cert.fingerprint}</code>
        {#if cert.previous}
          <code>{tr("Before:")} {cert.previous}</code>
        {/if}
      </div>
      <button type="button" class="action" onclick={() => void run(trustCertificate(cert.host, cert.fingerprint))}>
        {tr("Trust This Certificate")}
      </button>
    </div>
  {:else if page?.login && dismissed !== loginKey}
    <form class="notice" onsubmit={submitLogin}>
      <span class="text">
        {page.login.refused
          ? tr("{host} did not accept this login", { host: page.login.host })
          : tr("{host} asks for a login", { host: page.login.host })}
      </span>
      <input bind:value={user} aria-label={tr("Username")} placeholder={tr("Username")} autocapitalize="off" autocorrect="off" spellcheck="false" />
      <input bind:value={password} type="password" aria-label={tr("Password")} placeholder={tr("Password")} />
      <button type="submit" class="action" disabled={!user}>{tr("Log In")}</button>
      <button type="button" class="nav" aria-label={tr("Close")} onclick={() => (dismissed = loginKey)}>
        <i class="fa-solid fa-xmark"></i>
      </button>
    </form>
  {:else if page?.failure}
    <p class="notice bad" role="alert">
      {page.failure.kind === "timeout"
        ? tr("{host} did not answer in time", { host: page.failure.host })
        : page.failure.kind === "certificate"
          ? tr("The certificate of {host} is not valid", { host: page.failure.host })
          : page.failure.kind === "port"
            ? tr("Web pages cannot use this port: {host}", { host: page.failure.host })
          : tr("The server cannot reach {host}", { host: page.failure.host })}
    </p>
  {:else if page?.download && dismissed !== downloadKey}
    <div class="notice" role="status">
      <span class="text">
        {page.download.failed
          ? tr("\"{name}\" was not downloaded", { name: page.download.name })
          : page.download.done
            ? tr("\"{name}\" is in {folder}", { name: page.download.name, folder: page.download.folder })
            : tr("Downloading \"{name}\"…", { name: page.download.name })}
      </span>
      <button type="button" class="nav" aria-label={tr("Close")} onclick={() => (dismissed = downloadKey)}>
        <i class="fa-solid fa-xmark"></i>
      </button>
    </div>
  {/if}
</div>

<style>
  .browser-bar {
    background: var(--bg-chrome);
    color: var(--text-primary);
    font-family: var(--font-sans);
    font-size: 13px;
    border-bottom: 1px solid var(--border-subtle);
  }
  .row {
    display: flex;
    align-items: center;
    gap: 4px;
    height: 43px;
    padding: 0 10px;
  }
  .nav {
    display: grid;
    place-items: center;
    width: 28px;
    height: 28px;
    flex: none;
    border: 0;
    border-radius: 6px;
    background: transparent;
    color: var(--text-secondary);
  }
  .nav:hover:not(:disabled) {
    background: var(--bg-hover);
    color: var(--text-primary);
  }
  .nav:disabled {
    opacity: 0.35;
  }
  input {
    height: 28px;
    min-width: 0;
    padding: 0 10px;
    border: 1px solid var(--border-strong);
    border-radius: 7px;
    background: var(--bg-surface);
    color: var(--text-primary);
    font: inherit;
  }
  input:focus {
    outline: none;
    border-color: var(--accent-blue);
  }
  .address {
    flex: 1;
    margin-left: 4px;
  }
  .notice {
    display: flex;
    align-items: center;
    gap: 10px;
    margin: 0;
    padding: 8px 14px;
    border-top: 1px solid var(--border-subtle);
    background: var(--bg-elevated);
  }
  .notice.warn {
    border-left: 3px solid var(--status-amber);
  }
  .notice.bad {
    border-left: 3px solid var(--status-red);
  }
  .text {
    display: flex;
    flex: 1;
    flex-direction: column;
    gap: 3px;
    min-width: 0;
  }
  code {
    color: var(--text-secondary);
    font-family: var(--font-mono);
    font-size: 11px;
    overflow-wrap: anywhere;
    user-select: text;
  }
  .action {
    flex: none;
    height: 28px;
    padding: 0 12px;
    border: 0;
    border-radius: 7px;
    background: var(--accent-blue);
    color: #fff;
    font: inherit;
  }
  .action:hover:not(:disabled) {
    background: var(--accent-blue-hover);
  }
  .action:disabled {
    opacity: 0.5;
  }
</style>
