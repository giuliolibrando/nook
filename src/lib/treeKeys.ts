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

/** Gives the focus to the row that was clicked: WebKit does not do it for buttons on macOS. */
export function focusClickedRow(e: MouseEvent): void {
  if (e.target instanceof Element) {
    e.target.closest<HTMLElement>(ROWS)?.focus({ preventScroll: true });
  }
}

/** Moves in the list of connections, opens and closes groups, and connects with Enter. */
export function handleTreeKey(e: KeyboardEvent & { currentTarget: HTMLElement }): void {
  if (e.metaKey || e.ctrlKey || e.altKey || !(e.target instanceof Element)) return;
  const row = e.target.closest<HTMLElement>(ROWS);
  if (!row) return;
  const rows = [...e.currentTarget.querySelectorAll<HTMLElement>(ROWS)];
  const at = rows.indexOf(row);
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
      go(rows[at + 1]);
      break;
    case "ArrowUp":
      go(rows[at - 1]);
      break;
    case "Home":
      go(rows[0]);
      break;
    case "End":
      go(rows.at(-1));
      break;
    case "ArrowRight":
      if (group && !open) store.toggleGroup(group);
      else if (group && rows[at + 1] && parentRow(rows[at + 1]) === row) go(rows[at + 1]);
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
