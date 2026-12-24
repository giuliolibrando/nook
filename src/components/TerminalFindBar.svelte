<script lang="ts">
  import type { Terminal } from "@xterm/xterm";
  import { tick, untrack } from "svelte";
  import { tr } from "../lib/i18n.svelte";
  import { findInTerminal, nextMatch } from "../lib/terminalSearch";

  let {
    term,
    initial = "",
    focusCount,
    onclose,
  }: {
    term: Terminal;
    /** The text selected when the bar opened. */
    initial?: string;
    /** Changes when the user asks again for the bar, which then takes the focus. */
    focusCount: number;
    onclose: () => void;
  } = $props();

  let query = $state(untrack(() => initial));
  let caseSensitive = $state(false);
  let count = $state(0);
  let current = $state(-1);
  let inputEl = $state<HTMLInputElement | null>(null);

  /**
   * Reads the buffer again each time: output that arrived meanwhile has moved the lines, and the
   * selection with them.
   */
  function go(direction: "next" | "previous", keep = false): void {
    const matches = findInTerminal(term.buffer.active, query, caseSensitive);
    count = matches.length;
    const selected = term.getSelectionPosition();
    let from = selected ? { row: selected.start.y, col: selected.start.x } : null;
    // While typing, the match on screen stays as long as it still matches.
    if (keep && from) from = { row: from.row, col: from.col - 1 };
    current = nextMatch(matches, from, direction);
    const match = matches[current];
    if (!match) {
      term.clearSelection();
      return;
    }
    term.select(match.col, match.row, match.length);
    const top = term.buffer.active.viewportY;
    if (match.row < top || match.row >= top + term.rows) {
      term.scrollToLine(Math.max(0, match.row - Math.floor(term.rows / 2)));
    }
  }

  $effect(() => {
    void focusCount;
    void tick().then(() => {
      inputEl?.focus();
      inputEl?.select();
    });
  });

  $effect(() => {
    void query;
    void caseSensitive;
    untrack(() => go("next", true));
  });

  function onkeydown(e: KeyboardEvent): void {
    if (e.key === "Enter") {
      e.preventDefault();
      go(e.shiftKey ? "next" : "previous");
    } else if (e.key === "ArrowUp" || e.key === "ArrowDown") {
      e.preventDefault();
      go(e.key === "ArrowUp" ? "previous" : "next");
    } else if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      onclose();
    }
  }
</script>

<div class="find-bar" role="search" aria-label={tr("Find in Terminal")}>
  <input
    bind:this={inputEl}
    bind:value={query}
    type="text"
    placeholder={tr("Find…")}
    aria-label={tr("Text to find")}
    autocomplete="off"
    autocapitalize="off"
    spellcheck="false"
    {onkeydown}
  />
  <span class="find-count" role="status">
    {#if query}{count ? tr("{current} of {count}", { current: current + 1, count }) : tr("No results")}{/if}
  </span>
  <button
    type="button"
    class={["find-btn", caseSensitive && "on"]}
    title={tr("Match case")}
    aria-label={tr("Match case")}
    aria-pressed={caseSensitive}
    onclick={() => (caseSensitive = !caseSensitive)}
  >
    Aa
  </button>
  <button
    type="button"
    class="find-btn"
    title={tr("Previous (Enter)")}
    aria-label={tr("Previous (Enter)")}
    disabled={count === 0}
    onclick={() => go("previous")}
  >
    <i class="fa-solid fa-chevron-up" aria-hidden="true"></i>
  </button>
  <button
    type="button"
    class="find-btn"
    title={tr("Next (Shift+Enter)")}
    aria-label={tr("Next (Shift+Enter)")}
    disabled={count === 0}
    onclick={() => go("next")}
  >
    <i class="fa-solid fa-chevron-down" aria-hidden="true"></i>
  </button>
  <button
    type="button"
    class="find-btn"
    title={tr("Close (Esc)")}
    aria-label={tr("Close (Esc)")}
    onclick={onclose}
  >
    <i class="fa-solid fa-xmark" aria-hidden="true"></i>
  </button>
</div>

<style>
  .find-bar {
    position: absolute;
    top: 8px;
    right: 18px;
    z-index: 40;
    display: flex;
    align-items: center;
    gap: 3px;
    max-width: calc(100% - 26px);
    padding: 4px 5px;
    border-radius: 9px;
    background: var(--bg-surface);
    border: 1px solid var(--border-strong);
    box-shadow: 0 8px 24px rgba(0, 0, 0, 0.4);
  }

  input {
    width: 190px;
    min-width: 60px;
    height: 24px;
    padding: 0 8px;
    border: none;
    outline: none;
    background: transparent;
    color: var(--text-primary);
    font-size: 12px;
  }

  .find-count {
    min-width: 62px;
    padding-right: 4px;
    text-align: right;
    font-size: 11px;
    color: var(--text-muted);
    white-space: nowrap;
  }

  .find-btn {
    flex-shrink: 0;
    width: 24px;
    height: 24px;
    padding: 0;
    border: none;
    border-radius: 6px;
    background: transparent;
    color: var(--text-secondary);
    font-size: 11px;
    cursor: pointer;
  }

  .find-btn:hover:not(:disabled) {
    background: var(--bg-hover);
    color: var(--text-primary);
  }

  .find-btn.on {
    background: var(--bg-hover);
    color: var(--accent-blue);
  }

  .find-btn:disabled {
    opacity: 0.4;
    cursor: default;
  }
</style>
