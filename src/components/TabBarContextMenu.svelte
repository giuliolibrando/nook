<script lang="ts">
  import { tr } from "../lib/i18n.svelte";
  import { store } from "../lib/stores.svelte";

  let menuEl = $state<HTMLDivElement | null>(null);

  const menu = $derived(store.tabBarMenu);
  const canAddFavorites = $derived.by(() => {
    if (!menu) return false;
    const { connections, workspaces } = store.tabsToFavorite();
    return connections.length + workspaces.length > 0;
  });

  const position = $derived.by(() => {
    if (!menu) return { left: 0, top: 0 };
    const vw = typeof window !== "undefined" ? window.innerWidth : 1280;
    const vh = typeof window !== "undefined" ? window.innerHeight : 800;
    const menuW = 262;
    const menuH = 74;
    return {
      left: Math.min(Math.max(8, menu.x), Math.max(8, vw - menuW - 8)),
      top: Math.min(Math.max(8, menu.y), Math.max(8, vh - menuH - 8)),
    };
  });

  function close(): void {
    store.tabBarMenu = null;
  }

  /** On the way down, because a press on the drag region of the title bar never becomes a click. */
  function closeFromOutside(e: MouseEvent): void {
    if (menu && !(e.target instanceof Node && menuEl?.contains(e.target))) close();
  }

  function handleKeydown(e: KeyboardEvent): void {
    if (e.key === "Escape" && menu) {
      e.preventDefault();
      close();
    }
  }
</script>

<svelte:window
  onkeydown={handleKeydown}
  onmousedowncapture={closeFromOutside}
  oncontextmenucapture={closeFromOutside}
/>

{#if menu}
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div
    bind:this={menuEl}
    class="bar-ctx-menu"
    style="left: {position.left}px; top: {position.top}px"
    onclick={(e) => e.stopPropagation()}
    oncontextmenu={(e) => e.preventDefault()}
  >
    <button
      type="button"
      class="ctx-item"
      disabled={!store.canReopenTab()}
      onclick={() => {
        close();
        void store.reopenClosedTab();
      }}
    >
      <svg class="ico" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35" stroke-linecap="round" stroke-linejoin="round">
        <path d="M3 8a5 5 0 1 0 1.35-3.42" />
        <path d="M3 2.8v2.6h2.6" />
      </svg>
      <span class="lbl">{tr("Reopen Closed Tab")}</span>
    </button>

    <!-- The favorites are kept by the main window. -->
    {#if !store.tabWindow}
      <button
        type="button"
        class="ctx-item"
        disabled={!canAddFavorites}
        onclick={() => {
          close();
          void store.addTabsToFavorites();
        }}
      >
        <svg class="ico" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35">
          <path
            d="m8 2.2 1.75 3.55 3.92.57-2.83 2.76.67 3.9L8 11.14 4.49 12.98l.67-3.9L2.33 6.32l3.92-.57L8 2.2Z"
            stroke-linejoin="round"
          />
        </svg>
        <span class="lbl">{tr("Add All Tabs to Favorites")}</span>
      </button>
    {/if}
  </div>
{/if}

<style>
  .bar-ctx-menu {
    position: fixed;
    z-index: 95;
    min-width: 228px;
    padding: 5px;
    border-radius: 10px;
    background: var(--bg-surface);
    border: 1px solid var(--border-strong);
    box-shadow:
      0 18px 42px rgba(0, 0, 0, 0.55),
      0 2px 8px rgba(0, 0, 0, 0.35);
    display: flex;
    flex-direction: column;
    gap: 1px;
    backdrop-filter: blur(14px);
  }

  .ctx-item {
    width: 100%;
    height: 30px;
    padding: 0 9px;
    border-radius: 6px;
    display: flex;
    align-items: center;
    gap: 9px;
    color: var(--text-primary);
    font-size: 12.5px;
    font-weight: 450;
    text-align: left;
    transition: background-color 90ms ease;
  }

  .ctx-item:hover:not(:disabled) {
    background: var(--bg-active-row);
  }

  .ctx-item:disabled {
    opacity: 0.38;
    cursor: not-allowed;
  }

  .ico {
    width: 14px;
    height: 14px;
    color: var(--text-secondary);
    flex-shrink: 0;
  }

  .lbl {
    white-space: nowrap;
  }
</style>
