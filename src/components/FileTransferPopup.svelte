<script lang="ts">
  import { cancelFileTransfer, hideFileTransfer } from "../lib/fileTransfers.svelte";
  import { tr } from "../lib/i18n.svelte";
  import { store } from "../lib/stores.svelte";

  const shown = $derived(store.fileTransfers.filter((t) => !t.hidden));
</script>

{#if shown.length > 0}
  <div class="popups">
    {#each shown as transfer (transfer.id)}
      <div class="popup" role="dialog" aria-label={transfer.title}>
        <strong class="line">{transfer.title}</strong>
        <span class="line muted" title={transfer.destination}>{transfer.destination}</span>
        <div class="bar-row">
          <progress max="100" value={transfer.percent ?? undefined} aria-label={tr("Progress")}></progress>
          {#if transfer.percent !== null}<span class="percent">{transfer.percent}%</span>{/if}
        </div>
        <span class="line muted" role="status">{transfer.status}</span>
        <div class="buttons">
          <button type="button" class="btn" disabled={transfer.cancelling} onclick={() => cancelFileTransfer(transfer)}>
            {tr("Cancel Copy")}
          </button>
          {#if !store.tabWindow}
            <!-- A window of moved tabs has no Activities to go on in. -->
            <button type="button" class="btn primary" onclick={() => hideFileTransfer(transfer)}>{tr("Hide")}</button>
          {/if}
        </div>
      </div>
    {/each}
  </div>
{/if}

<style>
  .popups {
    position: fixed;
    left: 50%;
    top: 50%;
    transform: translate(-50%, -50%);
    z-index: 100;
    display: flex;
    flex-direction: column;
    gap: 10px;
    max-height: 90vh;
    overflow-y: auto;
  }

  .popup {
    width: min(400px, calc(100vw - 32px));
    padding: 16px 18px;
    display: flex;
    flex-direction: column;
    gap: 8px;
    font-size: 12.5px;
    color: var(--text-primary);
    background: var(--bg-surface);
    border: 1px solid var(--border-strong);
    border-radius: 12px;
    box-shadow: 0 18px 50px rgba(0, 0, 0, 0.45);
  }

  .line {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .muted {
    color: var(--text-secondary);
    font-variant-numeric: tabular-nums;
  }

  .bar-row {
    display: flex;
    align-items: center;
    gap: 10px;
  }

  progress {
    flex: 1;
    min-width: 0;
    height: 6px;
    appearance: none;
    border: none;
    border-radius: 99px;
    overflow: hidden;
    background: var(--border-strong);
  }

  progress::-webkit-progress-bar {
    background: var(--border-strong);
  }

  progress::-webkit-progress-value {
    background: var(--accent-blue);
  }

  /* Nothing to measure yet. */
  progress:indeterminate {
    animation: waiting 1.2s ease-in-out infinite;
  }

  @keyframes waiting {
    50% {
      opacity: 0.4;
    }
  }

  .percent {
    min-width: 34px;
    text-align: right;
    font-variant-numeric: tabular-nums;
  }

  .buttons {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
    margin-top: 4px;
  }

  .btn {
    height: 28px;
    padding: 0 13px;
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
</style>
