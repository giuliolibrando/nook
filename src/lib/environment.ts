import { tr } from "./i18n.svelte";
import type { EnvironmentEntry, GroupDto } from "./types";

/** As stored: one of these three, or a label of the user. */
export const ENVIRONMENTS = ["production", "staging", "development"] as const;

export const MAX_ENVIRONMENT_LENGTH = 24;

const ALIASES: Record<string, string> = {
  production: "production",
  prod: "production",
  prd: "production",
  live: "production",
  staging: "staging",
  stage: "staging",
  development: "development",
  dev: "development",
};

/** The stored form of a label, `null` for none. A known name in the language of Nook counts too. */
export function environmentFrom(label: string | null | undefined): string | null {
  const text = label?.trim() ?? "";
  if (!text) return null;
  const lower = text.toLowerCase();
  if (Object.hasOwn(ALIASES, lower)) return ALIASES[lower];
  return ENVIRONMENTS.find((known) => environmentName(known).toLowerCase() === lower) ?? text;
}

export function environmentName(environment: string): string {
  if (environment === "production") return tr("Production");
  if (environment === "staging") return tr("Staging");
  if (environment === "development") return tr("Development");
  return environment;
}

/** What `list` says of an environment. */
function entryOf(environment: string, list: EnvironmentEntry[]): EnvironmentEntry | undefined {
  const key = environment.toLowerCase();
  return list.find((entry) => entry.name.toLowerCase() === key);
}

/** Whether Nook asks before risky actions there. Production is protected also while it is not in `list`. */
export function isProtected(environment: string, list: EnvironmentEntry[]): boolean {
  return entryOf(environment, list)?.protected ?? environment === "production";
}

/** What fits next to a name. */
export function environmentTag(environment: string, list: EnvironmentEntry[] = []): string {
  const short = entryOf(environment, list)?.short;
  if (short) return short;
  if (environment === "production") return "PROD";
  if (environment === "staging") return "STAGE";
  if (environment === "development") return "DEV";
  return environment;
}

/** The first letter, for where there is room for no more. */
export function environmentLetter(environment: string): string {
  return (Array.from(environment)[0] ?? "").toUpperCase();
}

const COLORS: Record<string, string> = { production: "#c62828", staging: "#d97706", development: "#0f9d58" };

/** For the labels of the user. None is like those above, or the red of an error. */
const OTHER_COLORS = ["#2f6df6", "#a855f7", "#db2777", "#0891b2", "#64748b"];

/** The color of an environment: that of `list`, or else one that is always the same for it. */
export function environmentColor(environment: string, list: EnvironmentEntry[] = []): string {
  const key = environment.toLowerCase();
  const color = entryOf(environment, list)?.color;
  if (color) return color;
  if (Object.hasOwn(COLORS, key)) return COLORS[key];
  const sum = Array.from(key).reduce((total, letter) => (total * 31 + (letter.codePointAt(0) ?? 0)) % 9973, 7);
  return OTHER_COLORS[sum % OTHER_COLORS.length];
}

/** More colors for new environments, once those above are taken. */
const MORE_COLORS = ["#0d9488", "#a16207", "#6366f1", "#9a5b4e", "#65a30d"];

/** The first color that no environment of `list` has or, when all are taken, the one that the fewest have. */
export function freeEnvironmentColor(list: EnvironmentEntry[]): string {
  const taken = list.map((entry) => environmentColor(entry.name, list));
  const times = (color: string): number => taken.filter((t) => t === color).length;
  return [...OTHER_COLORS, ...MORE_COLORS].reduce((best, color) => (times(color) < times(best) ? color : best));
}

/** The environment that each group gives to what is in it: its own, or that of the nearest group above. */
export function groupEnvironments(groups: GroupDto[]): Map<string, string> {
  const byId = new Map(groups.map((group) => [group.id, group]));
  const found = new Map<string, string>();
  for (const { id } of groups) {
    const seen = new Set<string>();
    for (let group = byId.get(id); group && !seen.has(group.id); group = byId.get(group.parent_id ?? "")) {
      seen.add(group.id);
      const environment = found.get(group.id) ?? environmentFrom(group.environment);
      if (environment) {
        found.set(id, environment);
        break;
      }
    }
  }
  return found;
}
