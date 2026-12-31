import { flushSync } from "svelte";

/** The height of a row of the list of connections, as its styles set it. */
export const ROW_HEIGHT = 29;

/** Up to here the rows are all made at once, which nobody notices. */
const FEW = 200;
const BLOCK = 40;

/** Splits the rows of a list that has `total` in all, so that far ones can be made later. */
export function rowBlocks<T>(rows: T[], total: number): T[][] {
  if (total <= FEW) return rows.length ? [rows] : [];
  return Array.from({ length: Math.ceil(rows.length / BLOCK) }, (_, i) => rows.slice(i * BLOCK, (i + 1) * BLOCK));
}

/** Whether rows wait until they are near the part of the list on screen. */
export function waits(total: number): boolean {
  return total > FEW && typeof IntersectionObserver !== "undefined";
}

/** What stands for rows that are not there yet. */
export const LATER = "[data-rows-later]";
const SHOW = "showrows";

/** Makes the rows that `place` stands for, at once. */
export function showRows(place: Element): void {
  flushSync(() => place.dispatchEvent(new CustomEvent(SHOW)));
}

/** Calls `show` when the place it is attached to comes near the part of its list that is on screen, or is asked for. */
export function whenNear(show: () => void): (place: HTMLElement) => () => void {
  return (place) => {
    const observer = new IntersectionObserver(
      (entries) => {
        if (entries.some((entry) => entry.isIntersecting)) show();
      },
      { root: place.closest(".tree-scroll"), rootMargin: "600px 0px" },
    );
    observer.observe(place);
    place.addEventListener(SHOW, show);
    return () => observer.disconnect();
  };
}
