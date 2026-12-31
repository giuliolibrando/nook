/** Text as a search compares it: without capitals and accents, so `citta` finds `Città`. */
export function searchable(text: string): string {
  return text.normalize("NFD").replace(/[\u0300-\u036f\u00ad]/g, "").normalize("NFC").toLowerCase();
}

/**
 * The items that have every word of the query, the best first: those whose first text is the query,
 * then those where it starts with it, has a word that does, or contains it, then the others.
 */
export function bestMatches<T>(items: T[], query: string, texts: (item: T) => string[], limit: number): T[] {
  const wanted = searchable(query.trim());
  if (!wanted) return items.slice(0, limit);
  const words = wanted.split(/\s+/);
  const ranked: T[][] = [[], [], [], [], []];
  for (const item of items) {
    const all = texts(item).map(searchable);
    if (!words.every((word) => all.some((text) => text.includes(word)))) continue;
    const at = all[0].indexOf(wanted);
    const startsWord = at > 0 && /[^\p{L}\p{N}]/u.test(all[0][at - 1]);
    const rank = all[0] === wanted ? 0 : at === 0 ? 1 : startsWord ? 2 : at > 0 ? 3 : 4;
    ranked[rank].push(item);
  }
  return ranked.flat().slice(0, limit);
}
