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
