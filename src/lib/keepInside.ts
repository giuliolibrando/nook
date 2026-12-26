/** Moves a submenu up as far as it takes for its last entry to be inside the window. */
export function keepInside(node: HTMLElement): () => void {
  const place = (): void => {
    node.style.marginTop = "";
    const { top, bottom } = node.getBoundingClientRect();
    const over = Math.min(bottom - (window.innerHeight - 8), top - 8);
    if (over > 0) node.style.marginTop = `${-over}px`;
  };
  place();
  // One whose entries arrive later grows.
  const watcher = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(place);
  watcher?.observe(node);
  return () => watcher?.disconnect();
}
