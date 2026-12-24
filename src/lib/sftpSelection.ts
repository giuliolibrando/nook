/** Rows selected in one pane of the SFTP browser, by path. */
export interface PaneSelection {
  paths: string[];
  /** Row a Shift-click extends from. */
  anchor: string | null;
}

export const NO_SELECTION: PaneSelection = { paths: [], anchor: null };

/** The selection after a click on `clicked`, in a list shown in the order of `shown`. */
export function selectionAfterClick(
  current: PaneSelection,
  shown: string[],
  clicked: string,
  keys: { toggle: boolean; range: boolean },
): PaneSelection {
  const from = current.anchor === null ? -1 : shown.indexOf(current.anchor);
  if (keys.range && from !== -1) {
    const to = shown.indexOf(clicked);
    const range = shown.slice(Math.min(from, to), Math.max(from, to) + 1);
    const kept = keys.toggle ? current.paths.filter((p) => !range.includes(p)) : [];
    return { paths: [...kept, ...range], anchor: current.anchor };
  }
  if (keys.toggle) {
    const paths = current.paths.includes(clicked)
      ? current.paths.filter((p) => p !== clicked)
      : [...current.paths, clicked];
    return { paths, anchor: clicked };
  }
  return { paths: [clicked], anchor: clicked };
}
