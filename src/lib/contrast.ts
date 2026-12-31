/** How bright a `#rrggbb` color is, from 0 to 1, or `null` when it is written in another way. */
function luminance(color: string): number | null {
  const parts = /^#([0-9a-f]{2})([0-9a-f]{2})([0-9a-f]{2})/i.exec(color);
  if (!parts) return null;
  const [r, g, b] = parts.slice(1).map((hex) => {
    const c = Number.parseInt(hex, 16) / 255;
    return c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

/** The first of `colors` that stands out on `background`, or else the one that does most. */
export function seenOn(background: string, ...colors: [string, ...string[]]): string {
  const behind = luminance(background);
  if (behind === null) return colors[0];
  const contrast = (color: string): number => {
    const own = luminance(color);
    // Unknown: left as it is.
    if (own === null) return Infinity;
    return (Math.max(own, behind) + 0.05) / (Math.min(own, behind) + 0.05);
  };
  return colors.find((color) => contrast(color) >= 3) ?? colors.reduce((a, b) => (contrast(b) > contrast(a) ? b : a));
}
