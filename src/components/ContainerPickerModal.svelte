<script lang="ts">
  import { tr, trBackend } from "../lib/i18n.svelte";
  import { store } from "../lib/stores.svelte";
  import { modalFocus } from "../lib/modalFocus";

  let chosen = $state<string | null>(null);
  let dialogEl = $state<HTMLDivElement | null>(null);

  const prompt = $derived(store.containerPrompt);
  /** One that has stopped cannot be entered, but has a log. */
  const usable = $derived((prompt?.containers ?? []).filter((c) => prompt?.logs || c.running));
  const selected = $derived(
    usable.find((c) => c.name === chosen)?.name ?? usable[0]?.name ?? null,
  );

  $effect(() => {
    if (!prompt?.connectionId) return;
    chosen = null;
    dialogEl?.focus();
  });

  function connect(name = selected): void {
    if (name) store.resolveContainerPrompt(name);
  }

  function handleKeydown(e: KeyboardEvent): void {
    if (!prompt || (e.key === "Escape" ? !store.escapesForm(e) : store.hostKeyPrompt || store.vaultUnlockPrompt)) {
      return;
    }
    if (e.key === "Escape") {
      e.preventDefault();
      store.resolveContainerPrompt(null);
    } else if (e.key === "Enter" && !(e.target instanceof HTMLButtonElement && e.target.dataset.cancel)) {
      e.preventDefault();
      connect();
    } else if ((e.key === "ArrowDown" || e.key === "ArrowUp") && usable.length > 0) {
      e.preventDefault();
      const step = e.key === "ArrowDown" ? 1 : usable.length - 1;
      const index = usable.findIndex((c) => c.name === selected);
      const next = (index + step) % usable.length;
      chosen = usable[next].name;
      // Those that cannot be chosen are disabled. The focus also brings it into view.
      dialogEl?.querySelectorAll<HTMLElement>("[role=option]:enabled")[next]?.focus();
    }
  }
</script>

<svelte:window onkeydown={handleKeydown} />

{#snippet cube()}
  <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.25" stroke-linejoin="round" aria-hidden="true">
    <path d="M8 1.8 13.5 5v6L8 14.2 2.5 11V5L8 1.8ZM2.5 5 8 8.1 13.5 5M8 8.1v6.1" />
  </svg>
{/snippet}

{#if prompt}
  <div class="cp-backdrop" {@attach modalFocus} role="dialog" aria-modal="true" aria-labelledby="cp-title">
    <div class="cp-modal" bind:this={dialogEl} tabindex="-1">
      <header>
        <span class="cp-badge">{@render cube()}</span>
        <div>
          <h2 id="cp-title">{prompt.logs ? tr("Logs of pod: {pod}", { pod: prompt.pod }) : tr("Connection to pod: {pod}", { pod: prompt.pod })}</h2>
          <p>
            {tr("Namespace: {namespace}", { namespace: prompt.namespace })}{prompt.environment ? ` · ${prompt.environment}` : ""}
          </p>
        </div>
      </header>

      <div class="cp-body">
        {#if prompt.error}
          <p class="cp-error" role="alert">{trBackend(prompt.error)}</p>
        {:else if !prompt.containers}
          <p class="cp-note" role="status">{tr("Reading containers…")}</p>
        {:else}
          <p class="cp-label">{prompt.logs ? tr("Select a container:") : tr("Select container to access:")}</p>
          <div class="cp-list" role="listbox" aria-label={tr("Containers")}>
            {#each prompt.containers as container (container.name)}
              <button
                type="button"
                role="option"
                aria-selected={container.name === selected}
                class={["cp-item", container.name === selected && "on"]}
                disabled={!usable.includes(container)}
                title={container.image}
                onfocus={() => (chosen = container.name)}
                onclick={() => (chosen = container.name)}
                ondblclick={() => connect(container.name)}
              >
                {@render cube()}
                <span>{container.name}</span>
                {#if !container.running}<em>{container.state}</em>{/if}
              </button>
            {/each}
          </div>
          {#if usable.length === 0}
            <p class="cp-note">{tr("No container of this pod is running.")}</p>
          {/if}
        {/if}
      </div>

      <footer>
        <button
          type="button"
          class="cp-cancel"
          data-cancel="true"
          onclick={() => store.resolveContainerPrompt(null)}
        >
          {tr("Cancel")}
        </button>
        <button type="button" class="cp-connect" disabled={!selected} onclick={() => connect()}>
          {prompt.logs ? tr("Show Logs") : tr("Connect")}
        </button>
      </footer>
    </div>
  </div>
{/if}

<style>
  .cp-backdrop {
    position: fixed;
    inset: 0;
    /* Below the questions about vaults and host keys, which can come first. */
    z-index: 120;
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 20px;
    background: rgba(0, 0, 0, 0.5);
  }

  .cp-modal {
    width: 100%;
    max-width: 480px;
    max-height: 80vh;
    display: flex;
    flex-direction: column;
    border-radius: 13px;
    background: var(--bg-surface);
    border: 1px solid var(--border-strong);
    box-shadow: 0 26px 70px rgba(0, 0, 0, 0.55);
    overflow: hidden;
    outline: none;
  }

  header {
    display: flex;
    align-items: center;
    gap: 11px;
    padding: 14px 16px;
    border-bottom: 1px solid var(--border-subtle);
  }

  header > div {
    min-width: 0;
  }

  h2 {
    margin: 0;
    font-size: 13.5px;
    font-weight: 600;
    color: var(--text-primary);
    overflow-wrap: anywhere;
  }

  p {
    margin: 0;
    font-size: 12px;
    color: var(--text-muted);
  }

  .cp-badge {
    display: flex;
    align-items: center;
    justify-content: center;
    width: 32px;
    height: 32px;
    flex-shrink: 0;
    border-radius: 7px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
  }

  svg {
    width: 16px;
    height: 16px;
    flex-shrink: 0;
  }

  .cp-body {
    padding: 15px 16px;
    overflow-y: auto;
  }

  .cp-label {
    margin-bottom: 8px;
    font-size: 12.8px;
    font-weight: 500;
    color: var(--text-primary);
  }

  .cp-list {
    border-radius: 7px;
    border: 1px solid var(--border-strong);
    overflow: hidden;
  }

  .cp-item {
    display: flex;
    align-items: center;
    gap: 11px;
    width: 100%;
    min-height: 40px;
    padding: 0 14px;
    font-size: 12.8px;
    color: var(--text-primary);
    text-align: left;
  }

  .cp-item + .cp-item {
    border-top: 1px solid var(--border-subtle);
  }

  .cp-item span {
    flex: 1;
    overflow-wrap: anywhere;
  }

  .cp-item em {
    font-size: 11.5px;
    font-style: normal;
  }

  .cp-item:hover:not(:disabled):not(.on) {
    background: var(--bg-hover);
  }

  .cp-item.on {
    background: var(--accent-blue);
    color: #ffffff;
  }

  .cp-item:disabled {
    opacity: 0.55;
    cursor: default;
  }

  .cp-note {
    padding: 8px 0;
  }

  .cp-error {
    color: var(--status-red);
    overflow-wrap: anywhere;
    user-select: text;
  }

  footer {
    display: flex;
    justify-content: flex-end;
    gap: 9px;
    padding: 12px 16px;
    border-top: 1px solid var(--border-subtle);
  }

  footer button {
    height: 30px;
    padding: 0 13px;
    border-radius: 6px;
    font-size: 12.5px;
    font-weight: 500;
  }

  .cp-cancel {
    background: var(--bg-elevated);
    border: 1px solid var(--border-strong);
    color: var(--text-primary);
  }

  .cp-connect {
    background: var(--accent-blue);
    color: #ffffff;
  }

  .cp-connect:disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }
</style>
