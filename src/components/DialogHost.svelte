<script lang="ts">
  import { tr } from "../lib/i18n.svelte";
  import { tick, untrack } from "svelte";
  import { dialogs } from "../lib/dialogs.svelte";

  let modalEl = $state<HTMLDivElement | null>(null);
  let values = $state<Record<string, string>>({});

  const request = $derived(dialogs.current);
  const requestId = $derived(request?.id ?? null);

  $effect(() => {
    if (requestId === null) return;
    const previouslyFocused = document.activeElement;
    untrack(() => {
      const next: Record<string, string> = {};
      if (request?.kind === "input") {
        for (const field of request.options.fields) next[field.name] = field.initial ?? "";
      }
      values = next;
    });
    void tick().then(() => {
      const target = modalEl?.querySelector<HTMLElement>("[data-autofocus]");
      target?.focus();
      if (target instanceof HTMLInputElement) target.select();
    });
    return () => {
      // The page behind is inert until the dialog is gone, so give focus back after the update.
      void tick().then(() => {
        if (!dialogs.current && previouslyFocused instanceof HTMLElement) previouslyFocused.focus();
      });
    };
  });

  function submit(e: Event): void {
    e.preventDefault();
    dialogs.accept($state.snapshot(values));
  }

  function handleKeydown(e: KeyboardEvent): void {
    // Keep every key inside the dialog, so that global shortcuts do not act on the page behind.
    e.stopPropagation();
    if (e.key === "Escape") {
      e.preventDefault();
      dialogs.cancel();
      return;
    }
    if (e.key !== "Tab" || !modalEl) return;
    const items = Array.from(modalEl.querySelectorAll<HTMLElement>("input, button"));
    const first = items[0];
    const last = items[items.length - 1];
    if (e.shiftKey && document.activeElement === first) {
      e.preventDefault();
      last?.focus();
    } else if (!e.shiftKey && document.activeElement === last) {
      e.preventDefault();
      first?.focus();
    }
  }
</script>

{#if request}
  <div class="dlg-backdrop">
    <div
      bind:this={modalEl}
      class="dlg-modal"
      role={request.kind === "confirm" ? "alertdialog" : "dialog"}
      aria-modal="true"
      aria-labelledby="dlg-title"
      tabindex="-1"
      onkeydown={handleKeydown}
    >
      <form class="dlg-form" onsubmit={submit}>
        <h2 id="dlg-title">{request.options.title}</h2>
        {#if request.options.message}
          <p class="dlg-message">{request.options.message}</p>
        {/if}
        {#if request.kind === "confirm" && request.options.detail}
          <pre class="dlg-detail">{request.options.detail}</pre>
        {/if}
        {#if request.kind === "input"}
          {#each request.options.fields as field, idx (field.name)}
            <label class="dlg-field">
              <span>{field.label}</span>
              <input
                type={field.secret ? "password" : "text"}
                autocomplete="off"
                autocapitalize="off"
                spellcheck="false"
                data-autofocus={idx === 0 ? "" : undefined}
                bind:value={values[field.name]}
              />
            </label>
          {/each}
        {/if}
        <div class="dlg-actions">
          <button
            type="button"
            class="dlg-btn"
            data-autofocus={request.kind === "confirm" && request.options.danger ? "" : undefined}
            onclick={() => dialogs.cancel()}
          >
            {(request.kind === "confirm" && request.options.cancelLabel) || tr("Cancel")}
          </button>
          <button
            type="submit"
            class={[
              "dlg-btn",
              request.kind === "confirm" && request.options.danger ? "danger" : "primary",
            ]}
            data-autofocus={request.kind === "confirm" && !request.options.danger ? "" : undefined}
          >
            {request.options.confirmLabel ?? "OK"}
          </button>
        </div>
      </form>
    </div>
  </div>
{/if}

<style>
  .dlg-backdrop {
    position: fixed;
    inset: 0;
    z-index: 400;
    background: rgba(0, 0, 0, 0.62);
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 20px;
  }

  .dlg-modal {
    width: 100%;
    max-width: 440px;
    max-height: calc(100vh - 40px);
    overflow: auto;
    border-radius: 12px;
    background: var(--bg-chrome);
    border: 1px solid var(--border-strong);
    box-shadow: 0 24px 64px rgba(0, 0, 0, 0.55);
    padding: 20px;
    color: var(--text-primary);
    outline: none;
  }

  .dlg-form {
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  h2 {
    margin: 0;
    font-size: 15px;
    font-weight: 600;
    overflow-wrap: anywhere;
  }

  .dlg-message {
    margin: 0;
    font-size: 13px;
    line-height: 1.45;
    color: var(--text-secondary);
    overflow-wrap: anywhere;
  }

  .dlg-detail {
    margin: 0;
    padding: 9px 11px;
    max-height: 180px;
    overflow: auto;
    border-radius: 7px;
    background: var(--bg-app);
    border: 1px solid var(--border-subtle);
    font-family: var(--font-mono);
    font-size: 12px;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }

  .dlg-field {
    display: flex;
    flex-direction: column;
    gap: 5px;
    font-size: 12px;
    color: var(--text-secondary);
  }

  .dlg-field input {
    height: 34px;
    padding: 0 11px;
    border-radius: 7px;
    background: var(--bg-app);
    border: 1px solid var(--border-strong);
    color: var(--text-primary);
    font-size: 13px;
    outline: none;
  }

  .dlg-field input:focus {
    border-color: var(--accent-blue);
  }

  .dlg-actions {
    display: flex;
    justify-content: flex-end;
    gap: 10px;
    margin-top: 4px;
  }

  .dlg-btn {
    height: 32px;
    padding: 0 15px;
    border-radius: 7px;
    font-size: 13px;
    font-weight: 600;
    background: var(--bg-elevated);
    border: 1px solid var(--border-strong);
    color: var(--text-primary);
    cursor: pointer;
  }

  .dlg-btn:focus-visible {
    outline: 2px solid var(--accent-blue);
    outline-offset: 2px;
  }

  .dlg-btn.primary {
    background: var(--accent-blue);
    border-color: var(--accent-blue);
    color: #ffffff;
  }

  .dlg-btn.danger {
    background: var(--status-red);
    border-color: var(--status-red);
    color: #ffffff;
  }
</style>
