import defaults from "./keybindings.json";
import { tr } from "./i18n.svelte";
import { keyName } from "./keymap";
import type { KeybindingGroupDto, KeybindingItemDto } from "./types";

/** The shortcuts of the app; the backend reads the same file. */
export const DEFAULT_KEYBINDINGS: KeybindingGroupDto[] = defaults.map((group) => ({
  ...group,
  items: group.items.map(({ action, label, accels }) => ({
    action,
    label,
    default_accel: accels,
    current_accel: accels,
    is_overridden: false,
  })),
}));

/** Shortcuts for the connection selected in the sidebar; text fields and terminals keep them. */
export const SELECTED_CONNECTION_ACTIONS: ReadonlySet<string> = new Set([
  "win.edit-connection",
  "win.rename-connection",
  "win.move-to-group",
  "win.duplicate-connection",
]);

/** Shortcuts to go through the tabs; Ctrl+Tab does nothing in a shell, so terminals never keep them. */
export const TAB_ACTIONS: ReadonlySet<string> = new Set(["win.next-tab", "win.prev-tab"]);

/** Names used by GTK for keys that a browser calls differently. */
const KEY_ALIASES: Readonly<Record<string, string>> = {
  comma: ",",
  period: ".",
  slash: "/",
  backslash: "\\",
  semicolon: ";",
  apostrophe: "'",
  minus: "-",
  plus: "+",
  equal: "=",
  grave: "`",
  question: "?",
  percent: "%",
  bracketleft: "[",
  bracketright: "]",
  space: " ",
  return: "enter",
  page_up: "pageup",
  page_down: "pagedown",
  up: "arrowup",
  down: "arrowdown",
  left: "arrowleft",
  right: "arrowright",
};

const MODIFIER_KEYS = new Set(["Control", "Shift", "Alt", "Meta", "AltGraph", "Dead", "Process"]);

interface Accel {
  /** Ctrl, or Cmd on macOS. */
  mod: boolean;
  shift: boolean;
  alt: boolean;
  key: string;
}

function parseAccel(raw: string): Accel | null {
  const mods = Array.from(raw.matchAll(/<([^>]+)>/g), (m) => m[1].toLowerCase());
  const name = raw.replace(/<[^>]+>/g, "").toLowerCase();
  if (!name) return null;
  return {
    mod: mods.some((m) => ["control", "ctrl", "primary", "super", "meta"].includes(m)),
    shift: mods.includes("shift"),
    alt: mods.includes("alt"),
    key: KEY_ALIASES[name] ?? name,
  };
}

function parseAccels(raw: string): Accel[] {
  return raw
    .split("|")
    .map(parseAccel)
    .filter((a): a is Accel => a !== null);
}

const sameAccel = (a: Accel, b: Accel): boolean =>
  a.mod === b.mod && a.shift === b.shift && a.alt === b.alt && a.key === b.key;

/** The key pressed; `null` for a modifier alone and for AltGr, which types characters. */
function accelOf(e: KeyboardEvent, isMac: boolean): Accel | null {
  if (!e.key || MODIFIER_KEYS.has(e.key) || e.getModifierState("AltGraph")) return null;
  let key = keyName(e).toLowerCase();
  // Option changes the character on macOS: the shortcut is the letter printed on the key.
  const letter = /^(?:Key|Digit)(.)$/.exec(e.code)?.[1].toLowerCase();
  if (isMac && e.altKey && letter && !/^[a-z0-9]$/.test(key)) key = letter;
  return { mod: e.ctrlKey || e.metaKey, shift: e.shiftKey, alt: e.altKey, key };
}

/** The accelerator to store for a key press. */
export function recordAccel(e: KeyboardEvent, isMac: boolean): string | null {
  const accel = accelOf(e, isMac);
  if (!accel) return null;
  const name = Object.entries(KEY_ALIASES).find(([, key]) => key === accel.key)?.[0];
  return [
    accel.mod && "<Control>",
    accel.shift && "<Shift>",
    accel.alt && "<Alt>",
    name ?? (accel.key.length === 1 ? accel.key : keyName(e)),
  ]
    .filter(Boolean)
    .join("");
}

/** The action of a key press. What the user has set wins over a default. */
export function matchAction(
  groups: KeybindingGroupDto[],
  e: KeyboardEvent,
  isMac: boolean,
): string | null {
  const pressed = accelOf(e, isMac);
  if (!pressed) return null;
  const hits = groups
    .flatMap((g) => g.items)
    .filter((item) => parseAccels(item.current_accel).some((a) => sameAccel(a, pressed)));
  return (hits.find((item) => item.is_overridden) ?? hits[0])?.action ?? null;
}

/** Why an action cannot get this shortcut; `null` when it can. */
export function accelProblem(
  groups: KeybindingGroupDto[],
  action: string,
  raw: string,
  isMac: boolean,
): string | null {
  const wanted = parseAccels(raw);
  for (const accel of wanted) {
    if (!accel.mod && !/^f\d{1,2}$/.test(accel.key)) {
      return tr("Use a function key, or a combination with {modifier}", { modifier: isMac ? tr("⌘ or Ctrl") : "Ctrl" });
    }
    // Text editing, and the fixed entries of the macOS application menu.
    const reserved = accel.mod && !accel.alt && (isMac ? "acvxzqh" : "acvxz").includes(accel.key);
    if (reserved && accel.key.length === 1 && !accel.shift) {
      return tr("{shortcut} is reserved for the system", { shortcut: formatAccel(raw, isMac) });
    }
  }
  const taken = groups
    .flatMap((g) => g.items)
    .find(
      (item: KeybindingItemDto) =>
        item.action !== action &&
        parseAccels(item.current_accel).some((a) => wanted.some((w) => sameAccel(a, w))),
    );
  return taken ? tr("{shortcut} is already used by \"{label}\"", { shortcut: formatAccel(raw, isMac), label: tr(taken.label) }) : null;
}

/** The first shortcut as shown to the user; empty when there is none. */
export function formatAccel(raw: string, isMac: boolean): string {
  const accel = parseAccels(raw)[0];
  if (!accel) return "";
  const key = accel.key === " " ? tr("Space") : accel.key.charAt(0).toUpperCase() + accel.key.slice(1);
  if (isMac) {
    // macOS keeps Command+Tab for itself.
    const mod = accel.key === "tab" ? "⌃" : "⌘";
    return `${accel.alt ? "⌥" : ""}${accel.shift ? "⇧" : ""}${accel.mod ? mod : ""}${key}`;
  }
  return `${accel.mod ? "Ctrl+" : ""}${accel.alt ? "Alt+" : ""}${accel.shift ? "Shift+" : ""}${key}`;
}

/** Alt+F4 on Windows, that a page must leave alone for the window to close. */
function closesWindow(e: KeyboardEvent): boolean {
  return e.altKey && !e.ctrlKey && !e.shiftKey && !e.metaKey && e.key === "F4";
}

/** Whether a terminal leaves a key press alone, whatever the user has chosen for the shortcuts. */
export function neverForTerminal(e: KeyboardEvent, action: string | null, platform: string): boolean {
  return (action !== null && TAB_ACTIONS.has(action)) || (platform === "windows" && closesWindow(e));
}
