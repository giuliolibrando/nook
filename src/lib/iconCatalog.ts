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
  { id: "🛡️", name: "shield-emoji", label: "Security / VPN", category: "emojis", emoji: "🛡️", searchText: "shield vpn firewall" },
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

export const POPULAR_ICONS: IconCatalogEntry[] = POPULAR_IDS.map((id) =>
  ENTRY_BY_ID.get(id),
).filter((e): e is IconCatalogEntry => e !== undefined);

export function getCatalogEntry(id: string): IconCatalogEntry | undefined {
  return ENTRY_BY_ID.get(id.toLowerCase());
}
