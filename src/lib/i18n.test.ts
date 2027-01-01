import { afterEach, describe, expect, it } from "vitest";
import {
  LANGUAGES,
  menuTexts,
  resolveLanguage,
  rich,
  setLanguage,
  tr,
  trBackend,
  trn,
} from "./i18n.svelte";
import { SECTION_LABELS, SETTING_ENTRIES } from "./settingsSearch";
import { DEFAULT_KEYBINDINGS } from "./shortcuts";

interface Catalog {
  name: string;
  ui: Record<string, string | Record<string, string>>;
  backend: Record<string, string>;
}

const catalogs = Object.entries(
  import.meta.glob<Catalog>("../locales/*.json", { eager: true, import: "default" }),
);
const pages = import.meta.glob<string>(["../**/*.svelte", "../**/*.ts", "!../**/*.test.ts"], {
  eager: true,
  query: "?raw",
  import: "default",
});
const backend = import.meta.glob<string>(
  ["../../src-tauri/src/**/*.rs", "!../../src-tauri/src/**/*_tests.rs"],
  { eager: true, query: "?raw", import: "default" },
);

/** The parts of the engine whose errors reach the user as they are. */
const engine = import.meta.glob<string>(
  "../../crates/rustconn-core/src/{embedded_client_error,rdp_client/failure,rdp_client/client/session,rdp_client/client/connection,vnc_client/client,host_check,dynamic_folder,docker,mesh,proxmox,kubernetes,models/dynamic_folder,models/history,import/csv_import,import/ssh_config,import/update}.rs",
  { eager: true, query: "?raw", import: "default" },
);

const STRING = String.raw`"(?:[^"\\]|\\.)*"`;

/** Texts that the interface passes to `tr` from data. */
const FROM_DATA = [
  ...Object.values(SECTION_LABELS),
  ...SETTING_ENTRIES.flatMap((e) => [e.card, e.label, e.words]),
  ...DEFAULT_KEYBINDINGS.flatMap((g) => [g.label, g.subtitle, ...g.items.map((i) => i.label)]),
  ...Object.keys(menuTexts()),
  "Follow System",
  "Dark",
  "Light",
];

function usedTexts(): { single: Set<string>; counted: Set<string> } {
  const single = new Set(FROM_DATA);
  const counted = new Set<string>();
  for (const [path, source] of Object.entries(pages)) {
    if (path.endsWith("i18n.svelte.ts")) continue;
    // What a condition compares with is not a text: `side === "local" ? "Here" : "There"`.
    const code = source.replace(new RegExp(String.raw`([!=]==) ${STRING}`, "g"), "$1 0");
    for (const call of code.matchAll(new RegExp(String.raw`\b(?:tr|rich)\(([^"()]*(?:\?|:)?\s*${STRING}(?:\s*:\s*${STRING})?)`, "g"))) {
      for (const [text] of call[1].matchAll(new RegExp(STRING, "g"))) single.add(JSON.parse(text));
    }
    for (const call of source.matchAll(
      new RegExp(String.raw`\btrn\(\s*[^"]*?,\s*(${STRING}),\s*${STRING}`, "g"),
    )) {
      counted.add(JSON.parse(call[1]));
    }
  }
  return { single, counted };
}

/** The string literals of a Rust source, up to its tests, with `{}` for every value. */
function rustStrings(source: string): { text: string; before: string; after: string }[] {
  const tests = source.search(/#\[cfg\(test\)\]\nmod \w+ \{/);
  const code = tests < 0 ? source : source.slice(0, tests);
  const token =
    /\/\/.*|\/\*[\s\S]*?\*\/|\bb?r(#*)"[\s\S]*?"\1|'(?:\\(?:x..|u\{\w+\}|.)|[^'\\])'|"((?:[^"\\]|\\[\s\S])*)"/g;
  return [...code.matchAll(token)]
    .filter((m) => m[2] !== undefined)
    .map((m) => ({
      text: m[2]
        .replace(/\\\n\s*/g, "")
        .replace(/\\n/g, "\n")
        .replace(/\\(["'\\])/g, "$1")
        .replace(/(?<!\{)\{[^{}]*\}/g, "{}")
        .replaceAll("{{", "{")
        .replaceAll("}}", "}"),
      before: code.slice(Math.max(0, m.index - 60), m.index),
      after: code.slice(m.index + m[0].length, m.index + m[0].length + 30),
    }));
}

/** What the functions of the engine that explain a failure tell the user, and its folder errors. */
function engineErrors(): string[] {
  return Object.values(engine).flatMap((source) => {
    const explained = [...source.matchAll(/\npub fn explain_\w+[\s\S]*?\n\}\n/g)].flatMap(([body]) =>
      rustStrings(body).filter((s) => /format!\(\s*$/.test(s.before) || /^\s*\.to_string\(\)/.test(s.after)),
    );
    const declared = rustStrings(source).filter((s) => /#\[error\($/.test(s.before));
    const ofDesktops = rustStrings(source).filter((s) => /(Rdp|Vnc)ClientError::\w+\(\s*(format!\(\s*)?$/.test(s.before));
    return [...explained, ...declared, ...ofDesktops].map((s) => s.text).filter((t) => t.replaceAll("{}", "").trim().includes(" "));
  });
}

/** Errors that hold no words to translate, or that only an assistant or a developer reads. */
const NOT_TRANSLATED = [
  /^[^a-z]*$/i,
  /lock poisoned/,
  /^\{\} sh -c|^-J /,
  /shared terminal|^Terminal (is not|')/,
  /prompt user for approval/,
  // What `nook mcp` tells the assistant.
  /^`\w+` is |^There is no tool named|to another question$|turned off in its settings$|^Could not talk to Nook|^The user has just refused|^Approval request timed out/,
  /^No connection with a terminal|its id$|^The connection was not opened$|^The connections could not be read: \{\}$|^Command denied by user$|^The user did not allow it$/,
  /^Nook is (still )?opening|^Could not ask the window|^The session ended as soon as it was opened$/,
  // `desktop_errors.rs` says it in other words, or only a developer can use it.
  /^IronRDP |^Failed to connect to \{\}: |^Unsupported security type/,
  // The SPICE viewer is another program.
  /^Native SPICE|^USB redirection error|^Shared folder error/,
  /panicked|event bridge|command channel|PTY (input|reader) thread/,
];

const holes = (text: string): string[] =>
  (text.match(/\{\w+\}|<\/?\d>/g) ?? []).filter((hole) => hole !== "{n}").sort();

afterEach(() => setLanguage("en"));

describe("translations", () => {
  const used = usedTexts();

  it.each(catalogs)("%s has every text of the interface, and no others", (_, { ui }) => {
    const texts = Object.keys(ui);
    expect([...used.single].filter((t) => typeof ui[t] !== "string")).toEqual([]);
    expect([...used.counted].filter((t) => typeof ui[t] !== "object")).toEqual([]);
    expect(texts.filter((t) => !used.single.has(t) && !used.counted.has(t))).toEqual([]);
  });

  it.each(catalogs)("%s keeps the values and the tags of the texts", (_, { ui }) => {
    const wrong = Object.entries(ui).flatMap(([source, target]) =>
      (typeof target === "string" ? [target] : Object.values(target)).filter(
        (text) => !text.trim() || holes(text).join() !== holes(source).join(),
      ),
    );
    expect(wrong).toEqual([]);
  });

  it.each(catalogs)("%s has every error of the backend, and no others", (_, catalog) => {
    const strings = Object.values(backend).flatMap(rustStrings);
    const errors = strings
      .filter((s) => /(Err\(|\|\w*\| \{?|ok_or\(|refused\()\s*(format!\(\s*)?$/.test(s.before))
      .map((s) => s.text)
      .filter((t) => t.replaceAll("{}", "").trim().includes(" "));
    const texts = new Set([...strings, ...Object.values(engine).flatMap(rustStrings)].map((s) => s.text));
    const needed = new Set(
      [...errors, ...engineErrors()].filter((t) => !NOT_TRANSLATED.some((pattern) => pattern.test(t))),
    );
    expect([...needed].filter((t) => !(t in catalog.backend))).toEqual([]);
    expect(Object.keys(catalog.backend).filter((t) => !texts.has(t))).toEqual([]);
    const count = (text: string): number => (text.match(/\{\d*\}/g) ?? []).length;
    expect(Object.entries(catalog.backend).filter(([a, b]) => count(a) !== count(b))).toEqual([]);
  });
});

describe("language", () => {
  it("follows the system when it is not set, and falls back to English", () => {
    expect(resolveLanguage("system", ["it-IT", "en-US"])).toBe("it");
    expect(resolveLanguage("system", ["xx-YY", "it"])).toBe("it");
    expect(resolveLanguage("system", ["xx-YY"])).toBe("en");
    expect(resolveLanguage("en", ["it-IT"])).toBe("en");
    expect(resolveLanguage("it_IT.UTF-8".split(".")[0], [])).toBe("it");
    const files = catalogs.map(([path, { name }]) => ({ id: path.slice(-7, -5), name }));
    expect(LANGUAGES.slice(1)).toEqual(expect.arrayContaining(files));
    expect(LANGUAGES).toHaveLength(files.length + 1);
    expect(resolveLanguage("system", ["zh-Hans-CN"])).toBe("zh");
  });

  it("counts as the language does", async () => {
    await setLanguage("ru");
    expect([1, 3, 5, 21].map((n) => trn(n, "{n} host", "{n} hosts"))).toEqual(["1 хост", "3 хоста", "5 хостов", "21 хост"]);
    await setLanguage("zh");
    expect([1, 5].map((n) => trn(n, "{n} host", "{n} hosts"))).toEqual(["1 台主机", "5 台主机"]);
    expect(document.documentElement.lang).toBe("zh-Hans");
  });

  it("fills in the values, the count and the styled parts", () => {
    expect(tr("Delete connection \"{name}\"?", { name: "a {b}" })).toBe('Delete connection "a {b}"?');
    expect(trn(1, "{n} host", "{n} hosts")).toBe("1 host");
    expect(trn(3, "{n} host", "{n} hosts")).toBe("3 hosts");
    expect(rich("New name for <1>{name}</1>", { name: "<2>x</2>" })).toEqual([
      { tag: 0, text: "New name for " },
      { tag: 1, text: "<2>x</2>" },
    ]);
  });

  it("changes at once, also for the messages of the backend", async () => {
    await setLanguage("it");
    expect(tr("Settings")).toBe("Impostazioni");
    expect(trn(3, "{n} host", "{n} hosts")).toBe("3 host");
    expect(trBackend("Failed to save groups: Failed to open /x: denied")).toBe(
      "Impossibile salvare i gruppi: Impossibile aprire /x: denied",
    );
    expect(trBackend("h refused the login. Set a key or a stored password on this folder, and log in as root or as a user that may use sudo (h: Permission denied)")).toMatch(
      /^h ha rifiutato l'accesso\..* \(h: Permission denied\)$/,
    );
    expect(trBackend("ssh: connect to host x port 22")).toBe("ssh: connect to host x port 22");
    expect(document.documentElement.lang).toBe("it");
  });
});
