<script lang="ts">
  import { createSshKey } from "../../lib/api";
  import { tr } from "../../lib/i18n.svelte";
  import { store } from "../../lib/stores.svelte";
  import type { NewSshKeyDto, SshKeyKind } from "../../lib/types";

  interface Props {
    agentRunning: boolean;
    oncreated: () => void;
    onclose: () => void;
  }

  let { agentRunning, oncreated, onclose }: Props = $props();

  let name = $state("id_ed25519");
  let kind = $state<SshKeyKind>("ed25519");
  let comment = $state("");
  let passphrase = $state("");
  let repeated = $state("");
  let load = $state(true);
  let busy = $state(false);
  let created = $state<NewSshKeyDto | null>(null);

  const mismatch = $derived(passphrase !== repeated);

  function pickKind(value: SshKeyKind): void {
    // The usual name follows the type until the user writes another one.
    if (name === "id_ed25519" || name === "id_rsa") name = value === "ed25519" ? "id_ed25519" : "id_rsa";
    kind = value;
  }

  async function submit(e: Event): Promise<void> {
    e.preventDefault();
    if (busy || !name.trim() || mismatch) return;
    busy = true;
    try {
      created = await createSshKey({ name: name.trim(), kind, comment, load: load && agentRunning }, passphrase || null);
      passphrase = "";
      repeated = "";
      oncreated();
    } catch (err) {
      store.showToast(err instanceof Error ? err.message : String(err), "error");
    } finally {
      busy = false;
    }
  }

  async function copyPublicKey(): Promise<void> {
    if (!created) return;
    try {
      await navigator.clipboard.writeText(created.public_key);
      store.showToast(tr("Public key copied"));
    } catch {
      store.showToast(tr("Could not copy to the clipboard"), "error");
    }
  }
</script>

{#if created}
  <div class="new-key">
    <strong>{tr("Key created in {path}", { path: created.path })}</strong>
    {#if created.load_error}
      <p>{tr("The SSH agent did not take it: {error}", { error: created.load_error })}</p>
    {/if}
    <p>{tr("Put this public key on your servers: paste it, or use \"Copy SSH Key\" in the menu of a connection.")}</p>
    <textarea readonly rows="3" aria-label={tr("Public key")} value={created.public_key}></textarea>
    <div class="actions">
      <button type="button" class="btn" onclick={onclose}>{tr("Done")}</button>
      <button type="button" class="btn primary" onclick={() => void copyPublicKey()}>{tr("Copy Public Key")}</button>
    </div>
  </div>
{:else}
  <form class="new-key" onsubmit={submit}>
    <div class="grid">
      <label>
        <span>{tr("Type")}</span>
        <select value={kind} onchange={(e) => pickKind(e.currentTarget.value as SshKeyKind)}>
          <option value="ed25519">Ed25519</option>
          <option value="rsa4096">{tr("RSA 4096, for old servers")}</option>
        </select>
      </label>
      <label>
        <span>{tr("File name in ~/.ssh")}</span>
        <input type="text" spellcheck="false" autocapitalize="off" autocomplete="off" bind:value={name} />
      </label>
      <label>
        <span>{tr("Passphrase (optional)")}</span>
        <input type="password" autocomplete="new-password" bind:value={passphrase} />
      </label>
      <label>
        <span>{tr("Repeat the passphrase")}</span>
        <input type="password" autocomplete="new-password" bind:value={repeated} />
      </label>
      <label class="wide">
        <span>{tr("Comment (optional)")}</span>
        <input type="text" placeholder={tr("This computer and today's date")} bind:value={comment} />
      </label>
    </div>
    {#if agentRunning}
      <label class="check">
        <input type="checkbox" bind:checked={load} />
        <span>{tr("Load it into the SSH agent")}</span>
      </label>
    {/if}
    {#if mismatch && repeated}
      <p>{tr("The passphrases are different")}</p>
    {/if}
    <div class="actions">
      <button type="button" class="btn" onclick={onclose}>{tr("Cancel")}</button>
      <button type="submit" class="btn primary" disabled={busy || !name.trim() || mismatch}>
        {busy ? tr("Creating…") : tr("Create Key")}
      </button>
    </div>
  </form>
{/if}

<style>
  .new-key {
    display: flex;
    flex-direction: column;
    gap: 12px;
    padding: 14px 16px;
    border-top: 1px solid var(--border-subtle);
    font-size: 12.5px;
  }

  .new-key strong {
    overflow-wrap: anywhere;
  }

  .grid {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 12px;
  }

  .grid label {
    display: flex;
    flex-direction: column;
    gap: 5px;
    min-width: 0;
  }

  .grid .wide {
    grid-column: 1 / -1;
  }

  .grid span,
  p {
    margin: 0;
    font-size: 11.5px;
    color: var(--text-secondary);
  }

  input:not([type="checkbox"]),
  select,
  textarea {
    width: 100%;
    min-height: 32px;
    padding: 0 10px;
    border-radius: 7px;
    background: var(--bg-app);
    border: 1px solid var(--border-strong);
    color: var(--text-primary);
    outline: none;
  }

  textarea {
    padding: 8px 10px;
    resize: vertical;
    font-family: var(--font-mono);
    font-size: 11.5px;
    word-break: break-all;
  }

  input:focus,
  select:focus,
  textarea:focus {
    border-color: var(--accent-blue);
  }

  .check {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .actions {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
  }

  .btn {
    height: 31px;
    padding: 0 13px;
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
