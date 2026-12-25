<script lang="ts">
  import { copyScreenshot, deleteScreenshot } from "../lib/api";
  import { tr } from "../lib/i18n.svelte";
  import { store } from "../lib/stores.svelte";
  import { modalFocus } from "../lib/modalFocus";

  let busy = $state(false);

  const close = (): void => {
    store.screenshotPreview = null;
  };

  async function run(action: (path: string) => Promise<void>, done: string): Promise<void> {
    const shown = store.screenshotPreview;
    if (!shown || busy) return;
    busy = true;
    try {
      await action(shown.path);
      if (action === deleteScreenshot) close();
      store.showToast(done);
    } catch (err) {
      store.showToast(err instanceof Error ? err.message : String(err), "error");
    } finally {
      busy = false;
    }
  }
</script>

<svelte:window
  onkeydown={(e) => {
    if (store.screenshotPreview && e.key === "Escape") close();
  }}
/>

{#if store.screenshotPreview}
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="backdrop" {@attach modalFocus} onclick={(e) => e.target === e.currentTarget && close()}>
    <div class="dialog" role="dialog" aria-modal="true" aria-label={tr("Screenshot")}>
      <header>
        <h3>{tr("Screenshot")}</h3>
        <button type="button" class="x-btn" aria-label={tr("Close")} onclick={close}>×</button>
      </header>
      <img src={store.screenshotPreview.dataUrl} alt={tr("Screenshot")} />
      <p>{tr("Screenshot saved: {savedPath}", { savedPath: store.screenshotPreview.path })}</p>
      <footer>
        <button type="button" class="btn danger" disabled={busy} onclick={() => void run(deleteScreenshot, tr("Screenshot deleted"))}>
          {tr("Delete")}
        </button>
        <div class="keep">
          <button type="button" class="btn" disabled={busy} onclick={() => void run(copyScreenshot, tr("Screenshot copied"))}>
            {tr("Copy to Clipboard")}
          </button>
          <!-- The file is there already: this only closes. -->
          <button type="button" class="btn primary" disabled={busy} onclick={close}>{tr("Save")}</button>
        </div>
      </footer>
    </div>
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

  .dialog {
    display: flex;
    flex-direction: column;
    gap: 12px;
    width: min(860px, 100%);
    max-height: 100%;
    padding: 14px 16px;
    font-size: 12.5px;
    color: var(--text-primary);
    background: var(--bg-surface);
    border: 1px solid var(--border-strong);
    border-radius: 12px;
    box-shadow: 0 24px 60px rgba(0, 0, 0, 0.55);
  }

  header,
  footer {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }

  .keep {
    display: flex;
    gap: 8px;
  }

  h3,
  p {
    margin: 0;
  }

  h3 {
    font-size: 14.5px;
    font-weight: 600;
  }

  p {
    color: var(--text-secondary);
    overflow-wrap: anywhere;
    user-select: text;
  }

  img {
    min-height: 0;
    max-width: 100%;
    object-fit: contain;
    border: 1px solid var(--border-subtle);
    border-radius: 8px;
  }

  .x-btn {
    width: 24px;
    height: 24px;
    font-size: 16px;
    color: var(--text-muted);
    border-radius: 6px;
  }

  .x-btn:hover {
    background: var(--bg-hover);
  }

  .btn {
    height: 32px;
    padding: 0 14px;
    font-size: 12.5px;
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

  .btn.danger {
    color: var(--status-red);
  }
</style>
