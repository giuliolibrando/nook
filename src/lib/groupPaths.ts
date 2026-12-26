import type { GroupDto } from "./types";

/** The path of each group, by its id: two groups may have the same name. */
export function groupPaths(groups: GroupDto[]): Map<string, string> {
  const byId = new Map(groups.map((g) => [g.id, g]));
  const paths = new Map<string, string>();
  const resolve = (id: string): string => {
    const known = paths.get(id);
    if (known !== undefined) return known;
    const g = byId.get(id);
    if (!g) return "";
    const path = g.parent_id ? `${resolve(g.parent_id)}/${g.name}` : g.name;
    paths.set(id, path);
    return path;
  };
  for (const g of groups) resolve(g.id);
  return paths;
}

/** The groups as choices for a menu, by path, without `own` and those inside it. */
export function groupChoices(groups: GroupDto[], own?: string | null): [id: string, path: string][] {
  const left = new Set<string | null>(own ? [own] : []);
  for (let before = -1; before !== left.size; ) {
    before = left.size;
    for (const g of groups) if (left.has(g.parent_id)) left.add(g.id);
  }
  return [...groupPaths(groups)]
    .filter(([id]) => !left.has(id))
    .sort((a, b) => a[1].localeCompare(b[1]));
}
