/** Moves a menu up and to the left as far as it takes for it to be inside the window. */
export function keepInside(node: HTMLElement): () => void {
  const place = (): void => {
    node.style.marginTop = "";
    node.style.marginLeft = "";
    const { top, bottom, left, right } = node.getBoundingClientRect();
    const over = Math.min(bottom - (window.innerHeight - 8), top - 8);
    if (over > 0) node.style.marginTop = `${-over}px`;
    const beyond = Math.min(right - (window.innerWidth - 8), left - 8);
    if (beyond > 0) node.style.marginLeft = `${-beyond}px`;
  };
  place();
  // One whose entries arrive later grows.
  const watcher = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(place);
  watcher?.observe(node);
  return () => watcher?.disconnect();
}
