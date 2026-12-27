import { tr } from "./i18n.svelte";
import type { GroupDto } from "./types";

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

/** What fits next to a name. */
export function environmentTag(environment: string): string {
  if (environment === "production") return "PROD";
  if (environment === "staging") return "STAGE";
  if (environment === "development") return "DEV";
  return environment;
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
