import faCatalog from "./faCatalog.json";

export type IconCategory = "icons" | "brands" | "emojis";

export interface IconCatalogEntry {
  /** Stored value persisted to `Connection.icon` (e.g. `"fa-solid fa-server"`, `"fa-brands fa-docker"`, or an emoji). */
  id: string;
  /** Short slug for search (e.g. `"server"`, `"docker"`). */
  name: string;
  label: string;
  category: IconCategory;
  /** Pre-joined lowercase search haystack for fast filtering across ~2,000 icons. */
  searchText: string;
  /** Real Font Awesome 7 CSS class (e.g. `"fa-solid fa-server"`). */
  faClass?: string;
  /** Raw emoji character for `category === "emojis"`. */
  emoji?: string;
}

type RawFaTuple = [string, string, string];

const EMOJI_ENTRIES: IconCatalogEntry[] = [
  { id: "🖥️", name: "desktop-emoji", label: "Desktop", category: "emojis", emoji: "🖥️", searchText: "desktop computer monitor screen" },
  { id: "💻", name: "laptop-emoji", label: "Laptop", category: "emojis", emoji: "💻", searchText: "laptop notebook macbook" },
  { id: "🐧", name: "penguin-emoji", label: "Penguin / Linux", category: "emojis", emoji: "🐧", searchText: "penguin linux tux" },
  { id: "🪟", name: "window-emoji", label: "Windows", category: "emojis", emoji: "🪟", searchText: "windows os rdp" },
  { id: "🐳", name: "whale-emoji", label: "Docker Whale", category: "emojis", emoji: "🐳", searchText: "whale docker container" },
  { id: "☸️", name: "k8s-emoji", label: "Kubernetes", category: "emojis", emoji: "☸️", searchText: "kubernetes k8s helm wheel" },
  { id: "🔥", name: "fire-emoji", label: "Production / Firewall", category: "emojis", emoji: "🔥", searchText: "fire prod hot firewall" },
  { id: "⚡", name: "bolt-emoji", label: "Fast / Edge", category: "emojis", emoji: "⚡", searchText: "bolt lightning fast edge" },
  { id: "🔐", name: "lock-emoji", label: "Vault / Secure", category: "emojis", emoji: "🔐", searchText: "lock key vault security" },
  { id: "🌐", name: "globe-emoji", label: "Web / Public", category: "emojis", emoji: "🌐", searchText: "globe web internet public" },
  { id: "🗄️", name: "rack-emoji", label: "Server Rack", category: "emojis", emoji: "🗄️", searchText: "rack server storage nas" },
  { id: "🏠", name: "home-emoji", label: "Homelab", category: "emojis", emoji: "🏠", searchText: "home homelab casa local" },
  { id: "☁️", name: "cloud-emoji", label: "Cloud", category: "emojis", emoji: "☁️", searchText: "cloud vps saas" },
  { id: "📡", name: "satellite-emoji", label: "Router / Gateway", category: "emojis", emoji: "📡", searchText: "router gateway proxy antenna" },
  { id: "🛠️", name: "tools-emoji", label: "Ops / Maintenance", category: "emojis", emoji: "🛠️", searchText: "tools ops devops maintenance" },
  { id: "🚀", name: "rocket-emoji", label: "Deploy / Launch", category: "emojis", emoji: "🚀", searchText: "rocket deploy launch prod" },
  { id: "🛡️", name: "shield-emoji", label: "Security / VPN", category: "emojis", emoji: "🛡️", searchText: "shield vpn firewall zerotrust" },
  { id: "📦", name: "box-emoji", label: "Container / Package", category: "emojis", emoji: "📦", searchText: "box container lxc package" },
  { id: "🧪", name: "lab-emoji", label: "Staging / Test", category: "emojis", emoji: "🧪", searchText: "staging test lab sandbox" },
  { id: "🍓", name: "pi-emoji", label: "Raspberry Pi", category: "emojis", emoji: "🍓", searchText: "raspberry pi arm sbc" },
  { id: "🤖", name: "bot-emoji", label: "Automation / AI", category: "emojis", emoji: "🤖", searchText: "robot bot ai automation" },
  { id: "📊", name: "metrics-emoji", label: "Monitoring / Metrics", category: "emojis", emoji: "📊", searchText: "metrics monitoring grafana prometheus" },
];

const SOLID_ENTRIES: IconCatalogEntry[] = (faCatalog.solid as RawFaTuple[]).map(
  ([name, label, terms]) => {
    const faClass = `fa-solid fa-${name}`;
    return {
      id: faClass,
      name,
      label,
      category: "icons",
      faClass,
      searchText: `${name} ${label} ${terms}`.toLowerCase(),
    };
  },
);

const BRAND_ENTRIES: IconCatalogEntry[] = (faCatalog.brands as RawFaTuple[]).map(
  ([name, label, terms]) => {
    const faClass = `fa-brands fa-${name}`;
    return {
      id: faClass,
      name,
      label,
      category: "brands",
      faClass,
      searchText: `${name} ${label} ${terms}`.toLowerCase(),
    };
  },
);

export const FA_SOLID_CATALOG: IconCatalogEntry[] = SOLID_ENTRIES;
export const FA_BRAND_CATALOG: IconCatalogEntry[] = BRAND_ENTRIES;
export const EMOJI_CATALOG: IconCatalogEntry[] = EMOJI_ENTRIES;

/** Complete catalog: all 1,422 FA Solid + 572 FA Brands + curated Emojis. */
export const ICON_CATALOG: IconCatalogEntry[] = [
  ...SOLID_ENTRIES,
  ...BRAND_ENTRIES,
  ...EMOJI_ENTRIES,
];

const POPULAR_IDS = [
  "fa-solid fa-server",
  "fa-solid fa-terminal",
  "fa-solid fa-desktop",
  "fa-solid fa-cloud",
  "fa-brands fa-linux",
  "fa-brands fa-ubuntu",
  "fa-brands fa-docker",
  "fa-brands fa-aws",
  "fa-brands fa-windows",
  "fa-brands fa-apple",
  "fa-solid fa-database",
  "fa-solid fa-cube",
  "fa-solid fa-shield-halved",
  "fa-solid fa-lock",
  "fa-solid fa-globe",
  "fa-solid fa-bolt",
  "fa-brands fa-raspberry-pi",
  "fa-brands fa-github",
];

const ENTRY_BY_ID = new Map<string, IconCatalogEntry>(
  ICON_CATALOG.map((e) => [e.id.toLowerCase(), e]),
);

/** Map short name (e.g. `"docker"`, `"server"`, `"linux"`) to its Font Awesome class. */
const FA_BY_SHORT_NAME = new Map<string, string>();
for (const entry of BRAND_ENTRIES) {
  if (entry.faClass) FA_BY_SHORT_NAME.set(entry.name, entry.faClass);
}
for (const entry of SOLID_ENTRIES) {
  // Prefer solid unless already mapped as a well-known brand (e.g. docker, linux, aws, apple, windows)
  if (entry.faClass && !FA_BY_SHORT_NAME.has(entry.name)) {
    FA_BY_SHORT_NAME.set(entry.name, entry.faClass);
  }
}

export const POPULAR_ICONS: IconCatalogEntry[] = POPULAR_IDS.map((id) =>
  ENTRY_BY_ID.get(id),
).filter((e): e is IconCatalogEntry => e !== undefined);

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

export function getCatalogEntry(id: string): IconCatalogEntry | undefined {
  return ENTRY_BY_ID.get(id.toLowerCase());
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
