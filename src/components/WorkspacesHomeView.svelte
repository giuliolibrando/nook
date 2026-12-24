<script lang="ts">
  import { tr, trn } from "../lib/i18n.svelte";
  import { isTauriRuntime, pickImportFile, sftpReadLocalFile } from "../lib/api";
  import { store } from "../lib/stores.svelte";

  let fileInput = $state<HTMLInputElement | null>(null);

  function applyImportedJson(text: string): void {
    try {
      const count = store.importWorkspacesFromJson(text);
      if (count > 0) {
        store.showToast(trn(count, "Imported {n} workspace", "Imported {n} workspaces"));
      } else {
        store.showToast(tr("No valid workspaces found in file"), "error");
      }
    } catch (err) {
      store.showToast(
        err instanceof Error ? tr("Import failed: {message}", { message: err.message }) : tr("Invalid workspace JSON"),
        "error",
      );
    }
  }

  async function handleImportClick(): Promise<void> {
    if (isTauriRuntime()) {
      try {
        const chosen = await pickImportFile(tr("Import Workspace Layout"), ["json"]);
        if (!chosen) return;
        const text = await sftpReadLocalFile(chosen);
        applyImportedJson(text);
      } catch (err) {
        store.showToast(
          err instanceof Error ? tr("Import failed: {message}", { message: err.message }) : tr("Failed to read layout file"),
          "error",
        );
      }
      return;
    }
    fileInput?.click();
  }

  async function handleImportFile(e: Event): Promise<void> {
    const input = e.currentTarget as HTMLInputElement;
    const file = input.files?.[0];
    input.value = "";
    if (!file) return;
    try {
      const text = await file.text();
      applyImportedJson(text);
    } catch (err) {
      store.showToast(
        err instanceof Error ? tr("Import failed: {message}", { message: err.message }) : tr("Invalid workspace JSON"),
        "error",
      );
    }
  }
</script>

<div class="wsh-root">
  <div class="wsh-bar">
    <span class="wsh-dot" aria-hidden="true"></span>
    <span>{tr("Workspaces")}</span>
  </div>

  <div class="wsh-center">
    <h2>{tr("Workspaces")}</h2>
    <p>{tr("Manage and launch multi-window environments, split layouts, and clustered server terminal views.")}</p>
    <div class="wsh-actions">
      <button
        type="button"
        class="wsh-btn primary"
        onclick={() => store.openNewWorkspaceModal()}
      >
        {tr("+ New Workspace")}
      </button>
      <button
        type="button"
        class="wsh-btn"
        onclick={() => void handleImportClick()}
      >
        <svg viewBox="0 0 16 16" width="13" height="13" fill="none" stroke="currentColor" stroke-width="1.45" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
          <path d="M8 2.5v7.5M5.2 7.2 8 10l2.8-2.8M2.5 12.5h11" />
        </svg>
        <span>{tr("Import Layout")}</span>
      </button>
    </div>
  </div>

  <input
    bind:this={fileInput}
    type="file"
    accept=".json,application/json"
    class="hidden-file"
    onchange={(e) => void handleImportFile(e)}
  />
</div>

<style>
  .wsh-root {
    flex: 1;
    display: flex;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
    background: var(--bg-app);
  }

  .wsh-bar {
    height: 30px;
    padding: 0 14px;
    border-bottom: 1px solid var(--border-subtle);
    background: var(--bg-chrome);
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 12px;
    font-weight: 500;
    color: var(--text-primary);
    flex-shrink: 0;
  }

  .wsh-dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--accent-blue);
  }

  .wsh-center {
    flex: 1;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 10px;
    padding: 32px;
    text-align: center;
  }

  .wsh-center h2 {
    margin: 0;
    font-size: 20px;
    font-weight: 600;
    color: var(--text-primary);
  }

  .wsh-center p {
    margin: 0;
    max-width: 460px;
    font-size: 13px;
    line-height: 1.5;
    color: var(--text-muted);
  }

  .wsh-actions {
    margin-top: 8px;
    display: flex;
    align-items: center;
    gap: 10px;
  }

  .wsh-btn {
    height: 34px;
    padding: 0 15px;
    border-radius: 8px;
    border: 1px solid color-mix(in srgb, var(--text-primary) 14%, transparent);
    background: color-mix(in srgb, var(--text-primary) 6%, transparent);
    color: var(--text-primary);
    font-size: 13px;
    font-weight: 500;
    display: inline-flex;
    align-items: center;
    gap: 7px;
    cursor: pointer;
    transition: background-color 120ms ease, border-color 120ms ease;
  }

  .wsh-btn:hover {
    background: color-mix(in srgb, var(--text-primary) 11%, transparent);
  }

  .wsh-btn.primary {
    background: var(--accent-blue);
    border-color: var(--accent-blue);
    color: #ffffff;
  }

  .wsh-btn.primary:hover {
    background: var(--accent-blue-hover);
  }

  .hidden-file {
    display: none;
  }
</style>
