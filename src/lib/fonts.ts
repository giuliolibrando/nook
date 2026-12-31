/**
 * The list of font families without the ones that are missing at its start, so that a family
 * that exists comes first. `widthOf` gives the width of a sample text in a CSS font family.
 */
export function installedFirst(list: string, widthOf: (family: string) => number): string {
  const families = list.split(",").map((family) => family.trim());
  const generic = families.at(-1) ?? "sans-serif";
  // A missing family shows in the one after it, so that one has to look different.
  const other = generic === "monospace" ? "sans-serif" : "monospace";
  const missing = widthOf(other);
  const first = families.findIndex(
    (family) => family === generic || widthOf(`${family}, ${other}`) !== missing,
  );
  return families.slice(Math.max(first, 0)).join(", ");
}

/**
 * On Linux the web page looks for each missing family again for every size and weight of text,
 * about 50 ms each time: half a second at the start of the program. Here it happens once.
 */
export function skipMissingFonts(): void {
  if (!/Linux/.test(navigator.userAgent)) return;
  const canvas = document.createElement("canvas").getContext("2d");
  if (!canvas) return;
  const widthOf = (family: string) => {
    canvas.font = `40px ${family}`;
    return canvas.measureText("mmmlliW").width;
  };
  const root = document.documentElement;
  const style = getComputedStyle(root);
  for (const name of ["--font-sans", "--font-mono"]) {
    const list = style.getPropertyValue(name);
    if (list) root.style.setProperty(name, installedFirst(list, widthOf));
  }
}
