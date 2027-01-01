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

/** A short name for a new environment that the user gives none: "TEST" for "Testing". */
export function suggestedShortName(environment: string): string {
  const tag = environmentTag(environment);
  if (tag !== environment) return tag;
  const word = environment.split(/[\s_-]+/).find(Boolean) ?? "";
  return Array.from(word.toUpperCase()).slice(0, 4).join("");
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

/** The colors that the dialog of an environment offers, in the order of the rainbow. */
export const ENVIRONMENT_SWATCHES = [
  { hex: "#ef4444", get name() { return tr("Red"); } },
  { hex: "#f97316", get name() { return tr("Orange"); } },
  { hex: "#facc15", get name() { return tr("Yellow"); } },
  { hex: "#22c55e", get name() { return tr("Green"); } },
  { hex: "#2f6df6", get name() { return tr("Blue"); } },
  { hex: "#7c3aed", get name() { return tr("Purple"); } },
  { hex: "#d946ef", get name() { return tr("Magenta"); } },
  { hex: "#22c7e8", get name() { return tr("Cyan"); } },
] as const;

/** For new environments: first the swatches that are not like production, staging or development, then others. */
const NEW_COLORS = ["#2f6df6", "#7c3aed", "#d946ef", "#22c7e8", "#facc15", "#64748b", "#0d9488", "#9a5b4e", "#65a30d", "#db2777"];

/** The first color that no environment of `list` has or, when all are taken, the one that the fewest have. */
export function freeEnvironmentColor(list: EnvironmentEntry[]): string {
  const taken = list.map((entry) => environmentColor(entry.name, list));
  const times = (color: string): number => taken.filter((t) => t === color).length;
  return NEW_COLORS.reduce((best, color) => (times(color) < times(best) ? color : best));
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
