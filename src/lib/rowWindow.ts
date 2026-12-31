/** Lists up to this length are drawn whole. */
const DRAWN_WHOLE = 200;
/** Rows drawn above and below those in view, so that scrolling shows no gap. */
const MARGIN = 30;

export interface RowWindow {
  from: number;
  /** The first row that is not drawn. */
  to: number;
  /** Height of the rows left out above, in pixels. */
  above: number;
  /** Height of all the rows, to keep while they are drawn again; 0 for a list drawn whole. */
  total: number;
}

/** The rows of a long list to draw, given where it is scrolled. */
export function rowWindow(count: number, rowHeight: number, scrollTop: number, viewHeight: number): RowWindow {
  if (count <= DRAWN_WHOLE) return { from: 0, to: count, above: 0, total: 0 };
  const inView = Math.ceil(viewHeight / rowHeight);
  // In steps of ten, so that most movements of the wheel draw nothing new.
  const first = Math.floor(scrollTop / rowHeight / 10) * 10;
  const from = Math.max(0, Math.min(first - MARGIN, count - inView - MARGIN));
  const to = Math.min(count, first + inView + 10 + MARGIN);
  return { from, to, above: from * rowHeight, total: count * rowHeight };
}
