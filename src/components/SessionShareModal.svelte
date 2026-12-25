<script lang="ts">
  import { shareAddresses } from "../lib/api";
  import { dialogs } from "../lib/dialogs.svelte";
  import { tr, trBackend } from "../lib/i18n.svelte";
  import { sessionShares } from "../lib/sessionShares.svelte";
  import { store } from "../lib/stores.svelte";
  import type { ShareAddress } from "../lib/types";
  import { modalFocus } from "../lib/modalFocus";
  import ToggleSwitch from "./settings/ToggleSwitch.svelte";

  const tab = $derived(sessionShares.dialogTabId ? store.findTab(sessionShares.dialogTabId) : undefined);
  const share = $derived(tab && sessionShares.of(tab));

  let addresses = $state<ShareAddress[]>([]);
  let address = $state("");
  let encrypted = $state(true);
  let withHistory = $state(false);
  let starting = $state(false);
  let error = $state<string | null>(null);

  const isOpen = $derived(Boolean(tab));

  $effect(() => {
    if (!isOpen) return;
    encrypted = true;
    withHistory = false;
    error = null;
    void shareAddresses().then((found) => {
      addresses = found;
      address = found[0]?.address ?? "";
    });
  });

  const close = (): void => {
    sessionShares.dialogTabId = null;
  };

  async function start(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    if (!tab || starting) return;
    starting = true;
    error = null;
    try {
      await sessionShares.start(tab, { address, encrypted, withHistory });
    } catch (err) {
      error = trBackend(err instanceof Error ? err.message : String(err));
    } finally {
      starting = false;
    }
  }
</script>

<svelte:window
  onkeydown={(e) => {
    if (tab && e.key === "Escape" && !dialogs.current) close();
  }}
/>

{#if tab}
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="backdrop" {@attach modalFocus} onclick={(e) => e.target === e.currentTarget && close()}>
    <div class="dialog" role="dialog" aria-modal="true" aria-label={tr("Share with a Person")}>
      <header>
        <h3>{tr("Share with a Person — {title}", { title: tab.title })}</h3>
        <button type="button" class="x-btn" aria-label={tr("Close")} onclick={close}>×</button>
      </header>
      {#if share}
        <div class="body">
          <p class="muted">{tr("Send this link to those who should watch. Each has to wait until you let them in.")}</p>
          <div class="link">
            <input type="text" readonly value={share.url} aria-label={tr("Link")} onfocus={(e) => e.currentTarget.select()} />
            <button type="button" class="btn primary" onclick={() => void store.copyText(tr("link"), share.url)}>{tr("Copy")}</button>
          </div>
          {#if share.fingerprint}
            <p class="muted">{tr("Their browser warns about the certificate, because Nook made it for this link. It is the right one if its SHA-256 fingerprint is:")}</p>
            <code>{share.fingerprint}</code>
          {:else}
            <p class="warning">{tr("This link is not encrypted: others on the same network could read the session, and also type into it once a viewer can.")}</p>
          {/if}
          <h4>{tr("Viewers")}</h4>
          {#each share.viewers.filter((v) => v.allowed) as viewer (viewer.id)}
            <div class="viewer">
              <strong>{viewer.name || tr("Somebody")}</strong>
              <span class="muted">{viewer.address}</span>
              <span class="can-type">
                {tr("Can type")}
                <ToggleSwitch
                  bind:checked={
                    // What Nook allows, not what was clicked.
                    () => viewer.can_type,
                    (on) => void sessionShares.setAccess(share, viewer, on ? "type" : "watch")
                  }
                  ariaLabel={tr("{name} can type", { name: viewer.name || tr("Somebody") })}
                />
              </span>
              <button type="button" class="btn" onclick={() => void sessionShares.setAccess(share, viewer, "none")}>{tr("Remove")}</button>
            </div>
          {:else}
            <p class="muted">{tr("Nobody is watching.")}</p>
          {/each}
          {#if share.viewers.some((v) => v.can_type)}
            <p class="warning">{tr("What they type runs as if you had typed it.")}</p>
          {/if}
          <footer>
            <button type="button" class="btn danger" onclick={() => void sessionShares.stop(share)}>{tr("Stop Sharing")}</button>
            <button type="button" class="btn primary" onclick={close}>{tr("Done")}</button>
          </footer>
        </div>
      {:else}
        <form class="body" onsubmit={start}>
          <p class="muted">{tr("They see this terminal live in their browser, and can type into it only if you let them. The link works until you stop or the session ends.")}</p>
          <label class="row">
            <span>{tr("Network address")}</span>
            <select bind:value={address}>
              {#each addresses as a (a.address)}
                <option value={a.address}>{a.address}{a.interface ? ` (${a.interface})` : ""}</option>
              {/each}
            </select>
          </label>
          <div class="row">
            <span>
              {tr("Encrypt the connection")}
              <small class="muted">{tr("Turn it off only on a network that is safe already, such as a VPN.")}</small>
            </span>
            <ToggleSwitch bind:checked={encrypted} ariaLabel={tr("Encrypt the connection")} />
          </div>
          <div class="row">
            <span>
              {tr("Show earlier output too")}
              <small class="muted">{tr("Otherwise they see the screen as it is now and what comes next.")}</small>
            </span>
            <ToggleSwitch bind:checked={withHistory} ariaLabel={tr("Show earlier output too")} />
          </div>
          {#if error}<p class="error" role="alert">{error}</p>{/if}
          <footer>
            <button type="button" class="btn" onclick={close}>{tr("Cancel")}</button>
            <button type="submit" class="btn primary" disabled={starting || !address || tab.status !== "connected"}>{tr("Create Link")}</button>
          </footer>
        </form>
      {/if}
    </div>
  </div>
{/if}

{#if sessionShares.requests.length > 0}
  <div class="requests">
    {#each sessionShares.requests as { share: asked, viewer, title } (`${asked.session_id} ${viewer.id}`)}
      <div class="request" role="alertdialog" aria-label={tr("Request to watch")}>
        <strong>{tr("{name} ({address}) asks to watch \"{title}\"", { name: viewer.name || tr("Somebody"), address: viewer.address, title })}</strong>
        <span class="muted">{tr("The name is what they typed. The address is where they connect from.")}</span>
        <div class="buttons">
          <button type="button" class="btn" onclick={() => void sessionShares.setAccess(asked, viewer, "none")}>{tr("Refuse")}</button>
          <button type="button" class="btn primary" onclick={() => void sessionShares.setAccess(asked, viewer, "watch")}>{tr("Let In")}</button>
        </div>
      </div>
    {/each}
  </div>
{/if}

<style>
  .backdrop {
    position: fixed;
    inset: 0;
    z-index: 115;
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 20px;
    background: rgba(0, 0, 0, 0.58);
  }

  .dialog,
  .request {
    font-size: 12.5px;
    color: var(--text-primary);
    background: var(--bg-surface);
    border: 1px solid var(--border-strong);
    border-radius: 12px;
    box-shadow: 0 24px 60px rgba(0, 0, 0, 0.55);
  }

  .dialog {
    width: min(500px, 100%);
    max-height: 100%;
    display: flex;
    flex-direction: column;
  }

  header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 14px 16px;
    border-bottom: 1px solid var(--border-subtle);
  }

  h3,
  h4,
  p {
    margin: 0;
  }

  h3 {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: 14.5px;
    font-weight: 600;
  }

  h4 {
    margin-top: 4px;
    font-size: 12.5px;
    font-weight: 600;
  }

  .x-btn {
    width: 24px;
    height: 24px;
    flex-shrink: 0;
    font-size: 16px;
    color: var(--text-muted);
    border-radius: 6px;
  }

  .x-btn:hover {
    background: var(--bg-hover);
  }

  .body {
    display: flex;
    flex-direction: column;
    gap: 12px;
    padding: 16px;
    overflow-y: auto;
  }

  .muted {
    color: var(--text-secondary);
    line-height: 1.45;
  }

  .row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
  }

  small {
    display: block;
    margin-top: 2px;
    font-size: 11.5px;
  }

  select,
  input {
    height: 32px;
    min-width: 0;
    padding: 0 10px;
    font-size: 12.5px;
    color: var(--text-primary);
    background: var(--bg-app);
    border: 1px solid var(--border-strong);
    border-radius: 7px;
  }

  .link {
    display: flex;
    gap: 8px;
  }

  .link input {
    flex: 1;
    font-family: var(--font-mono);
    font-size: 11.5px;
  }

  code {
    padding: 8px 10px;
    font-family: var(--font-mono);
    font-size: 11px;
    line-height: 1.5;
    word-break: break-all;
    background: var(--bg-app);
    border-radius: 7px;
    user-select: text;
  }

  .viewer {
    display: flex;
    align-items: center;
    gap: 10px;
  }

  .viewer strong {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .can-type {
    margin-left: auto;
    display: flex;
    align-items: center;
    gap: 8px;
    white-space: nowrap;
  }

  footer,
  .buttons {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
    margin-top: 4px;
  }

  .btn {
    height: 30px;
    padding: 0 13px;
    font-size: 12.5px;
    white-space: nowrap;
    color: var(--text-primary);
    background: var(--bg-elevated);
    border: 1px solid var(--border-subtle);
    border-radius: 7px;
  }

  .btn:disabled {
    opacity: 0.5;
  }

  .btn.primary {
    color: #fff;
    background: var(--accent-blue);
    border-color: transparent;
  }

  .btn.danger,
  .error {
    color: var(--status-red);
  }

  .btn.danger {
    margin-right: auto;
  }

  .warning {
    color: var(--status-amber);
    line-height: 1.45;
  }

  /* Above every dialog: somebody is waiting. */
  .requests {
    position: fixed;
    top: 52px;
    right: 16px;
    z-index: 200;
    display: flex;
    flex-direction: column;
    gap: 10px;
    max-height: calc(100vh - 68px);
    overflow-y: auto;
  }

  .request {
    width: min(340px, calc(100vw - 32px));
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 14px 16px;
  }

  .request strong {
    overflow-wrap: anywhere;
  }
</style>
