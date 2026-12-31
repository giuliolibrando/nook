<script lang="ts">
  import { bestMatches } from "../lib/searchText";
  import { appLock } from "../lib/appLock.svelte";
  import { tr } from "../lib/i18n.svelte";
  import { addressOf, protocolLabel } from "../lib/protocol";
  import { store } from "../lib/stores.svelte";
  import EnvironmentBadge from "./EnvironmentBadge.svelte";
  import { modalFocus } from "../lib/modalFocus";

  interface PaletteItem {
    id: string;
    label: string;
    detail: string;
    badge: string;
    environment?: string | null;
    run: () => void;
  }

  let query = $state("");
  let selectedIdx = $state(0);
  let inputEl = $state<HTMLInputElement | null>(null);

  $effect(() => {
    if (store.commandPaletteOpen) {
      query = "";
      selectedIdx = 0;
      requestAnimationFrame(() => inputEl?.focus());
    }
  });

  const items = $derived.by<PaletteItem[]>(() => {
    // As in other programs, `>` asks for the actions only.
    const onlyActions = query.trimStart().startsWith(">");
    const list: PaletteItem[] = [];

    // Commands
    const actions: PaletteItem[] = [
      {
        id: "cmd-local",
        label: tr("Open Local Shell"),
        detail: tr("Start a new local interactive terminal tab"),
        badge: tr("Action"),
        run: () => void store.openLocalShell(),
      },
      {
        id: "cmd-new-conn",
        label: tr("New Connection"),
        detail: tr("Add a saved SSH, RDP, VNC, SPICE, or SFTP host"),
        badge: tr("Action"),
        run: () => store.openNewConnectionModal(),
      },
      {
        id: "cmd-new-group",
        label: tr("New Group"),
        detail: tr("Create a folder to organize connections"),
        badge: tr("Action"),
        run: () => store.openGroupModal(),
      },
      {
        id: "cmd-qc",
        label: tr("Quick Connect"),
        detail: tr("Connect immediately to user@host[:port]"),
        badge: tr("Action"),
        run: () => (store.quickConnectOpen = true),
      },
      {
        id: "cmd-import",
        label: tr("Import Connections…"),
        detail: tr("From a file or another program"),
        badge: tr("Action"),
        run: () => (store.importModalOpen = true),
      },
      {
        id: "cmd-export",
        label: tr("Export Connections"),
        detail: tr("Save connections to a file for another computer or program"),
        badge: tr("Action"),
        run: () => (store.exportTarget = {}),
      },
      {
        id: "cmd-settings",
        label: tr("Open Settings"),
        detail: tr("Configure terminal font, cursor, and network"),
        badge: tr("Action"),
        run: () => store.openSettingsTab(),
      },
      ...(appLock.status.enabled
        ? [
            {
              id: "cmd-lock",
              label: tr("Lock Now"),
              detail: tr("Ask for the password of Nook before it is used again"),
              badge: tr("Action"),
              run: () => void appLock.lock(),
            },
          ]
        : []),
      {
        id: "cmd-split-r",
        label: tr("Toggle Split Right"),
        detail: tr("Show two panes side by side"),
        badge: tr("Layout"),
        run: () => store.toggleSplit("right"),
      },
      {
        id: "cmd-split-d",
        label: tr("Toggle Split Down"),
        detail: tr("Stack two panes vertically"),
        badge: tr("Layout"),
        run: () => store.toggleSplit("down"),
      },
    ];

    for (const c of store.connections) {
      list.push({
        id: `conn-${c.id}`,
        label: c.name,
        detail: `${c.username ? `${c.username}@` : ""}${addressOf(c)}`,
        badge: protocolLabel(c.protocol),
        environment: store.environmentOf(c.id),
        run: () => void store.openConnection(c),
      });
    }

    for (const s of store.snippets) {
      list.push({
        id: `snip-${s.id}`,
        label: tr("Run Snippet: {name}", { name: s.name }),
        detail: s.command,
        badge: tr("Snippet"),
        run: () => void store.runSnippetInActiveTerminal(s, true),
      });
    }

    return bestMatches(
      onlyActions ? actions : [...actions, ...list],
      onlyActions ? query.trimStart().slice(1) : query,
      (item) => [item.label, item.detail, item.badge],
      30,
    );
  });

  function execute(item: PaletteItem): void {
    store.commandPaletteOpen = false;
    item.run();
  }

  function choose(idx: number): void {
    selectedIdx = Math.max(0, Math.min(items.length - 1, idx));
    document.getElementById(`palette-${selectedIdx}`)?.scrollIntoView({ block: "nearest" });
  }

  function handleKeydown(e: KeyboardEvent): void {
    if (e.key === "Escape") {
      store.commandPaletteOpen = false;
    } else if (e.key === "ArrowDown") {
      e.preventDefault();
      choose(selectedIdx + 1);
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      choose(selectedIdx - 1);
    } else if (e.key === "Enter" && items[selectedIdx]) {
      e.preventDefault();
      execute(items[selectedIdx]);
    }
  }
</script>

{#if store.commandPaletteOpen}
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div
    {@attach modalFocus}
    class="backdrop"
    onclick={(e) => {
      if (e.target === e.currentTarget) store.commandPaletteOpen = false;
    }}
  >
    <div class="palette" role="dialog" aria-modal="true" aria-label={tr("Command Palette")} tabindex="-1">
      <input
        bind:this={inputEl}
        type="text"
        placeholder={tr("Type a host, snippet, or command…")}
        bind:value={query}
        oninput={() => choose(0)}
        onkeydown={handleKeydown}
        role="combobox"
        aria-expanded="true"
        aria-controls="palette-results"
        aria-activedescendant={items.length > 0 ? `palette-${selectedIdx}` : undefined}
      />

      <div class="results" id="palette-results" role="listbox" aria-label={tr("Command Palette")}>
        {#if items.length === 0}
          <div class="empty">{tr("No matching commands or hosts.")}</div>
        {:else}
          {#each items as item, idx (item.id)}
            <button
              id={`palette-${idx}`}
              role="option"
              aria-selected={idx === selectedIdx}
              tabindex="-1"
              class={["row", idx === selectedIdx && "active"]}
              onmousemove={() => (selectedIdx = idx)}
              onclick={() => execute(item)}
            >
              <div class="row-copy">
                <strong>{item.label}</strong>
                <span>{item.detail}</span>
              </div>
              {#if item.environment}<EnvironmentBadge environment={item.environment} />{/if}
              <span class="badge">{item.badge}</span>
            </button>
          {/each}
        {/if}
      </div>
    </div>
  </div>
{/if}

<style>
  .backdrop {
    position: fixed;
    inset: 0;
    background: rgba(0, 0, 0, 0.52);
    backdrop-filter: blur(2px);
    display: flex;
    align-items: flex-start;
    justify-content: center;
    padding-top: 13vh;
    z-index: 120;
  }

  .palette {
    width: min(560px, calc(100vw - 32px));
    background: var(--bg-surface);
    border: 1px solid var(--border-strong);
    border-radius: 12px;
    overflow: hidden;
    box-shadow: 0 28px 64px rgba(0, 0, 0, 0.65);
  }

  input {
    width: 100%;
    height: 44px;
    padding: 0 16px;
    background: transparent;
    border: none;
    border-bottom: 1px solid var(--border-subtle);
    outline: none;
    font-size: 14px;
  }

  .results {
    max-height: 360px;
    overflow-y: auto;
    padding: 6px;
  }

  .empty {
    padding: 20px;
    text-align: center;
    color: var(--text-muted);
  }

  .row {
    width: 100%;
    padding: 8px 10px;
    border-radius: 7px;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    text-align: left;
  }

  .row.active {
    background: var(--bg-elevated);
  }

  .row-copy {
    display: flex;
    flex-direction: column;
    min-width: 0;
  }

  .row-copy strong {
    font-size: 13px;
    font-weight: 500;
    color: var(--text-primary);
  }

  .row-copy span {
    font-size: 11.5px;
    color: var(--text-muted);
    font-family: var(--font-mono);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .badge {
    font-size: 10px;
    font-weight: 600;
    padding: 2px 7px;
    border-radius: 4px;
    background: color-mix(in srgb, var(--text-primary) 6%, transparent);
    color: var(--text-secondary);
    flex-shrink: 0;
  }
</style>
