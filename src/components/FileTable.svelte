<script lang="ts" module>
  export type SortCol = "name" | "size" | "modified";
</script>

<script lang="ts">
  import { tr } from "../lib/i18n.svelte";
  import { rowWindow } from "../lib/rowWindow";
  import { actsAsFolder, formatSize } from "../lib/transfer";
  import type { FileEntryDto } from "../lib/types";

  interface Props {
    entries: FileEntryDto[];
    /** The folder shown: a new one starts from its first row. */
    folder: string | undefined;
    sort: { col: SortCol; asc: boolean };
    isSelected: (entry: FileEntryDto) => boolean;
    onsort: (col: SortCol) => void;
    onselect: (e: MouseEvent, entry: FileEntryDto) => void;
    onopen: (entry: FileEntryDto) => void;
    onmenu: (e: MouseEvent, entry: FileEntryDto) => void;
    ondrag: (entry: FileEntryDto) => void;
    ondragend: () => void;
  }

  const { entries, folder, sort, isSelected, onsort, onselect, onopen, onmenu, ondrag, ondragend }: Props = $props();

  const COLUMNS: { col: SortCol; label: string; numeric?: boolean }[] = [
    { col: "name", label: "Name" },
    { col: "size", label: "Size", numeric: true },
    { col: "modified", label: "Modified" },
  ];

  let holder = $state<HTMLDivElement>();
  let head = $state<HTMLTableSectionElement>();
  let headHeight = $state(0);
  let scrollTop = $state(0);
  let viewHeight = $state(0);
  let rowHeight = $state(30);

  // The rows are all as tall as the first one: only those in view are drawn.
  const shown = $derived(rowWindow(entries.length, rowHeight, scrollTop, viewHeight));

  $effect(() => {
    const view = holder?.parentElement;
    if (!view) return;
    const measure = (): void => {
      viewHeight = view.clientHeight;
      headHeight = head?.offsetHeight ?? 0;
      const [first, second] = view.querySelectorAll("tr[aria-selected]");
      if (second) rowHeight = second.getBoundingClientRect().top - first.getBoundingClientRect().top || rowHeight;
    };
    const onScroll = (): void => {
      scrollTop = view.scrollTop;
    };
    onScroll();
    measure();
    view.addEventListener("scroll", onScroll, { passive: true });
    const observer = new ResizeObserver(measure);
    observer.observe(view);
    return () => {
      view.removeEventListener("scroll", onScroll);
      observer.disconnect();
    };
  });

  $effect(() => {
    void folder;
    if (holder?.parentElement) holder.parentElement.scrollTop = 0;
  });

  /** Scrolls as little as needed to show a row. */
  export function reveal(index: number): void {
    const view = holder?.parentElement;
    if (!view) return;
    const top = index * rowHeight;
    const room = view.clientHeight - headHeight;
    if (top < view.scrollTop) view.scrollTop = top;
    else if (top + rowHeight > view.scrollTop + room) view.scrollTop = top + rowHeight - room;
  }
</script>

<!-- Its height stays while the rows change, or the list would jump back. -->
<div bind:this={holder} style:min-height={shown.total ? `${headHeight + shown.total}px` : undefined}>
  <table aria-rowcount={entries.length + 1}>
    <colgroup>
      <col class="col-name" />
      <col class="col-size" />
      <col class="col-mod" />
      <col class="col-perm" />
    </colgroup>
    <thead bind:this={head}>
      <tr>
        {#each COLUMNS as { col, label, numeric } (col)}
          <th class={{ num: numeric }} aria-sort={sort.col === col ? (sort.asc ? "ascending" : "descending") : undefined}>
            <button type="button" class={["th-sort", numeric && "num"]} onclick={() => onsort(col)}>
              {tr(label)}
              {#if sort.col === col}<span class="th-dir" aria-hidden="true">{sort.asc ? "↑" : "↓"}</span>{/if}
            </button>
          </th>
        {/each}
        <th>{tr("Permissions")}</th>
      </tr>
    </thead>
    <tbody>
      {#if shown.above > 0}
        <tr class="gap" aria-hidden="true"><td style:height="{shown.above}px"></td></tr>
      {/if}
      {#each entries.slice(shown.from, shown.to) as entry (entry.path)}
        <tr
          class={[isSelected(entry) && "selected"]}
          aria-selected={isSelected(entry)}
          draggable="true"
          ondragstart={() => ondrag(entry)}
          {ondragend}
          onclick={(e) => onselect(e, entry)}
          ondblclick={() => onopen(entry)}
          oncontextmenu={(e) => onmenu(e, entry)}
        >
          <td class="name-cell" title={entry.path}>
            <span class="entry-ico" aria-hidden="true">
              {#if actsAsFolder(entry)}
                <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35">
                  <path
                    d="M2.2 4.3A1.3 1.3 0 0 1 3.5 3h2.8l1.3 1.5h4.9a1.3 1.3 0 0 1 1.3 1.3v5.9a1.3 1.3 0 0 1-1.3 1.3h-9a1.3 1.3 0 0 1-1.3-1.3V4.3Z"
                    stroke-linejoin="round"
                  />
                </svg>
              {:else}
                <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35">
                  <path
                    d="M4 2.2h5.2l3 3v8.6a.9.9 0 0 1-.9.9H4a.9.9 0 0 1-.9-.9V3.1a.9.9 0 0 1 .9-.9Z"
                    stroke-linejoin="round"
                  />
                  <path d="M9.2 2.2v3h3" stroke-linejoin="round" />
                </svg>
              {/if}
            </span>
            <span class="entry-name">{entry.name}</span>
          </td>
          <td class="num meta-cell">{actsAsFolder(entry) ? "—" : formatSize(entry.size)}</td>
          <td class="meta-cell">{entry.modified}</td>
          <td class="mono meta-cell">{entry.permissions}</td>
        </tr>
      {/each}
    </tbody>
  </table>
</div>

<style>
  table {
    width: 100%;
    table-layout: fixed;
    border-collapse: collapse;
    font-size: 12.5px;
  }

  .col-name {
    width: auto;
  }

  .col-size {
    width: 92px;
  }

  .col-mod {
    width: 136px;
  }

  .col-perm {
    width: 96px;
  }

  /* The name stays readable: the others leave the room to it. */
  @container (max-width: 470px) {
    .col-perm,
    th:nth-child(4),
    td:nth-child(4) {
      display: none;
    }
  }

  @container (max-width: 360px) {
    .col-mod,
    th:nth-child(3),
    td:nth-child(3) {
      display: none;
    }
  }

  thead th {
    position: sticky;
    top: 0;
    z-index: 2;
    background: var(--bg-chrome);
    color: var(--text-muted);
    font-weight: 500;
    font-size: 11.5px;
    text-align: left;
    padding: 7px 10px;
    border-bottom: 1px solid var(--border-subtle);
    white-space: nowrap;
  }

  thead th.num {
    text-align: right;
  }

  .th-sort {
    background: none;
    border: none;
    padding: 0;
    color: inherit;
    font: inherit;
    cursor: pointer;
    display: inline-flex;
    align-items: center;
  }

  .th-dir {
    margin-left: 4px;
  }

  .th-sort.num {
    margin-left: auto;
  }

  .th-sort:hover {
    color: var(--text-primary);
  }

  .gap td {
    padding: 0;
  }

  tbody tr:not(.gap) {
    cursor: default;
    border-bottom: 1px solid var(--border-subtle);
    transition: background-color 0.08s ease;
  }

  tbody tr:not(.gap):hover {
    background: var(--bg-hover);
  }

  tbody tr.selected {
    background: color-mix(in srgb, var(--accent-blue) 18%, transparent);
    box-shadow:
      inset 0 1px 0 color-mix(in srgb, var(--accent-blue) 45%, transparent),
      inset 0 -1px 0 color-mix(in srgb, var(--accent-blue) 45%, transparent);
  }

  tbody tr.selected:hover {
    background: color-mix(in srgb, var(--accent-blue) 24%, transparent);
  }

  td {
    padding: 6px 10px;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    color: var(--text-primary);
  }

  .name-cell {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
  }

  .entry-ico {
    width: 15px;
    height: 15px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: var(--text-secondary);
    flex-shrink: 0;
  }

  .entry-ico svg {
    width: 14px;
    height: 14px;
  }

  .entry-name {
    overflow: hidden;
    text-overflow: ellipsis;
    color: var(--text-primary);
  }

  .num {
    text-align: right;
    font-variant-numeric: tabular-nums;
  }

  .meta-cell {
    color: var(--text-secondary);
    font-size: 12px;
    font-variant-numeric: tabular-nums;
  }

  tbody tr.selected .meta-cell,
  tbody tr.selected .entry-name,
  tbody tr.selected .entry-ico {
    color: var(--text-primary);
  }

  .mono {
    font-family: var(--font-mono);
    font-size: 11.5px;
  }
</style>
