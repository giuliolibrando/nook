import faNames from "./faNames.json";

/*
 * What a row with an icon needs. The whole catalog, with the words to look for, is in
 * `iconCatalog.ts` and is read only when the user picks an icon.
 */

/** Map short name (e.g. `"docker"`, `"server"`, `"linux"`) to its Font Awesome class. */
const FA_BY_SHORT_NAME = new Map<string, string>();
// Brands last: a name in both lists (e.g. docker, linux, aws) is the well-known brand.
for (const name of faNames.solid.split(" ")) FA_BY_SHORT_NAME.set(name, `fa-solid fa-${name}`);
for (const name of faNames.brands.split(" ")) FA_BY_SHORT_NAME.set(name, `fa-brands fa-${name}`);

const FA_STYLE_PREFIX_RE = /^(fa-(?:solid|regular|brands)|fas|far|fab)\s+fa-[a-z0-9-]+$/i;
const FA_SINGLE_RE = /^fa-([a-z0-9-]+)$/i;

/**
 * Resolves a stored `Connection.icon` string into a real Font Awesome CSS class if applicable.
 * Supports full classes (`"fa-solid fa-server"`, `"fa-brands fa-docker"`, `"fas fa-key"`),
 * prefixed names (`"fa-docker"`), and plain Font Awesome icon slugs (`"docker"`, `"raspberry-pi"`).
 */
export function resolveFaClass(raw: string | null | undefined): string | null {
  const trimmed = raw?.trim() ?? "";
  if (!trimmed) return null;
  // Ignore emojis / non-ASCII
  if (/[^\x20-\x7E]/.test(trimmed)) return null;
  // Ignore GTK symbolic icon names (e.g. `computer-symbolic`, `network-server-symbolic`)
  if (trimmed.endsWith("-symbolic")) return null;

  if (FA_STYLE_PREFIX_RE.test(trimmed)) {
    return trimmed.toLowerCase();
  }
  const singleMatch = FA_SINGLE_RE.exec(trimmed);
  if (singleMatch) {
    const slug = singleMatch[1].toLowerCase();
    return FA_BY_SHORT_NAME.get(slug) ?? `fa-solid fa-${slug}`;
  }
  return FA_BY_SHORT_NAME.get(trimmed.toLowerCase()) ?? null;
}

/** Built-in crisp default SVG paths used when a connection has no custom FA/emoji icon. */
export const DEFAULT_PROTOCOL_SVG: Record<string, string> = {
  server:
    '<rect x="2.2" y="2.8" width="11.6" height="4.4" rx="1" /><rect x="2.2" y="8.8" width="11.6" height="4.4" rx="1" /><circle cx="4.5" cy="5" r="0.6" fill="currentColor" stroke="none" /><circle cx="4.5" cy="11" r="0.6" fill="currentColor" stroke="none" />',
  terminal:
    '<rect x="2" y="3" width="12" height="10" rx="1.5" /><path d="M4.8 6.5 6.8 8l-2 1.5M8.2 9.5h2.6" stroke-linecap="round" stroke-linejoin="round" />',
  desktop:
    '<rect x="2" y="2.8" width="12" height="8.5" rx="1.3" /><path d="M5.5 13.5h5M8 11.3v2.2" stroke-linecap="round" />',
  vm: '<rect x="1.5" y="2.2" width="13" height="9.4" rx="1.5" /><path d="M5.4 13.8h5.2M8 11.6v2.2" stroke-linecap="round" /><path d="M4.1 5.1 5.5 8.8 6.9 5.1" stroke-width="1.15" stroke-linecap="round" stroke-linejoin="round" /><path d="M8.6 8.8V5.1l1.6 2.2 1.6-2.2v3.7" stroke-width="1.15" stroke-linecap="round" stroke-linejoin="round" />',
  container:
    '<path d="M8 2.2 13 5v6l-5 2.8L3 11V5l5-2.8Z" stroke-linejoin="round" /><path d="M8 8v5.8M8 8 13 5M8 8 3 5" stroke-linejoin="round" />',
  web: '<circle cx="8" cy="8" r="5.6" /><path d="M2.6 8h10.8M8 2.4c1.8 1.8 1.8 9.4 0 11.2M8 2.4c-1.8 1.8-1.8 9.4 0 11.2" />',
  folder:
    '<path d="M2.2 4.5a1.2 1.2 0 0 1 1.2-1.2h3.1l1.2 1.4h4.9a1.2 1.2 0 0 1 1.2 1.2v5.8a1.2 1.2 0 0 1-1.2 1.2H3.4a1.2 1.2 0 0 1-1.2-1.2V4.5Z" />',
  shield:
    '<path d="M8 2.2 13 4.2v3.6c0 3.1-2.1 5.2-5 6.1-2.9-.9-5-3-5-6.1V4.2L8 2.2Z" stroke-linejoin="round" />',
  disk: '<rect x="2.2" y="4.5" width="11.6" height="7" rx="1.5" /><path d="M2.2 8.8h11.6" /><circle cx="11.2" cy="10.2" r="0.6" fill="currentColor" stroke="none" />',
};
