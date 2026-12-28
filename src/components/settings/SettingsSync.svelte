<script lang="ts">
  import { onMount } from "svelte";
  import { pickDirectory } from "../../lib/api";
  import { whenText } from "../../lib/automaticCommands";
  import { visibleText } from "../../lib/visibleText";
  import { cloudSync, type FolderPreview } from "../../lib/cloudSync.svelte";
  import { dialogs } from "../../lib/dialogs.svelte";
  import { formatLocale, tr, trBackend, trn } from "../../lib/i18n.svelte";
  import { store } from "../../lib/stores.svelte";
  import ToggleSwitch from "./ToggleSwitch.svelte";

  let preview = $state<FolderPreview | null>(null);
  let deviceName = $state("");
  let withSettings = $state(true);
  let automatic = $state(true);
  let askingPassphrase = $state(false);
  let passphrase = $state("");
  let repeated = $state("");
  let remember = $state(false);

  const status = $derived(cloudSync.status);
  const busy = $derived(cloudSync.busy);
  const joining = $derived((preview?.devices.length ?? 0) > 0);

  onMount(() => {
    void cloudSync.load().then(
      () => (deviceName = cloudSync.status?.device_name ?? ""),
      showError,
    );
  });

  function showError(err: unknown): void {
    store.showToast(err instanceof Error ? err.message : String(err), "error");
  }

  /** `at` is in microseconds since 1970. */
  function time(at: number): string {
    return new Date(at / 1000).toLocaleString(formatLocale(), { dateStyle: "medium", timeStyle: "short" });
  }

  function names(list: string[]): string {
    const shown = list.slice(0, 8).map((n) => (n === "*preferences*" ? tr("Preferences") : n)).join(", ");
    return list.length > 8 ? tr("{names} and {count} more", { names: shown, count: list.length - 8 }) : shown;
  }

  async function chooseFolder(): Promise<void> {
    try {
      const picked = await pickDirectory(tr("Choose the folder to sync through"));
      if (picked) preview = await cloudSync.look(picked);
    } catch (err) {
      showError(err);
    }
  }

  async function start(): Promise<void> {
    if (!preview) return;
    if (await cloudSync.start(preview.folder, deviceName, withSettings, automatic)) preview = null;
  }

  async function stop(): Promise<void> {
    const confirmed = await dialogs.confirm({
      title: tr("Turn off sync on this computer?"),
      message: tr("Everything stays on this computer and on the others; later changes are no longer exchanged. The file of this computer is removed from the shared folder."),
      confirmLabel: tr("Turn Off"),
    });
    if (confirmed) await cloudSync.stop(true);
  }

  async function confirmDeletions(count: number): Promise<void> {
    const confirmed = await dialogs.confirm({
      title: tr("Delete them on every computer?"),
      message: trn(count, "{n} item is missing here and will be deleted on the others too.", "{n} items are missing here and will be deleted on the others too."),
      confirmLabel: tr("Delete Everywhere"),
      danger: true,
    });
    if (confirmed) await cloudSync.sync("confirm");
  }

  async function trustCommands(trust: boolean): Promise<void> {
    if (trust) {
      const confirmed = await dialogs.confirm({
        title: tr("Allow every command that arrives?"),
        message: tr("Whoever can write to the shared folder could then run programs on this computer when you connect. Do this only if nobody else has access to it."),
        confirmLabel: tr("Allow All"),
        danger: true,
      });
      if (!confirmed) {
        await cloudSync.load().catch(showError);
        return;
      }
    }
    await cloudSync.configure({ trust_commands: trust });
  }

  async function passwordsOn(): Promise<void> {
    if (!status?.passwords_shared && passphrase !== repeated) {
      store.showToast(tr("The two passphrases are different"), "error");
      return;
    }
    if (await cloudSync.passwordsOn(passphrase, remember)) closePassphrase();
  }

  function closePassphrase(): void {
    askingPassphrase = false;
    passphrase = "";
    repeated = "";
  }

  async function passwordsOff(): Promise<void> {
    const confirmed = await dialogs.confirm({
      title: tr("Stop syncing passwords on this computer?"),
      message: tr("The passwords stay in the encrypted vault of this computer. The other computers keep theirs."),
      confirmLabel: tr("Turn Off"),
    });
    if (confirmed) await cloudSync.passwordsOff();
  }
</script>

<div class="sec-head">
  <div>
    <h3>{tr("Sync")}</h3>
    <p class="sec-sub">{tr("The same connections and preferences on all your computers")}</p>
  </div>
</div>

{#if status && !status.enabled}
  <div class="s-card">
    <div class="s-card-title">{tr("Sync Between Computers")} <span class="status-pill">{tr("Sync is off")}</span></div>
    <p class="s-card-desc">{tr("Nothing is sent or received until you choose a folder and turn sync on. From then on Nook syncs by itself, or only when you ask. You can also sync passwords, and turn sync off at any time.")}</p>
    <p class="s-card-desc">
      {tr("Nook uses a folder that your computers share already, such as one in iCloud Drive, Dropbox, Nextcloud, Syncthing, or on a network drive. There is no account to create. Do this once on each computer, with the same folder.")}
    </p>

    <div class="s-row">
      <div class="s-meta">
        <strong>{tr("Shared folder")}</strong>
        {#if !preview}
          <span>{tr("Nook makes a folder named \"Nook Sync\" in it")}</span>
        {:else}
          <span class="mono-path">{preview.folder}</span>
          {#if preview.unreadable > 0}
            <span class="warn">{tr("Some of its files are not downloaded yet, or need a newer Nook. Wait for the cloud program to finish, or update Nook.")}</span>
          {:else if joining}
            <span>
              {trn(preview.connections, "{n} connection, from: {devices}", "{n} connections, from: {devices}", { devices: preview.devices.join(", ") })}
            </span>
          {:else}
            <span>{tr("This is the first computer: the others will get what is here")}</span>
          {/if}
        {/if}
      </div>
      <button type="button" class="s-btn-subtle" disabled={busy} onclick={() => void chooseFolder()}>
        {tr("Choose Folder…")}
      </button>
    </div>

    {#if preview}
      <div class="s-row">
        <div class="s-meta">
          <strong>{tr("Computer name")}</strong>
          <span>{tr("How the other computers show this one")}</span>
        </div>
        <input type="text" class="s-input" aria-label={tr("Computer name")} maxlength="60" bind:value={deviceName} />
      </div>
      <div class="s-row">
        <div class="s-meta">
          <strong>{tr("Preferences")}</strong>
          <span>{tr("Also theme, terminal behavior, shortcuts, highlight rules, and monitoring. Those already in the folder win.")}</span>
        </div>
        <ToggleSwitch bind:checked={withSettings} ariaLabel={tr("Preferences")} />
      </div>
      <div class="s-row">
        <div class="s-meta">
          <strong>{tr("Sync automatically")}</strong>
          <span>{tr("While Nook is open, changes are sent and received within seconds. When this is off, only with Sync Now.")}</span>
        </div>
        <ToggleSwitch bind:checked={automatic} ariaLabel={tr("Sync automatically")} />
      </div>
      <div class="s-row">
        <div class="s-meta">
          <span>
            {joining
              ? tr("What is on this computer is kept and added to the rest. A backup is made first.")
              : tr("Saved passwords are not sent. You can turn that on afterwards.")}
          </span>
        </div>
        <button
          type="button"
          class="s-btn-primary"
          disabled={busy || preview.unreadable > 0}
          onclick={() => void start()}
        >
          {joining ? tr("Join") : tr("Turn On Sync")}
        </button>
      </div>
    {/if}
  </div>
{:else if status}
  <div class="s-card">
    <div class="s-card-title">
      {tr("Sync Between Computers")}
      <span class="status-pill ready">{status.automatic ? tr("Sync is on") : tr("Sync is on, by hand")}</span>
    </div>

    <div class="s-row">
      <div class="s-meta">
        <strong>{tr("Last sync")}</strong>
        <span>
          {status.last_sync ? time(status.last_sync) : tr("Not yet since Nook started")}
        </span>
        {#if status.problem}
          <span class="error" role="alert">{trBackend(status.problem)}</span>
        {/if}
        {#each status.notes as note}
          <span class="warn">{trBackend(note)}</span>
        {/each}
      </div>
      <button type="button" class="s-btn-primary" disabled={busy} onclick={() => void cloudSync.sync()}>
        {busy ? tr("Syncing…") : tr("Sync Now")}
      </button>
    </div>

    {#if status.deletions > 0}
      <div class="s-row">
        <div class="s-meta">
          <span class="warn" role="alert">
            {trn(status.deletions, "{n} item that was here has disappeared. Sync has stopped until you say what to do.", "{n} items that were here have disappeared. Sync has stopped until you say what to do.")}
          </span>
        </div>
        <div class="btns">
          <button type="button" class="s-btn-subtle" disabled={busy} onclick={() => void confirmDeletions(status.deletions)}>
            {tr("Delete Everywhere…")}
          </button>
          <button type="button" class="s-btn-primary" disabled={busy} onclick={() => void cloudSync.sync("bring_back")}>
            {tr("Bring Them Back")}
          </button>
        </div>
      </div>
    {/if}

    {#if status.last_change}
      <div class="s-row">
        <div class="s-meta">
          <span>{tr("Last changes from other computers: {time}", { time: time(status.last_change.at) })}</span>
          {#if status.last_change.changes.added.length > 0}<span>{tr("Added: {names}", { names: names(status.last_change.changes.added) })}</span>{/if}
          {#if status.last_change.changes.updated.length > 0}<span>{tr("Changed: {names}", { names: names(status.last_change.changes.updated) })}</span>{/if}
          {#if status.last_change.changes.deleted.length > 0}<span>{tr("Deleted: {names}", { names: names(status.last_change.changes.deleted) })}</span>{/if}
          <span>{tr("To go back, restore this file under Backup & Restore:")} <span class="mono-path">{status.last_change.backup}</span></span>
        </div>
      </div>
    {/if}

    <div class="s-row">
      <div class="s-meta">
        <strong>{tr("Shared folder")}</strong>
        <span class="mono-path">{status.folder}</span>
        {#each status.devices as device}
          <span>
            {device.this
              ? tr("{name} (this computer)", { name: device.name })
              : tr("{name}, last change {time}", { name: device.name, time: time(device.written_at) })}
          </span>
        {/each}
      </div>
    </div>

    <div class="s-row">
      <div class="s-meta">
        <strong>{tr("Computer name")}</strong>
        <span>{tr("How the other computers show this one")}</span>
      </div>
      <input
        type="text"
        class="s-input"
        aria-label={tr("Computer name")}
        maxlength="60"
        value={status.device_name}
        disabled={busy}
        onchange={(e) => void cloudSync.configure({ device_name: e.currentTarget.value })}
      />
    </div>

    <div class="s-row">
      <div class="s-meta">
        <strong>{tr("Preferences")}</strong>
        <span>{tr("Theme, terminal behavior, shortcuts, highlight rules, and monitoring")}</span>
      </div>
      <ToggleSwitch
        checked={status.with_settings}
        disabled={busy}
        ariaLabel={tr("Preferences")}
        onchange={(on) => void cloudSync.configure({ with_settings: on })}
      />
    </div>

    <div class="s-row">
      <div class="s-meta">
        <strong>{tr("Sync automatically")}</strong>
        <span>{tr("While Nook is open, changes are sent and received within seconds. When this is off, only with Sync Now.")}</span>
      </div>
      <ToggleSwitch
        checked={status.automatic}
        disabled={busy}
        ariaLabel={tr("Sync automatically")}
        onchange={(on) => void cloudSync.configure({ automatic: on })}
      />
    </div>

    {#each status.missing_vaults as vault (vault.id)}
      <div class="s-row">
        <div class="s-meta">
          <span class="warn">
            {trn(vault.connections, "{n} connection uses the vault \"{name}\" ({backend}), which is not on this computer", "{n} connections use the vault \"{name}\" ({backend}), which is not on this computer", { name: vault.name, backend: vault.backend_label })}
          </span>
          {#if vault.place}
            <span>{tr("Check that you know this address or file before you unlock it:")} <span class="mono-path">{vault.place}</span></span>
          {/if}
        </div>
        <button type="button" class="s-btn-subtle" disabled={busy} onclick={() => void cloudSync.addVault(vault.id)}>
          {tr("Add Vault")}
        </button>
      </div>
    {/each}

    {#if status.missing_keys.length > 0}
      <div class="s-row">
        <div class="s-meta">
          <span class="warn">{tr("SSH keys that connections use and this computer does not have. Nook does not send private keys: copy them yourself, or choose another key.")}</span>
          {#each status.missing_keys as key}<span class="mono-path">{key}</span>{/each}
        </div>
      </div>
    {/if}

    <div class="s-row">
      <div class="s-meta">
        <strong>{tr("Turn off sync")}</strong>
        <span>{tr("Nothing is deleted, here or on the others")}</span>
      </div>
      <button type="button" class="s-btn-subtle" disabled={busy} onclick={() => void stop()}>
        {tr("Turn Off…")}
      </button>
    </div>
  </div>

  <div class="s-card">
    <div class="s-card-title">{tr("Passwords")}</div>
    <div class="s-row">
      <div class="s-meta">
        <strong>{tr("Sync passwords")}</strong>
        {#if status.passwords}
          <span>{tr("On. They are sent encrypted, and only your passphrase opens them.")}</span>
        {:else if status.passwords_available}
          <span>
            {tr("Off: the passwords in {vault} stay on this computer. When you turn this on, Nook copies them into a vault encrypted with a passphrase, uses it from then on, and sends it through the shared folder. The passphrase is never sent, and cannot be recovered.", { vault: status.default_vault })}
          </span>
        {:else}
          <span>
            {tr("Your passwords are in {vault}, which reaches your other computers by itself. Nook sends only which vault a connection uses: unlock the same vault there.", { vault: status.default_vault })}
          </span>
        {/if}
      </div>
      {#if status.passwords}
        <button type="button" class="s-btn-subtle" disabled={busy} onclick={() => void passwordsOff()}>
          {tr("Turn Off…")}
        </button>
      {:else if status.passwords_available && !askingPassphrase}
        <button type="button" class="s-btn-subtle" disabled={busy} onclick={() => (askingPassphrase = true)}>
          {tr("Turn On…")}
        </button>
      {/if}
    </div>

    {#if askingPassphrase && !status.passwords}
      <form
        class="passphrase"
        onsubmit={(e) => {
          e.preventDefault();
          void passwordsOn();
        }}
      >
        <span>
          {status.passwords_shared
            ? tr("Enter the passphrase you chose on the first computer.")
            : tr("Choose a long passphrase, such as five or six random words. You will need it on each computer.")}
        </span>
        <input type="password" class="s-input" autocomplete="off" placeholder={tr("Passphrase")} aria-label={tr("Passphrase")} bind:value={passphrase} />
        {#if !status.passwords_shared}
          <input type="password" class="s-input" autocomplete="off" placeholder={tr("Repeat the passphrase")} aria-label={tr("Repeat the passphrase")} bind:value={repeated} />
        {/if}
        <label>
          <input type="checkbox" bind:checked={remember} />
          {store.platform === "macos"
            ? tr("Remember it in the keychain of this computer")
            : tr("Remember it on this computer, encrypted")}
        </label>
        <div class="btns">
          <button type="button" class="s-btn-subtle" disabled={busy} onclick={closePassphrase}>{tr("Cancel")}</button>
          <button type="submit" class="s-btn-primary" disabled={busy || !passphrase}>{tr("Sync Passwords")}</button>
        </div>
      </form>
    {/if}
  </div>

  <div class="s-card">
    <div class="s-card-title">{tr("Commands")}</div>
    <p class="s-card-desc">
      {tr("Connections can run commands by themselves. One that arrives with a command you have not seen waits here until you allow it. So does a script with another content, and a connection or a folder that would send a saved password to a host it has not gone to before.")}
    </p>
    {#each status.waiting as item (item.key)}
      <div class="s-row">
        <div class="s-meta">
          <span class="waiting-name">{item.name}</span>
          {#each item.commands as command}
            <span>{whenText(command.when)}</span>
            <pre>{visibleText(command.command)}</pre>
          {/each}
        </div>
        <button type="button" class="s-btn-subtle" disabled={busy} onclick={() => void cloudSync.allow([item.key])}>
          {tr("Allow")}
        </button>
      </div>
    {/each}
    <div class="s-row">
      <div class="s-meta">
        <strong>{tr("Allow all commands")}</strong>
        <span>{tr("Do not ask about anything above. Only for a folder that nobody else can write to.")}</span>
      </div>
      {#key status}
        <ToggleSwitch
          checked={status.trust_commands}
          disabled={busy}
          ariaLabel={tr("Allow all commands")}
          onchange={(on) => void trustCommands(on)}
        />
      {/key}
    </div>
  </div>
{/if}

{#if status}
  <p class="scope">
    {tr("Whoever can write to the shared folder can change what is synced.")}
    {tr("Synced: connections, folders, snippets, scripts, workspaces and, if chosen, preferences. The shared folder holds them in readable form, so do not write passwords in snippets, scripts, or commands. Not synced: private keys, secret variables, automatic replies that type a password, fonts, window sizes, paths of programs, log folders, network proxy, sessions, and history.")}
  </p>
{/if}

<style>
  .mono-path,
  pre {
    font-family: var(--font-mono);
    font-size: 11px;
    overflow-wrap: anywhere;
  }

  pre {
    margin: 2px 0 6px;
    padding: 6px 8px;
    max-height: 140px;
    overflow: auto;
    white-space: pre-wrap;
    border-radius: 6px;
    border: 1px solid var(--border-subtle);
    user-select: text;
  }

  :global(.settings-root) .s-meta span.error {
    color: var(--status-red);
  }

  :global(.settings-root) .s-meta span.warn {
    color: var(--status-amber);
  }

  :global(.settings-root) .s-meta span.waiting-name {
    font-weight: 600;
    color: var(--text-primary);
  }

  .btns {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
    flex-shrink: 0;
  }

  .passphrase {
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 12px 16px 14px;
    font-size: 12px;
  }

  .passphrase label {
    display: flex;
    align-items: center;
    gap: 7px;
  }

  .scope {
    margin: 0 2px 18px;
    font-size: 11.5px;
    line-height: 1.5;
    color: var(--text-muted);
  }
</style>
