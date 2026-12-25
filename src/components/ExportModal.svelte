<script lang="ts">
  import { exportConnections } from "../lib/api";
  import { tr, trBackend, trn } from "../lib/i18n.svelte";
  import { store } from "../lib/stores.svelte";
  import type { ExportedDto, ExportFormat } from "../lib/types";
  import { modalFocus } from "../lib/modalFocus";

  const FORMATS: { id: ExportFormat; name: string; text: string }[] = [
    {
      id: "native",
      get name() { return tr("Nook and RustConn (.rcn)"); },
      get text() { return tr("Everything about the connections and their groups, to import in Nook on another computer."); },
    },
    { id: "ssh_config", name: "OpenSSH config", get text() { return tr("SSH connections, as hosts of ~/.ssh/config."); } },
    { id: "csv", name: "CSV", get text() { return tr("A table for a spreadsheet."); } },
    { id: "ansible", name: "Ansible inventory", get text() { return tr("SSH connections, with the groups."); } },
    { id: "rdp_file", get name() { return tr("Remote Desktop files (.rdp)"); }, get text() { return tr("A file for every RDP connection, in a new folder."); } },
    { id: "remmina", name: "Remmina", get text() { return tr("A file for every SSH, RDP, VNC and Telnet connection, in a new folder."); } },
    { id: "moba_xterm", name: "MobaXterm", get text() { return tr("Sessions to import in MobaXterm."); } },
    { id: "royal_ts", name: "Royal TS", get text() { return tr("SSH, RDP and VNC connections."); } },
    { id: "secure_crt", name: "SecureCRT", get text() { return tr("SSH, Telnet, RDP and VNC connections, in a new folder."); } },
    { id: "asbru", name: "Asbru-CM", get text() { return tr("Connections to import in Asbru-CM."); } },
  ];

  let format = $state<ExportFormat>("native");
  let withPasswords = $state(false);
  let passphrase = $state("");
  let repeated = $state("");
  let busy = $state(false);
  let report = $state<ExportedDto | null>(null);

  const target = $derived(store.exportTarget);
  const chosen = $derived(FORMATS.find((f) => f.id === format) ?? FORMATS[0]);
  const encrypts = $derived(format === "native" && withPasswords);
  const problem = $derived.by(() => {
    if (!encrypts) return null;
    if (passphrase.length < 8) return tr("The passphrase needs at least 8 characters");
    return passphrase === repeated ? null : tr("The passphrases are different");
  });
  const scope = $derived.by(() => {
    if (target?.groupId) {
      const name = store.groups.find((g) => g.id === target.groupId)?.name ?? "";
      return tr("The group \"{name}\" and what is in it", { name });
    }
    if (target?.connectionIds) return trn(target.connectionIds.length, "{n} connection", "{n} connections");
    return tr("All connections");
  });

  $effect(() => {
    if (!store.exportTarget) return;
    withPasswords = false;
    passphrase = "";
    repeated = "";
    report = null;
  });

  function close(): void {
    store.exportTarget = null;
    passphrase = "";
    repeated = "";
  }

  async function submit(e: Event): Promise<void> {
    e.preventDefault();
    if (!target || busy || problem) return;
    busy = true;
    try {
      const done = await exportConnections(
        tr("Export Connections"),
        { format, group_id: target.groupId ?? null, connection_ids: target.connectionIds ?? null },
        encrypts ? passphrase : null,
      );
      if (!done) return;
      if (done.skipped > 0 || done.issues.length > 0) {
        report = done;
        return;
      }
      store.showToast(trn(done.exported, "Exported {n} connection to {path}", "Exported {n} connections to {path}", { path: done.path }));
      close();
    } catch (err) {
      store.showToast(err instanceof Error ? err.message : String(err), "error");
    } finally {
      busy = false;
    }
  }

  function handleKeydown(e: KeyboardEvent): void {
    if (!target || !store.escapesForm(e)) return;
    e.preventDefault();
    close();
  }
</script>

<svelte:window onkeydown={handleKeydown} />

{#if target}
  <div class="backdrop" {@attach modalFocus}>
    <form class="modal" onsubmit={submit}>
      <header>
        <h3>{report ? tr("Export Result") : tr("Export Connections")}</h3>
        <button type="button" class="close-btn" aria-label={tr("Close")} onclick={close}>×</button>
      </header>

      {#if report}
        <p>{trn(report.exported, "Exported {n} connection to {path}", "Exported {n} connections to {path}", { path: report.path })}</p>
        {#if report.skipped > 0}
          <p>{trn(report.skipped, "{n} connection is of a kind that {format} does not have.", "{n} connections are of a kind that {format} does not have.", { format: chosen.name })}</p>
        {/if}
        {#if report.issues.length > 0}
          <ul>
            {#each report.issues as issue, index (index)}
              <li>{trBackend(issue)}</li>
            {/each}
          </ul>
        {/if}
        <footer>
          <button type="button" class="btn primary" onclick={close}>{tr("Done")}</button>
        </footer>
      {:else}
        <p class="scope">{scope}</p>

        <label class="field">
          <span>{tr("Format")}</span>
          <select bind:value={format}>
            {#each FORMATS as f (f.id)}
              <option value={f.id}>{f.name}</option>
            {/each}
          </select>
        </label>
        <p class="note">{chosen.text}</p>

        {#if format === "native"}
          <label class="check">
            <input type="checkbox" bind:checked={withPasswords} />
            <span>{tr("With the passwords in the vault, encrypted with a passphrase")}</span>
          </label>
          {#if withPasswords}
            <label class="field">
              <span>{tr("Passphrase")}</span>
              <input type="password" autocomplete="new-password" bind:value={passphrase} />
            </label>
            <label class="field">
              <span>{tr("Repeat the passphrase")}</span>
              <input type="password" autocomplete="new-password" bind:value={repeated} />
            </label>
            {#if problem && passphrase}
              <p class="note">{problem}</p>
            {/if}
          {/if}
        {:else}
          <p class="note">{tr("Passwords and secret values are not in the file.")}</p>
        {/if}

        <footer>
          <button type="button" class="btn" onclick={close}>{tr("Cancel")}</button>
          <button type="submit" class="btn primary" disabled={busy || problem !== null}>
            {busy ? tr("Exporting…") : tr("Export…")}
          </button>
        </footer>
      {/if}
    </form>
  </div>
{/if}

<style>
  .backdrop {
    position: fixed;
    inset: 0;
    z-index: 120;
    background: rgba(0, 0, 0, 0.58);
    backdrop-filter: blur(2px);
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .modal {
    width: min(460px, calc(100vw - 32px));
    max-height: calc(100vh - 32px);
    overflow-y: auto;
    padding: 18px 20px;
    border-radius: 12px;
    background: var(--bg-surface);
    border: 1px solid var(--border-strong);
    box-shadow: 0 24px 60px rgba(0, 0, 0, 0.65);
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  header,
  footer {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }

  footer {
    justify-content: flex-end;
    gap: 8px;
    margin-top: 4px;
  }

  h3,
  p,
  ul {
    margin: 0;
  }

  h3 {
    font-size: 15px;
    font-weight: 600;
  }

  p,
  li {
    font-size: 12.5px;
    overflow-wrap: anywhere;
  }

  ul {
    max-height: 220px;
    overflow-y: auto;
    padding-left: 18px;
    color: var(--text-secondary);
  }

  .scope {
    color: var(--text-secondary);
  }

  .note {
    font-size: 11.5px;
    color: var(--text-muted);
  }

  .close-btn {
    width: 24px;
    height: 24px;
    border-radius: 6px;
    color: var(--text-muted);
    font-size: 18px;
  }

  .close-btn:hover {
    background: var(--bg-elevated);
    color: var(--text-primary);
  }

  .field {
    display: flex;
    flex-direction: column;
    gap: 5px;
  }

  .field span {
    font-size: 11.5px;
    color: var(--text-secondary);
  }

  .field input,
  .field select {
    height: 34px;
    padding: 0 10px;
    border-radius: 7px;
    background: var(--bg-app);
    border: 1px solid var(--border-strong);
    color: var(--text-primary);
    outline: none;
  }

  .field input:focus,
  .field select:focus {
    border-color: var(--accent-blue);
  }

  .check {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 12.5px;
  }

  .btn {
    height: 33px;
    padding: 0 14px;
    border-radius: 7px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-strong);
    font-size: 12.5px;
  }

  .btn.primary {
    background: var(--accent-blue);
    border-color: var(--accent-blue);
    color: #fff;
  }

  .btn:disabled {
    opacity: 0.5;
  }
</style>
