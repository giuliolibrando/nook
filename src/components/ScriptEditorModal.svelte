<script lang="ts">
  import { tr } from "../lib/i18n.svelte";
  import { store } from "../lib/stores.svelte";
  import { modalFocus } from "../lib/modalFocus";

  const draft = $derived(store.expandedScript);
  let source = $state<HTMLTextAreaElement | null>(null);

  $effect(() => {
    if (source) {
      source.focus();
      source.setSelectionRange(0, 0);
      source.scrollTop = 0;
    }
  });

  /** Back to the small editor of the sidebar, with the text as it is. */
  function shrink(): void {
    store.expandedScript = null;
  }

  function handleKeydown(e: KeyboardEvent): void {
    if (!draft || !store.escapesForm(e)) return;
    e.preventDefault();
    shrink();
  }
</script>

<svelte:window onkeydown={handleKeydown} />

{#if draft}
  <div class="se-backdrop" {@attach modalFocus}>
    <div class="se-modal" role="dialog" aria-modal="true" aria-labelledby="se-title" tabindex="-1">
    <form
      class="se-form"
      onsubmit={(e) => {
        e.preventDefault();
        draft.save();
      }}
    >
      <div class="se-header">
        <h3 id="se-title">{draft.isNew ? tr("New Script") : draft.name}</h3>
        <button
          type="button"
          class="se-shrink"
          aria-label={tr("Shrink editor")}
          title={tr("Shrink editor (Esc)")}
          onclick={shrink}
        >
          <svg viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round">
            <path d="M13.2 2.8 9.5 6.5M9.5 3.4v3.1h3.1M2.8 13.2l3.7-3.7M6.5 12.6V9.5H3.4" />
          </svg>
        </button>
      </div>

      {#if draft.isNew}
        <label class="se-name">
          <span>{tr("Script Name")}</span>
          <input
            type="text"
            placeholder={draft.namePlaceholder}
            bind:value={() => draft.name, (v) => (draft.name = v)}
            required
          />
        </label>
      {/if}

      <textarea
        bind:this={source}
        aria-label={tr("Script Source")}
        placeholder={draft.placeholder}
        spellcheck="false"
        autocapitalize="off"
        autocomplete="off"
        wrap="off"
        bind:value={() => draft.content, (v) => (draft.content = v)}
        required
      ></textarea>

      <div class="se-footer">
        <button type="button" class="se-ghost" onclick={() => draft.cancel()}>{tr("Cancel")}</button>
        <button type="submit" class="se-primary" disabled={draft.busy}>
          {draft.isNew ? tr("Save") : tr("Update")}
        </button>
      </div>
    </form>
    </div>
  </div>
{/if}

<style>
  .se-backdrop {
    position: fixed;
    inset: 0;
    z-index: 210;
    background: rgba(0, 0, 0, 0.65);
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 20px;
  }

  .se-modal {
    width: 100%;
    max-width: 1040px;
    height: min(86vh, 820px);
    border-radius: 14px;
    background: var(--bg-surface);
    border: 1px solid var(--border-strong);
    box-shadow: 0 28px 68px rgba(0, 0, 0, 0.45);
    overflow: hidden;
  }

  .se-form {
    height: 100%;
    display: flex;
    flex-direction: column;
  }

  .se-header {
    padding: 14px 20px;
    border-bottom: 1px solid var(--border-subtle);
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
  }

  .se-header h3 {
    margin: 0;
    min-width: 0;
    font-size: 16px;
    font-weight: 600;
    color: var(--text-primary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .se-shrink {
    width: 28px;
    height: 28px;
    flex-shrink: 0;
    border-radius: 6px;
    color: var(--text-muted);
    display: inline-flex;
    align-items: center;
    justify-content: center;
  }

  .se-shrink:hover,
  .se-ghost:hover {
    background: var(--bg-hover);
    color: var(--text-primary);
  }

  .se-name {
    padding: 14px 20px 0;
    display: flex;
    flex-direction: column;
    gap: 6px;
    font-size: 12px;
    font-weight: 500;
    color: var(--text-secondary);
  }

  .se-name input {
    max-width: 360px;
    height: 32px;
    padding: 0 10px;
    font-size: 13px;
  }

  .se-name input,
  .se-modal textarea {
    border-radius: 7px;
    background: var(--bg-app);
    border: 1px solid var(--border-subtle);
    color: var(--text-primary);
    outline: none;
  }

  .se-modal textarea {
    flex: 1;
    min-height: 0;
    margin: 14px 20px;
    padding: 12px 14px;
    font-family: var(--font-mono);
    font-size: 13px;
    line-height: 1.5;
    tab-size: 4;
    resize: none;
    overflow: auto;
  }

  .se-name input:focus,
  .se-modal textarea:focus {
    border-color: var(--accent-blue);
  }

  .se-footer {
    padding: 12px 20px;
    border-top: 1px solid var(--border-subtle);
    display: flex;
    justify-content: flex-end;
    gap: 8px;
  }

  .se-ghost,
  .se-primary {
    height: 32px;
    padding: 0 14px;
    border-radius: 7px;
    font-size: 13px;
    color: var(--text-secondary);
  }

  .se-primary {
    background: var(--accent-blue);
    color: #fff;
    font-weight: 500;
  }

  .se-primary:hover:not(:disabled) {
    background: var(--accent-blue-hover);
  }

  .se-primary:disabled {
    opacity: 0.6;
  }
</style>
