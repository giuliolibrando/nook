/// <reference types="vite/client" />

/**
 * Translations of the interface.
 *
 * The English text is the key, so the code stays readable and a missing text falls back to
 * English. A language is one file of `src/locales`; `i18n.test.ts` fails when a text is missing.
 */

type Plural = Partial<Record<Intl.LDMLPluralRule, string>>;

interface Catalog {
  /** The language in its own words, for the settings. */
  name: string;
  ui: Record<string, string | Plural>;
  /** Messages of the backend, with `{}` where it puts a value. */
  backend: Record<string, string>;
}

export type Values = Record<string, string | number | null | undefined>;

const CACHE_KEY = "nook.locale";
export const SYSTEM_LANGUAGE = "system";

const idOf = (path: string): string => path.replace(/^.*\/|\.json$/g, "");

/** How to get each language: only the one in use is read. */
const loaders: Record<string, () => Promise<Catalog>> = Object.fromEntries(
  Object.entries(import.meta.glob<Catalog>("../locales/*.json", { import: "default" })).map(
    ([path, load]) => [idOf(path), load],
  ),
);

const catalogs: Record<string, Catalog> = {};

/** Written here as well, so that the settings can list them without reading every language. */
export const LANGUAGES: { id: string; name: string }[] = [
  { id: "en", name: "English" },
  { id: "de", name: "Deutsch" },
  { id: "es", name: "Español" },
  { id: "fr", name: "Français" },
  { id: "it", name: "Italiano" },
  { id: "ru", name: "Русский" },
  { id: "ja", name: "日本語" },
  { id: "zh", name: "简体中文" },
].sort((a, b) => (a.id === "en" ? -1 : b.id === "en" ? 1 : a.name.localeCompare(b.name)));

async function load(id: string): Promise<void> {
  if (!catalogs[id] && loaders[id]) catalogs[id] = await loaders[id]();
}

function known(tag: string): string | null {
  const wanted = tag.replace("_", "-").toLowerCase();
  const ids = LANGUAGES.map((l) => l.id);
  return (
    ids.find((id) => id.toLowerCase() === wanted) ??
    ids.find((id) => id.toLowerCase() === wanted.split("-")[0]) ??
    null
  );
}

function systemTags(): readonly string[] {
  return typeof navigator === "undefined" ? [] : navigator.languages;
}

/** The language to show for a value of the settings. */
export function resolveLanguage(setting: string, tags = systemTags()): string {
  if (setting && setting !== SYSTEM_LANGUAGE) return known(setting) ?? "en";
  // The first language of the system that Nook speaks.
  for (const tag of tags) {
    const id = known(tag);
    if (id) return id;
  }
  return "en";
}

function cachedSetting(): string {
  try {
    return localStorage.getItem(CACHE_KEY) ?? SYSTEM_LANGUAGE;
  } catch {
    return SYSTEM_LANGUAGE;
  }
}

let locale = $state("en");
/** The language asked for last: one that arrives later than a newer one is not shown. */
let wanted = "en";

export function currentLanguage(): string {
  return locale;
}

/** Shows the language of the last run: the settings arrive after the first paint. */
export async function startLanguage(): Promise<void> {
  await show(resolveLanguage(cachedSetting()));
}

/** Changes the language, at once when it has been in use before. */
export async function setLanguage(setting: string): Promise<void> {
  try {
    localStorage.setItem(CACHE_KEY, setting || SYSTEM_LANGUAGE);
  } catch {
    // Without storage the language is known once the settings are loaded.
  }
  await show(resolveLanguage(setting));
}

async function show(id: string): Promise<void> {
  wanted = id;
  if (id !== "en" && !catalogs[id]) await load(id);
  if (wanted !== id) return;
  locale = id;
  if (typeof document !== "undefined") {
    // The same characters are drawn in another way in Japanese: say which ones these are.
    document.documentElement.lang = locale === "zh" ? "zh-Hans" : locale;
  }
}

/** The texts of the native menu of macOS (`app_menu.rs`). */
const MENU_TEXTS = [
  "About {name}",
  "Services",
  "Hide {name}",
  "Hide Others",
  "Show All",
  "Quit {name}",
  "File",
  "New Connection…",
  "Quick Connect…",
  "New Local Shell",
  "Import Connections…",
  "Close Tab",
  "Edit",
  "Undo",
  "Redo",
  "Cut",
  "Copy",
  "Paste",
  "Select All",
  "View",
  "Toggle Full Screen",
  "Window",
  "Minimize",
  "Zoom",
  "Close Window",
  "Help",
];

export function menuTexts(): Record<string, string> {
  return Object.fromEntries(MENU_TEXTS.map((text) => [text, tr(text)]));
}

/** The locale of dates and numbers: the region of the system when it speaks the same language. */
export function formatLocale(): string {
  return systemTags().find((tag) => tag.split("-")[0] === locale.split("-")[0]) ?? locale;
}

function fill(text: string, values?: Values): string {
  if (!values) return text;
  return text.replace(/\{(\w+)\}/g, (whole, name: string) =>
    name in values ? String(values[name] ?? "") : whole,
  );
}

/** Translates a text; `{name}` takes a value. */
export function tr(text: string, values?: Values): string {
  const found = catalogs[locale]?.ui[text];
  return fill(typeof found === "string" ? found : text, values);
}

/** Translates a text that depends on a count, which is its `{n}`. */
export function trn(n: number, one: string, many: string, values?: Values): string {
  const found = catalogs[locale]?.ui[one];
  const forms = typeof found === "object" ? found : undefined;
  const text =
    forms?.[new Intl.PluralRules(locale).select(n)] ?? forms?.other ?? (n === 1 ? one : many);
  return fill(text, { n, ...values });
}

export interface RichPart {
  /** Number of the tag around the text, 0 outside of them. */
  tag: number;
  text: string;
}

/** Translates a text with parts in another style, written `<1>…</1>`. */
export function rich(text: string, values?: Values): RichPart[] {
  return tr(text)
    .split(/(<\d>.*?<\/\d>)/)
    .filter(Boolean)
    .map((piece) => {
      const [, tag, inner] = piece.match(/^<(\d)>(.*)<\/\d>$/) ?? [null, "0", piece];
      // The values are filled in last: one that holds a tag stays text.
      return { tag: Number(tag), text: fill(inner, values) };
    });
}

interface BackendPattern {
  match: RegExp;
  text: string;
}

const backendPatterns = new Map<string, BackendPattern[]>();

function patternsOf(id: string): BackendPattern[] {
  let patterns = backendPatterns.get(id);
  if (!patterns) {
    patterns = Object.entries(catalogs[id]?.backend ?? {})
      // The most specific first: the one with more fixed text.
      .sort(([a], [b]) => b.replaceAll("{}", "").length - a.replaceAll("{}", "").length)
      .map(([source, text]) => ({
        match: new RegExp(
          `^${source
            .split("{}")
            .map((s) => s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&"))
            .join("([\\s\\S]*?)")}$`,
        ),
        text,
      }));
    backendPatterns.set(id, patterns);
  }
  return patterns;
}

/**
 * Translates a message that the backend composed in English. The values inside it may be messages
 * too. What is not known, such as the output of `ssh`, stays as it is.
 */
export function trBackend(message: string): string {
  if (!message || !catalogs[locale]) return message;
  for (const { match, text } of patternsOf(locale)) {
    const found = message.match(match);
    if (!found) continue;
    let next = 0;
    // `{}` takes the values in order, `{2}` a given one.
    return text.replace(/\{(\d*)\}/g, (_, index: string) =>
      trBackend(found[index ? Number(index) : ++next] ?? ""),
    );
  }
  // An explanation, with the output of the program it is about.
  const [, reason, output] = message.match(/^([^(]+) (\([\s\S]*\))$/) ?? [];
  const translated = reason && trBackend(reason);
  return translated && translated !== reason ? `${translated} ${output}` : message;
}

/** An error of the backend: `message` for the user, `source` as the backend wrote it. */
export class BackendError extends Error {
  constructor(
    message: string,
    readonly source: string,
  ) {
    super(message);
  }
}
