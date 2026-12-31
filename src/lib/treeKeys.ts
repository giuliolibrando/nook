import { LATER, showRows } from "./rowBlocks";
import { store } from "./stores.svelte";

/** The rows of the list on screen, in order: groups have `data-group`, connections `data-conn`. */
const ROWS = "[data-group], [data-conn]";

function headOf(group: Element | null | undefined): HTMLElement | null {
  return group?.querySelector<HTMLElement>(ROWS) ?? null;
}

/** The row of the group that holds `row`. */
function parentRow(row: HTMLElement): HTMLElement | null {
  const group = row.closest(".tree-group");
  if (row.dataset.conn) return headOf(group);
  return headOf(group?.parentElement?.closest(".tree-group"));
}

/** The rows, and the one `from` finds among them: made now if it was not there yet. */
function reach(list: HTMLElement, from: (all: HTMLElement[]) => HTMLElement | undefined): HTMLElement | undefined {
  for (;;) {
    const found = from([...list.querySelectorAll<HTMLElement>(`${ROWS}, ${LATER}`)]);
    if (!found?.matches(LATER)) return found;
    showRows(found);
    // Never twice for the same place.
    if (found.isConnected) return undefined;
  }
}

/** Gives the focus to the row that was clicked: WebKit does not do it for buttons on macOS. */
export function focusClickedRow(e: MouseEvent): void {
  if (e.target instanceof Element) {
    e.target.closest<HTMLElement>(ROWS)?.focus({ preventScroll: true });
  }
}

/** Goes from the search field to the first connection found; Enter connects to it if it is the only one. */
export function handleSearchKey(e: KeyboardEvent, list: HTMLElement | null): void {
  if (!list || e.isComposing || e.metaKey || e.ctrlKey || e.altKey || e.shiftKey) return;
  if (e.key !== "ArrowDown" && e.key !== "Enter") return;
  const first = reach(list, (all) => all.find((row) => row.dataset.conn || row.matches(LATER)));
  if (!first) return;
  e.preventDefault();
  first.focus();
  store.selectedConnectionId = first.dataset.conn ?? null;
  const only = list.querySelectorAll(`[data-conn], ${LATER}`).length === 1;
  const target = store.connections.find((c) => c.id === first.dataset.conn);
  if (e.key === "Enter" && !e.repeat && only && target) void store.openConnection(target);
}

/** Moves in the list of connections, selects all of it, opens and closes groups, and connects with Enter. */
export function handleTreeKey(e: KeyboardEvent & { currentTarget: HTMLElement }): void {
  if (e.altKey || !(e.target instanceof Element)) return;
  const row = e.target.closest<HTMLElement>(ROWS);
  if (!row) return;
  if (e.metaKey || e.ctrlKey) {
    if (e.shiftKey || e.key.toLowerCase() !== "a") return;
    e.preventDefault();
    store.selectListedConnections(row.dataset.conn);
    return;
  }
  const list = e.currentTarget;
  const beside = (step: number): HTMLElement | undefined => reach(list, (all) => all[all.indexOf(row) + step]);
  const { group, conn } = row.dataset;
  const open = row.getAttribute("aria-expanded") === "true";

  const go = (next: HTMLElement | null | undefined): void => {
    if (!next || next === row) return;
    next.focus();
    if (next.dataset.conn) {
      store.selectConnection(next.dataset.conn, { metaKey: false, ctrlKey: false, shiftKey: e.shiftKey });
    } else if (!e.shiftKey) {
      store.selectedConnectionId = null;
    }
  };

  switch (e.key) {
    case "ArrowDown":
      go(beside(1));
      break;
    case "ArrowUp":
      go(beside(-1));
      break;
    case "Home":
      go(reach(list, (all) => all[0]));
      break;
    case "End":
      go(reach(list, (all) => all.at(-1)));
      break;
    case "ArrowRight":
      if (group && !open) {
        store.toggleGroup(group);
      } else if (group) {
        const first = beside(1);
        if (first && parentRow(first) === row) go(first);
      }
      break;
    case "ArrowLeft":
      // While a search holds every group open, there is nothing to close.
      if (group && open && store.expandedGroups[group]) store.toggleGroup(group);
      else go(parentRow(row));
      break;
    case "Enter": {
      if (!conn) return;
      if (e.repeat) break;
      const selected = store.selectedConnections();
      const target = store.connections.find((c) => c.id === conn);
      if (selected.length > 1 && store.selectedConnectionIds.includes(conn)) {
        void store.openConnections(selected);
      } else if (target) {
        void store.openConnection(target);
      }
      break;
    }
    default:
      return;
  }
  e.preventDefault();
}
