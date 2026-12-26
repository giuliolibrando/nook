import { store } from "./stores.svelte";
import type { ConnectionDto } from "./types";

/** Opens the connection of a row of the sidebar, as a double click does. */
export function openOnEnter(event: KeyboardEvent, conn: ConnectionDto): void {
  if (event.key !== "Enter" || event.repeat || event.ctrlKey || event.metaKey || event.altKey || event.shiftKey) return;
  event.preventDefault();
  void store.openConnection(conn);
}
