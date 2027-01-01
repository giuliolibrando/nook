import { tr } from "./i18n.svelte";
import type { KeybindingGroupDto } from "./types";

export type SectionId =
  | "general"
  | "terminal"
  | "logging"
  | "network"
  | "secrets"
  | "monitoring"
  | "shortcuts"
  | "sync"
  | "backup"
  | "about";

/** A row of the settings, or a card that has no named rows. */
export interface SettingEntry {
  section: SectionId;
  /** Title of the card, in English. */
  card: string;
  /** Title of the row, in English; the title of the card for a whole card. */
  label: string;
  /** Other words that find it: its description and common synonyms. */
  words: string;
  /** The group of shortcuts to open to see it. */
  shortcutGroup?: string;
}

export const SECTION_LABELS: Record<SectionId, string> = {
  general: "General & Appearance",
  terminal: "Terminal & Shell",
  logging: "Logging & Diagnostics",
  network: "Network & Clients",
  secrets: "Secrets & SSH Agent",
  monitoring: "Monitoring",
  shortcuts: "Shortcuts",
  sync: "Sync",
  backup: "Backup & Restore",
  about: "About & Updates",
};

export const SECTION_IDS = Object.keys(SECTION_LABELS) as SectionId[];

type Row = [label: string, words: string];

function card(section: SectionId, title: string, rows: Row[]): SettingEntry[] {
  return rows.map(([label, words]) => ({ section, card: title, label, words }));
}

/**
 * Only the open section is drawn, so the search cannot read the pages.
 * `settingsSearch.test.ts` fails when a row of the pages is missing here.
 */
export const SETTING_ENTRIES: SettingEntry[] = [
  ...card("general", "Language", [["Language", "translation english italian locale"]]),
  ...card("general", "Theme", [
    ["Theme", "appearance light dark slate system mode color scheme"],
    ["Accent color", "primary colour for buttons, highlights, and interactive elements"],
    ["Compact interface", "reduce header bar, tab bar, and toolbar height denser layout size"],
  ]),
  ...card("general", "Sidebar Layout", [
    ["Sidebar width", "width of the connection sidebar in pixels"],
    ["Sidebar row spacing", "vertical space above and below each connection row margin"],
    ["Sidebar text size", "font small medium large"],
  ]),
  ...card("general", "Environment Labels", [
    ["Show as", "environment production staging development label full name short letter bar hidden"],
    ["Label colors & environments", "production staging development color colour add rename delete order protected lock"],
  ]),
  ...card("general", "Tabs & Startup", [
    ["Double-click always opens new session", "start a second session instead of focusing an already-open tab"],
    ["Show directional tab-close items", "add close to the left and close to the right to the tab menu"],
    ["Auto-hide sidebar on connect", "collapse the sidebar when opening a session and reveal it when all close"],
    ["On startup", "action to perform when the application starts launch"],
    ["Show Welcome tab", "display when no session opens at startup"],
    ["Session Restore", "reopen previous connections on startup"],
  ]),
  ...card("general", "Workspaces", [
    ["Show monitoring bar", "display the live cpu, ram, and load bar inside workspace split panes"],
    ["Hide sidebar when a workspace opens", "give the whole window to its panes toggle sidebar"],
  ]),
  ...card("general", "Sharing", [
    ["Allow sharing", "let terminals be shared with people or ai assistants stops every share"],
    ["Share with people", "person other people watch a terminal in their browser link"],
    ["Share with AI (MCP)", "sharing let an assistant reach the terminals you share stops every share and closes the connection"],
    ["Give AI access to all connections", "mcp assistant agent see and open every saved connection read every terminal automatically"],
  ]),

  ...card("terminal", "Font & Colors", [
    ["Family", "typeface monospace"],
    ["Size", "text"],
    ["Theme", "colours palette scheme dark light"],
  ]),
  ...card("terminal", "Cursor & Scrollback", [
    ["Shape", "block ibeam underline"],
    ["Blink", "blinking"],
    ["History", "number of lines to keep buffer"],
  ]),
  ...card("terminal", "Interaction & Session", [
    ["Copy on select", "automatically copy selected text to clipboard selection"],
    ["Right-click pastes", "paste the clipboard instead of showing the menu"],
    ["Confirm multi-line paste", "multiline show a preview and ask before pasting text that spans multiple lines"],
    ["Close tab on clean exit", "automatically close when the session exits normally"],
    ["Option as Meta key", "alt send escape prefix instead of composed characters vim emacs"],
  ]),
  ...card("terminal", "Local Shell", [["Command", "bash zsh fish program"]]),
  ...card("terminal", "Screenshots", [
    ["Screenshot directory", "folder path leave empty to save on desktop"],
    ["Preview after taking", "show the screenshot to copy or delete it popup clipboard"],
  ]),

  ...card("logging", "Session Logging", [
    ["Enable session logging", "record terminal activity to log files"],
    ["Log directory", "folder path relative to config dir or absolute"],
    ["Retention (days)", "automatically remove session logs older than this"],
    ["Log timestamps", "prepend iso time to session log lines"],
  ]),
  ...card("logging", "Highlight Rules", [
    ["Highlight Rules", "add your own regex pattern colour"],
    ["Highlight ERROR, WARNING, CRITICAL and FATAL", "built-in rules that colour common log levels"],
  ]),
  ...card("logging", "Diagnostics", [["Diagnostics", "debug rust_log config dir command"]]),

  ...card("network", "Network", [
    ["Global Jump Host", "bastion proxy reach every inheriting connection through this one"],
    ["Global ProxyJump", "jump bastion proxy configuration string or ssh directive"],
  ]),
  ...card("network", "Pre-Connect Checks", [
    ["Pre-connect TCP port check", "verify target host reachability before spawning remote clients"],
    ["Port check timeout (seconds)", "maximum time to wait for the tcp probe before failing"],
  ]),
  ...card("network", "Core Clients", [
    ["Core Clients", "tools binaries detected installed ssh rdp freerdp vnc spice virt-viewer telnet sftp mosh waypipe picocom"],
  ]),
  ...card("network", "Container Orchestration", [
    ["Container Orchestration", "tools binaries kubernetes kubectl docker podman"],
  ]),

  ...card("secrets", "Secret Backend", [
    ["Primary Backend", "passwords vault keychain libsecret encrypted file keepass keepassxc kdbx bitwarden vaultwarden 1password onepassword pass passbolt proton"],
    ["Also read from encrypted file", "look for passwords in fallback stores if the primary backend has no match"],
    ["KeePass database (.kdbx)", "keepassxc absolute path to your database file"],
    ["Bitwarden server URL", "vaultwarden self-hosted address"],
    ["Password store directory", "pass defaults to ~/.password-store folder path"],
    ["Session Unlock", "master password or token to unlock the vault"],
    ["Backends & Profiles", "configure multiple vaults bitwarden vaultwarden keepass 1password managers"],
  ]),
  ...card("secrets", "SSH Agent Status", [
    ["Status", "running"],
    ["Socket", "ssh_auth_sock path"],
    ["Controls", "start stop refresh"],
  ]),
  ...card("secrets", "Custom Socket", [
    ["Custom SSH Agent Socket Path", "ssh_auth_sock used by every ssh, sftp, and tunnel session"],
  ]),
  ...card("secrets", "Loaded Keys", [["Loaded Keys", "ssh-add add key fingerprint agent"]]),
  ...card("secrets", "Available Key Files (found in ~/.ssh/)", [
    ["Available Key Files (found in ~/.ssh/)", "id_ed25519 id_rsa private keys"],
  ]),
  ...card("secrets", "App Lock", [
    ["Lock Nook with a password", "security protect screen privacy unlock"],
    ["Lock after", "timeout inactivity idle minutes automatically"],
    ["Password", "app lock change"],
  ]),

  ...card("monitoring", "General", [
    ["Enable monitoring", "global switch for all connections metrics"],
    ["Polling interval", "seconds between metric updates refresh"],
    ["Reset Per-Connection Overrides", "make every connection follow the global switch"],
  ]),
  ...card("monitoring", "Visible Metrics", [
    ["CPU usage", "processor"],
    ["Memory usage", "ram"],
    ["Disk usage", "storage space"],
    ["Network throughput", "traffic bandwidth"],
    ["Load average", "system"],
    ["System information", "distribution, kernel version, uptime"],
  ]),

  ...card("shortcuts", "Sessions", [
    ["Send control shortcuts to the session", "passthrough ctrl keyboard while a terminal or a remote desktop has the focus"],
  ]),
  ...card("shortcuts", "Keybindings", [["Keybindings", "keyboard shortcuts hotkeys customize reset all"]]),

  ...card("sync", "Sync Between Computers", [
    ["Shared folder", "cloud icloud drive dropbox nextcloud syncthing onedrive network share synchronize devices"],
    ["Computer name", "device name shown on the others"],
    ["Preferences", "theme terminal shortcuts same on every computer"],
    ["Sync automatically", "automatic manual by hand on off sync now pause"],
    ["Last sync", "sync now status errors changes backup"],
    ["Turn off sync", "stop disconnect leave folder"],
  ]),
  ...card("sync", "Commands", [
    ["Allow all commands", "trust tasks scripts automatic replies approval"],
  ]),
  ...card("sync", "Passwords", [
    ["Sync passwords", "passphrase encrypted vault keychain between computers"],
  ]),

  ...card("backup", "Archive", [
    [
      "Export or import connections, settings, scripts and history as a ZIP archive",
      "backup restore config directory",
    ],
  ]),
  ...card("backup", "Danger Zone", [
    ["Reset all preferences to factory defaults", "clear restore appearance"],
  ]),

  ...card("about", "App Update", [
    ["App Update", "check for updates now version upgrade download"],
    ["Check for updates on startup", "automatic version"],
    ["Release Channel:", "stable beta"],
  ]),
  ...card("about", "Release Notes", [["Release Notes", "changelog what's new version"]]),
  ...card("about", "Credits", [["Credits", "license github documentation authors"]]),
];

function shortcutEntries(groups: KeybindingGroupDto[]): SettingEntry[] {
  return groups.flatMap((group) =>
    group.items.map((item) => ({
      section: "shortcuts" as const,
      card: group.label,
      label: item.label,
      words: "",
      shortcutGroup: group.id,
    })),
  );
}

function wordsOf(text: string): string[] {
  return text
    .toLowerCase()
    .split(/[^\p{L}\p{N}]+/u)
    .filter(Boolean);
}

/** Chinese and Japanese put no spaces between words, so a word can start anywhere. */
const UNSPACED = /[\p{Script=Han}\p{Script=Hiragana}\p{Script=Katakana}]/u;

export interface SectionMatch {
  id: SectionId;
  label: string;
  entries: SettingEntry[];
}

/** Every typed word must start a word of the entry, so that "ai" does not find "available". */
export function searchSettings(query: string, groups: KeybindingGroupDto[]): SectionMatch[] {
  const terms = wordsOf(query);
  const entries = terms.length ? [...SETTING_ENTRIES, ...shortcutEntries(groups)] : [];
  return SECTION_IDS.map((id) => {
    const label = tr(SECTION_LABELS[id]);
    const matches = (text: string): boolean => {
      const words = wordsOf(text);
      return terms.every((t) => words.some((w) => (UNSPACED.test(t) ? w.includes(t) : w.startsWith(t))));
    };
    return {
      id,
      label,
      named: matches(`${label} ${SECTION_LABELS[id]}`),
      entries: entries.filter(
        (e) =>
          e.section === id &&
          // The English words find it in every language.
          matches([e.label, e.card, e.words].flatMap((text) => [text, tr(text)]).join(" ")),
      ),
    };
  })
    .filter((s) => terms.length === 0 || s.named || s.entries.length > 0)
    .map(({ id, label, entries: found }) => ({ id, label, entries: found }));
}

/** Splits a label so that the typed words can be shown in bold. */
export function markMatches(label: string, query: string): { text: string; hit: boolean }[] {
  const terms = wordsOf(query).sort((a, b) => b.length - a.length);
  if (!terms.length) return [{ text: label, hit: false }];
  // The words hold only letters and digits: nothing to escape in the pattern.
  const starts = terms.map((t) => (UNSPACED.test(t) ? t : `(?<![\\p{L}\\p{N}])${t}`));
  const pattern = new RegExp(`(${starts.join("|")})`, "giu");
  return label
    .split(pattern)
    .map((text, i) => ({ text, hit: i % 2 === 1 }))
    .filter((part) => part.text !== "");
}

const TITLES = ".s-meta strong, .primary-label, .pref-label, .kb-item-label";
const CARD_TITLES = ".s-card-title, .danger-title, .kb-group-text strong";

function titled(root: HTMLElement, selector: string, source: string): HTMLElement | null {
  const title = tr(source);
  const text = (el: Element): string => (el.textContent ?? "").replace(/\s+/g, " ").trim();
  const all = [...root.querySelectorAll<HTMLElement>(selector)];
  return (
    all.find((el) => text(el) === title) ??
    // The release notes carry the version after their title.
    all.find((el) => text(el).startsWith(`${title} (`)) ??
    null
  );
}

/** The row of an entry in the open section, or null while it is not drawn. */
export function findEntryRow(root: HTMLElement, entry: SettingEntry): HTMLElement | null {
  const title = titled(root, entry.label === entry.card ? `${TITLES}, ${CARD_TITLES}` : TITLES, entry.label);
  return (
    title?.closest<HTMLElement>(
      ".s-row, .danger-row, .kb-item, .update-pref-row, .channel-row, .s-card",
    ) ?? title
  );
}

/** The card of an entry: some rows exist only with a given choice. */
export function findEntryCard(root: HTMLElement, entry: SettingEntry): HTMLElement | null {
  const title = titled(root, CARD_TITLES, entry.card);
  return title?.closest<HTMLElement>(".kb-group, .s-card, .danger-card") ?? title;
}
