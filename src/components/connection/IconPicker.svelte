<script lang="ts">
  import { tr } from "../../lib/i18n.svelte";
  import {
    EMOJI_CATALOG,
    FA_BRAND_CATALOG,
    FA_SOLID_CATALOG,
    ICON_CATALOG,
    POPULAR_ICONS,
    getCatalogEntry,
    type IconCatalogEntry,
    type IconCategory,
  } from "../../lib/iconCatalog";
  import { resolveFaClass } from "../../lib/iconClass";

  let {
    selected = "",
    onselect,
    onclose,
  }: {
    selected?: string;
    onselect: (value: string) => void;
    onclose: () => void;
  } = $props();

  const RECENT_KEY = "nook.recentIcons";
  const PAGE_SIZE = 72;

  function loadRecent(): string[] {
    try {
      const raw = typeof localStorage !== "undefined" ? localStorage.getItem(RECENT_KEY) : null;
      if (!raw) return [];
      const parsed = JSON.parse(raw);
      return Array.isArray(parsed) ? parsed.filter((x): x is string => typeof x === "string") : [];
    } catch {
      return [];
    }
  }

  function recordRecent(id: string): void {
    try {
      if (typeof localStorage === "undefined") return;
      const next = [id, ...loadRecent().filter((x) => x !== id)].slice(0, 18);
      localStorage.setItem(RECENT_KEY, JSON.stringify(next));
    } catch {
      // Ignore storage errors in restricted environments.
    }
  }

  let query = $state("");
  let filter = $state<"all" | IconCategory>("all");
  let visibleLimit = $state(PAGE_SIZE);
  let recentIds = $state<string[]>(loadRecent());

  const selectedNormalized = $derived(
    resolveFaClass(selected) ?? selected.trim().toLowerCase(),
  );

  const sourceList = $derived.by(() => {
    if (filter === "icons") return FA_SOLID_CATALOG;
    if (filter === "brands") return FA_BRAND_CATALOG;
    if (filter === "emojis") return EMOJI_CATALOG;
    return ICON_CATALOG;
  });

  const filtered = $derived.by(() => {
    const q = query.trim().toLowerCase();
    if (!q) {
      if (filter === "all") {
        // Show top curated Solid + Brands first so the default grid looks crisp & balanced
        return [
          ...FA_SOLID_CATALOG.slice(0, 45),
          ...FA_BRAND_CATALOG.slice(0, 27),
          ...EMOJI_CATALOG,
          ...FA_SOLID_CATALOG.slice(45),
          ...FA_BRAND_CATALOG.slice(27),
        ];
      }
      return sourceList;
    }
    const tokens = q.split(/\s+/).filter(Boolean);
    return sourceList.filter((entry) =>
      tokens.every((tok) => entry.searchText.includes(tok)),
    );
  });

  const visibleEntries = $derived(filtered.slice(0, visibleLimit));
  const remainingCount = $derived(Math.max(0, filtered.length - visibleEntries.length));

  const recentAndPopular = $derived.by(() => {
    const out: IconCatalogEntry[] = [];
    const seen = new Set<string>();
    for (const id of recentIds) {
      const entry = getCatalogEntry(id);
      if (entry && !seen.has(entry.id)) {
        seen.add(entry.id);
        out.push(entry);
      }
    }
    for (const entry of POPULAR_ICONS) {
      if (!seen.has(entry.id)) {
        seen.add(entry.id);
        out.push(entry);
      }
      if (out.length >= 18) break;
    }
    return out;
  });

  function setFilter(next: "all" | IconCategory): void {
    filter = next;
    visibleLimit = PAGE_SIZE;
  }

  function pick(entry: IconCatalogEntry): void {
    recordRecent(entry.id);
    recentIds = loadRecent();
    onselect(entry.id);
    onclose();
  }
</script>

<!-- svelte-ignore a11y_click_events_have_key_events -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="ip-popover" onclick={(e) => e.stopPropagation()}>
  <div class="ip-search">
    <i class="fa-solid fa-magnifying-glass ip-search-ico" aria-hidden="true"></i>
    <input
      type="text"
      placeholder={tr("Search icons (Font Awesome, emojis)...")}
      bind:value={query}
      oninput={() => (visibleLimit = PAGE_SIZE)}
      onkeydown={(e) => {
        if (e.key === "Escape") {
          e.stopPropagation();
          onclose();
        }
      }}
    />
    {#if query}
      <button
        type="button"
        class="ip-clear-q"
        aria-label={tr("Clear search")}
        onclick={() => {
          query = "";
          visibleLimit = PAGE_SIZE;
        }}
      >
        ×
      </button>
    {/if}
  </div>

  <div class="ip-tabs">
    <button
      type="button"
      class={["ip-tab", filter === "all" && "active"]}
      onclick={() => setFilter("all")}
    >
      {tr("All")}
    </button>
    <button
      type="button"
      class={["ip-tab", filter === "icons" && "active"]}
      onclick={() => setFilter("icons")}
    >
      {tr("Font Awesome")}
    </button>
    <button
      type="button"
      class={["ip-tab", filter === "emojis" && "active"]}
      onclick={() => setFilter("emojis")}
    >
      {tr("Emojis")}
    </button>
    <button
      type="button"
      class={["ip-tab", filter === "brands" && "active"]}
      onclick={() => setFilter("brands")}
    >
      {tr("Brands")}
    </button>
  </div>

  <div class="ip-body">
    <div class="ip-sec-head">
      <span class="ip-sec-label">
        {filter === "emojis"
          ? tr("Emojis")
          : filter === "brands"
            ? "Font Awesome Brands"
            : tr("Font Awesome / Icons")}
      </span>
      <span class="ip-count">{filtered.length}</span>
    </div>

    {#if visibleEntries.length === 0}
      <div class="ip-empty">{tr("No matching icons.")}</div>
    {:else}
      <div class="ip-grid">
        {#each visibleEntries as entry (entry.id)}
          <button
            type="button"
            class={["ip-cell", selectedNormalized === entry.id.toLowerCase() && "selected"]}
            title={`${entry.label} (${entry.id})`}
            aria-label={entry.label}
            onclick={() => pick(entry)}
          >
            {#if entry.emoji}
              <span class="ip-emo">{entry.emoji}</span>
            {:else if entry.faClass}
              <i class={[entry.faClass, "ip-fa"]} aria-hidden="true"></i>
            {/if}
          </button>
        {/each}
      </div>

      {#if remainingCount > 0}
        <button
          type="button"
          class="ip-more-btn"
          onclick={() => (visibleLimit += PAGE_SIZE * 2)}
        >
          {tr("Show more ({remainingCount} remaining)", { remainingCount })}
        </button>
      {/if}
    {/if}

    {#if !query.trim() && filter === "all"}
      <div class="ip-sec-label ip-sec-sep">{tr("Recent & Popular")}</div>
      <div class="ip-grid">
        {#each recentAndPopular as entry (`pop-${entry.id}`)}
          <button
            type="button"
            class={["ip-cell", selectedNormalized === entry.id.toLowerCase() && "selected"]}
            title={`${entry.label} (${entry.id})`}
            aria-label={entry.label}
            onclick={() => pick(entry)}
          >
            {#if entry.emoji}
              <span class="ip-emo">{entry.emoji}</span>
            {:else if entry.faClass}
              <i class={[entry.faClass, "ip-fa"]} aria-hidden="true"></i>
            {/if}
          </button>
        {/each}
      </div>
    {/if}
  </div>
</div>

<style>
  .ip-popover {
    position: absolute;
    top: calc(100% + 6px);
    right: 0;
    width: 356px;
    border-radius: 10px;
    background: var(--bg-surface);
    border: 1px solid var(--border-strong);
    box-shadow:
      0 20px 50px rgba(0, 0, 0, 0.65),
      0 2px 10px rgba(0, 0, 0, 0.4);
    padding: 10px;
    z-index: 45;
  }

  .ip-search {
    display: flex;
    align-items: center;
    gap: 7px;
    height: 32px;
    padding: 0 9px;
    border-radius: 7px;
    background: var(--bg-app);
    border: 1px solid var(--accent-blue);
    color: var(--text-muted);
  }

  .ip-search-ico {
    font-size: 12px;
    color: var(--text-muted);
    flex-shrink: 0;
  }

  .ip-search input {
    flex: 1;
    min-width: 0;
    background: transparent;
    border: none;
    outline: none;
    color: var(--text-primary);
    font-size: 12.2px;
  }

  .ip-clear-q {
    width: 18px;
    height: 18px;
    border-radius: 999px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: var(--text-muted);
    font-size: 13px;
  }

  .ip-clear-q:hover {
    color: var(--text-primary);
    background: var(--bg-hover);
  }

  .ip-tabs {
    display: flex;
    align-items: center;
    gap: 5px;
    padding: 9px 0 8px;
    border-bottom: 1px solid var(--border-subtle);
  }

  .ip-tab {
    height: 24px;
    padding: 0 10px;
    border-radius: 999px;
    font-size: 11.5px;
    font-weight: 500;
    color: var(--text-secondary);
    background: color-mix(in srgb, var(--text-primary) 4%, transparent);
    border: 1px solid transparent;
  }

  .ip-tab:hover {
    color: var(--text-primary);
    background: var(--bg-hover);
  }

  .ip-tab.active {
    background: color-mix(in srgb, var(--accent-blue) 22%, transparent);
    border-color: color-mix(in srgb, var(--accent-blue) 55%, transparent);
    color: var(--text-primary);
  }

  .ip-body {
    max-height: 264px;
    overflow-y: auto;
    padding-top: 8px;
  }

  .ip-sec-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    margin-bottom: 6px;
  }

  .ip-sec-label {
    font-size: 11px;
    font-weight: 500;
    color: var(--text-muted);
  }

  .ip-count {
    font-size: 10.5px;
    color: var(--text-muted);
    opacity: 0.75;
    font-variant-numeric: tabular-nums;
  }

  .ip-sec-sep {
    display: block;
    margin: 10px 0 6px;
    padding-top: 8px;
    border-top: 1px solid var(--border-subtle);
  }

  .ip-grid {
    display: grid;
    grid-template-columns: repeat(9, 1fr);
    gap: 4px;
  }

  .ip-cell {
    height: 31px;
    border-radius: 6px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: var(--text-secondary);
    background: transparent;
    border: 1px solid transparent;
    transition: background-color 90ms ease, color 90ms ease, border-color 90ms ease;
  }

  .ip-cell:hover {
    background: var(--bg-elevated);
    color: var(--text-primary);
  }

  .ip-cell.selected {
    background: rgba(47, 109, 246, 0.2);
    border-color: rgba(47, 109, 246, 0.55);
    color: var(--text-primary);
  }

  .ip-fa {
    font-size: 14px;
    line-height: 1;
  }

  .ip-emo {
    font-size: 14px;
    line-height: 1;
  }

  .ip-more-btn {
    width: 100%;
    margin-top: 8px;
    height: 26px;
    border-radius: 6px;
    font-size: 11.2px;
    font-weight: 500;
    color: var(--text-secondary);
    background: color-mix(in srgb, var(--text-primary) 4%, transparent);
    border: 1px solid var(--border-subtle);
  }

  .ip-more-btn:hover {
    color: var(--text-primary);
    background: var(--bg-hover);
  }

  .ip-empty {
    padding: 14px 6px;
    text-align: center;
    font-size: 12px;
    color: var(--text-muted);
  }
</style>
