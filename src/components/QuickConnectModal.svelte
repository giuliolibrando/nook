<script lang="ts">
  import { NOT_ON_WINDOWS } from "../lib/protocols";
  import { tr } from "../lib/i18n.svelte";
  import { isDesktopProtocol } from "../lib/protocol";
  import { isQuickHost, quickTarget } from "../lib/quickTarget";
  import { store } from "../lib/stores.svelte";
  import { typedAddress } from "../lib/typedAddress";
  import { focusFirstField, modalFocus } from "../lib/modalFocus";

  const QUICK_PROTOCOLS = [
    { id: "ssh", label: "SSH", port: 22, get note() { return tr("SSH default"); } },
    { id: "rdp", label: "RDP", port: 3389, get note() { return tr("RDP default"); } },
    { id: "vnc", label: "VNC", port: 5900, get note() { return tr("VNC default"); } },
    { id: "spice", label: "SPICE", port: 5900, get note() { return tr("SPICE default"); } },
    { id: "telnet", label: "Telnet", port: 23, get note() { return tr("Telnet default"); } },
    { id: "mosh", label: "MOSH", port: 22, get note() { return tr("MOSH default"); } },
  ] as const;

  type QuickProtocolId = (typeof QUICK_PROTOCOLS)[number]["id"];

  let protocol = $state<QuickProtocolId>("ssh");
  let host = $state("");
  let port = $state(22);
  let username = $state("");
  let password = $state("");
  let showPassword = $state(false);
  let busy = $state(false);
  let hostEl = $state<HTMLInputElement | null>(null);

  const hostError = $derived(Boolean(host.trim()) && !isQuickHost(host));
  const currentProto = $derived(
    QUICK_PROTOCOLS.find((p) => p.id === protocol) ?? QUICK_PROTOCOLS[0],
  );

  $effect(() => {
    if (store.quickConnectOpen) {
      host = "";
      username = "";
      password = "";
      showPassword = false;
      busy = false;
      focusFirstField(() => hostEl);
    }
  });

  function onProtocolChange(next: string): void {
    const prevDefault = currentProto.port;
    const match = QUICK_PROTOCOLS.find((p) => p.id === next);
    if (!match) return;
    protocol = match.id;
    if (port === prevDefault) {
      port = match.port;
    }
  }

  /** An address that says more than the host goes into the fields it is about. */
  function spreadAddress(): void {
    const typed = typedAddress(host);
    if (!typed) return;
    if (typed.protocol) onProtocolChange(typed.protocol);
    host = typed.host;
    if (typed.port) port = typed.port;
    if (typed.user) username = typed.user;
  }

  function buildTargetString(): string {
    let rawHost = host.trim();
    let user = username.trim();
    const effectivePort = Number(port) || currentProto.port;

    // Smartly support pasting `user@host:port` into Host field.
    const atIdx = rawHost.lastIndexOf("@");
    if (atIdx > 0 && !user) {
      user = rawHost.slice(0, atIdx);
      rawHost = rawHost.slice(atIdx + 1);
    }

    return quickTarget(rawHost, effectivePort, user);
  }

  async function submit(e: Event): Promise<void> {
    e.preventDefault();
    if (!host.trim() || hostError || busy) return;
    busy = true;
    const target = buildTargetString();
    const secret = password || null;
    try {
      if (isDesktopProtocol(protocol)) {
        store.openQuickDesktop(protocol, target, secret);
      } else {
        await store.openQuickConnect(target, protocol, secret);
      }
    } finally {
      password = "";
      busy = false;
    }
  }

  function close(): void {
    password = "";
    store.quickConnectOpen = false;
  }

  function handleKeydown(e: KeyboardEvent): void {
    if (!store.quickConnectOpen || !store.escapesForm(e)) return;
    e.preventDefault();
    close();
  }
</script>

<svelte:window onkeydown={handleKeydown} />

{#if store.quickConnectOpen}
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div
    {@attach modalFocus}
    class="qc-backdrop"
    onclick={(e) => {
      if (e.target === e.currentTarget) close();
    }}
  >
    <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
    <form class="qc-modal" onsubmit={submit}>
      <header class="qc-header">
        <div>
          <h2>{tr("Quick Connect")}</h2>
          <p>{tr("Temporary session · Not saved to connections list")}</p>
        </div>
        <button type="button" class="qc-x" aria-label={tr("Close Quick Connect")} onclick={close}>
          ×
        </button>
      </header>

      <div class="qc-body">
        <!-- Row 1: Protocol -->
        <div class="qc-row">
          <label class="qc-label" for="qc-proto">{tr("Protocol")}</label>
          <div class="qc-ctrl">
            <select
              id="qc-proto"
              class="proto-select"
              value={protocol}
              onchange={(e) => onProtocolChange(e.currentTarget.value)}
            >
              {#each QUICK_PROTOCOLS.filter((p) => store.platform !== "windows" || !NOT_ON_WINDOWS.includes(p.id)) as p (p.id)}
                <option value={p.id}>{p.label}</option>
              {/each}
            </select>
          </div>
        </div>

        <!-- Row 2: Host -->
        <div class="qc-row">
          <label class="qc-label" for="qc-host">{tr("Host")}</label>
          <div class="qc-ctrl">
            <div class="inp-wrap">
              <svg class="inp-ico" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35">
                <rect x="2.2" y="3" width="11.6" height="4.2" rx="1" />
                <rect x="2.2" y="8.8" width="11.6" height="4.2" rx="1" />
                <circle cx="4.8" cy="5.1" r="0.6" fill="currentColor" stroke="none" />
                <circle cx="4.8" cy="10.9" r="0.6" fill="currentColor" stroke="none" />
              </svg>
              <input
                id="qc-host"
                bind:this={hostEl}
                type="text"
                placeholder={tr("hostname or IP address (e.g., 192.168.1.50)")}
                bind:value={host}
                onchange={spreadAddress}
                onpaste={() => setTimeout(spreadAddress)}
                aria-invalid={hostError ? "true" : undefined}
                required
              />
            </div>
            {#if hostError}
              <span class="host-error" role="alert">{tr("The host is not valid, or its port is not from 1 to 65535.")}</span>
            {/if}
          </div>
        </div>

        <!-- Row 3: Port -->
        <div class="qc-row">
          <label class="qc-label" for="qc-port">{tr("Port")}</label>
          <div class="qc-ctrl port-ctrl">
            <input
              id="qc-port"
              class="port-input"
              type="number"
              min="1"
              max="65535"
              bind:value={port}
            />
            <span class="port-note">{currentProto.note}</span>
          </div>
        </div>

        <!-- Row 4: Username -->
        <div class="qc-row">
          <label class="qc-label" for="qc-user">{tr("Username")}</label>
          <div class="qc-ctrl">
            <div class="inp-wrap">
              <svg class="inp-ico" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35">
                <circle cx="8" cy="5.4" r="2.4" />
                <path d="M3.2 13.2a4.8 4.8 0 0 1 9.6 0" stroke-linecap="round" />
              </svg>
              <input
                id="qc-user"
                type="text"
                placeholder={tr("Username (e.g., root)")}
                bind:value={username}
              />
            </div>
          </div>
        </div>

        <!-- Row 5: Password / Passphrase -->
        <div class="qc-row">
          <label class="qc-label" for="qc-pass">{tr("Password / Passphrase")}</label>
          <div class="qc-ctrl">
            <div class="inp-wrap has-trail">
              <svg class="inp-ico" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35">
                <circle cx="5.8" cy="6.2" r="2.4" />
                <path d="m7.6 8 5.6 5.6M11 11.4l1.5-1.5" stroke-linecap="round" />
              </svg>
              <input
                id="qc-pass"
                type={showPassword ? "text" : "password"}
                placeholder={tr("Password or private key passphrase")}
                bind:value={password}
              />
              <button
                type="button"
                class="eye-btn"
                title={showPassword ? tr("Hide password") : tr("Show password")}
                aria-label={showPassword ? tr("Hide password") : tr("Show password")}
                onclick={() => (showPassword = !showPassword)}
              >
                <svg viewBox="0 0 16 16" width="15" height="15" fill="none" stroke="currentColor" stroke-width="1.35">
                  <path d="M1.8 8s2.3-4.1 6.2-4.1S14.2 8 14.2 8s-2.3 4.1-6.2 4.1S1.8 8 1.8 8Z" />
                  <circle cx="8" cy="8" r="1.6" />
                  {#if showPassword}
                    <path d="M2.5 2.5 13.5 13.5" stroke-linecap="round" />
                  {/if}
                </svg>
              </button>
            </div>
          </div>
        </div>
      </div>

      <footer class="qc-footer">
        <span class="temp-warn">
          <svg viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.5">
            <path d="M8 2.4 14 13H2L8 2.4Z" stroke-linejoin="round" />
            <path d="M8 6.4v2.8M8 11.2h.01" stroke-linecap="round" />
          </svg>
          {tr("Temporary session — will not be saved")}
        </span>

        <div class="qc-actions">
          <button type="button" class="btn-cancel" onclick={close}>{tr("Cancel")}</button>
          <button type="submit" class="btn-connect" disabled={busy || !host.trim() || hostError}>
            {busy ? tr("Connecting…") : tr("Connect")}
          </button>
        </div>
      </footer>
    </form>
  </div>
{/if}

<style>
  .qc-backdrop {
    position: fixed;
    inset: 0;
    z-index: 115;
    background: rgba(0, 0, 0, 0.62);
    backdrop-filter: blur(4px);
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 20px;
  }

  .qc-modal {
    width: 100%;
    max-width: 580px;
    border-radius: 13px;
    background: var(--bg-sidebar);
    border: 1px solid var(--border-strong);
    box-shadow:
      0 26px 70px rgba(0, 0, 0, 0.72),
      0 2px 10px rgba(0, 0, 0, 0.4);
    display: flex;
    flex-direction: column;
    overflow: hidden;
  }

  .qc-header {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 12px;
    padding: 18px 22px 15px;
    border-bottom: 1px solid var(--border-subtle);
  }

  .qc-header h2 {
    margin: 0;
    font-size: 17px;
    font-weight: 600;
    letter-spacing: -0.015em;
    color: var(--text-primary);
  }

  .qc-header p {
    margin: 3px 0 0;
    font-size: 12.5px;
    color: var(--text-muted);
  }

  .qc-x {
    width: 26px;
    height: 26px;
    border-radius: 6px;
    color: var(--text-muted);
    font-size: 18px;
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .qc-x:hover {
    background: var(--bg-hover);
    color: var(--text-primary);
  }

  .qc-body {
    padding: 18px 22px 20px;
    display: flex;
    flex-direction: column;
    gap: 14px;
  }

  .host-error {
    display: block;
    margin-top: 5px;
    font-size: 11.5px;
    color: var(--status-red);
  }

  .qc-row {
    display: grid;
    grid-template-columns: 165px minmax(0, 1fr);
    align-items: center;
    gap: 14px;
  }

  .qc-label {
    font-size: 13px;
    font-weight: 500;
    color: var(--text-primary);
  }

  .qc-ctrl {
    min-width: 0;
    display: flex;
    align-items: center;
  }

  .proto-select {
    height: 36px;
    min-width: 82px;
    padding: 0 12px;
    border-radius: 8px;
    background: var(--bg-surface);
    border: 1px solid var(--border-strong);
    color: var(--text-primary);
    font-size: 13.5px;
    font-weight: 500;
    outline: none;
    cursor: pointer;
  }

  .proto-select:focus {
    border-color: var(--accent-blue);
  }

  .inp-wrap {
    position: relative;
    width: 100%;
    display: flex;
    align-items: center;
  }

  .inp-ico {
    position: absolute;
    left: 11px;
    width: 14px;
    height: 14px;
    color: var(--text-muted);
    pointer-events: none;
  }

  .inp-wrap input {
    width: 100%;
    height: 36px;
    padding: 0 12px 0 34px;
    border-radius: 8px;
    background: var(--bg-surface);
    border: 1px solid var(--border-strong);
    color: var(--text-primary);
    font-size: 13px;
    outline: none;
    transition: border-color 120ms ease;
  }

  .inp-wrap.has-trail input {
    padding-right: 38px;
  }

  .inp-wrap input::placeholder {
    color: var(--text-muted);
  }

  .inp-wrap input:focus {
    border-color: var(--accent-blue);
  }

  .eye-btn {
    position: absolute;
    right: 6px;
    width: 26px;
    height: 26px;
    border-radius: 6px;
    display: flex;
    align-items: center;
    justify-content: center;
    color: var(--text-muted);
  }

  .eye-btn:hover {
    color: var(--text-primary);
    background: var(--bg-hover);
  }

  .port-ctrl {
    gap: 12px;
  }

  .port-input {
    width: 88px;
    height: 36px;
    padding: 0 12px;
    border-radius: 8px;
    background: var(--bg-surface);
    border: 1px solid var(--border-strong);
    color: var(--text-primary);
    font-size: 13.5px;
    font-variant-numeric: tabular-nums;
    outline: none;
    transition: border-color 120ms ease;
  }

  .port-input:focus {
    border-color: var(--accent-blue);
  }

  .port-input::-webkit-inner-spin-button,
  .port-input::-webkit-outer-spin-button {
    -webkit-appearance: none;
    margin: 0;
  }

  .port-note {
    font-size: 12.5px;
    color: var(--text-muted);
    white-space: nowrap;
  }

  .qc-footer {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 14px 22px;
    border-top: 1px solid var(--border-subtle);
    background: var(--bg-chrome);
  }

  .temp-warn {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    color: var(--status-amber);
    font-size: 12.5px;
    font-weight: 500;
  }

  .qc-actions {
    display: flex;
    align-items: center;
    gap: 10px;
  }

  .btn-cancel {
    height: 34px;
    padding: 0 16px;
    border-radius: 8px;
    background: var(--bg-surface);
    border: 1px solid var(--border-strong);
    color: var(--text-primary);
    font-size: 13px;
    font-weight: 500;
  }

  .btn-cancel:hover {
    background: var(--bg-elevated);
  }

  .btn-connect {
    height: 34px;
    padding: 0 18px;
    border-radius: 8px;
    background: var(--accent-blue);
    color: #ffffff;
    font-size: 13px;
    font-weight: 500;
    display: inline-flex;
    align-items: center;
    justify-content: center;
  }

  .btn-connect:hover:not(:disabled) {
    background: var(--accent-blue-hover);
  }

  .btn-connect:disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }
</style>
