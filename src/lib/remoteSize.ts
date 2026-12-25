const MIN_WIDTH = 640;
const MIN_HEIGHT = 480;
const MAX_WIDTH = 4096;
const MAX_HEIGHT = 2160;
/** The longest side asked for when a small pane is scaled up. */
const MAX_SCALED = 4096;

const evenUp = (value: number) => 2 * Math.ceil((value - 1e-6) / 2);

/**
 * The size to ask a remote desktop for, given the pane that shows it. Servers do not go below
 * 640×480: for a smaller pane both sides grow by the same factor, so that the picture has the
 * shape of the pane and no black bars.
 */
export function remoteDesktopSize(paneWidth: number, paneHeight: number): { width: number; height: number } {
  const w = Math.max(1, Math.floor(paneWidth));
  const h = Math.max(1, Math.floor(paneHeight));
  const grow = Math.max(MIN_WIDTH / w, MIN_HEIGHT / h);
  if (grow <= 1) {
    return { width: Math.min(MAX_WIDTH, w) & ~1, height: Math.min(MAX_HEIGHT, h) & ~1 };
  }
  // In a very long pane the longest side stops at the limit, and the bars cannot be avoided.
  const factor = Math.min(grow, MAX_SCALED / Math.max(w, h));
  return {
    width: Math.max(MIN_WIDTH, evenUp(w * factor)),
    height: Math.max(MIN_HEIGHT, evenUp(h * factor)),
  };
}
