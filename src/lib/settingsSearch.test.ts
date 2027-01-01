import settingsView from "../components/SettingsView.svelte?raw";
import settingsClientsTools from "../components/settings/SettingsClientsTools.svelte?raw";
import settingsSecretsAgent from "../components/settings/SettingsSecretsAgent.svelte?raw";
import settingsOps from "../components/settings/SettingsOps.svelte?raw";
import settingsShortcuts from "../components/settings/SettingsShortcuts.svelte?raw";
import settingsSync from "../components/settings/SettingsSync.svelte?raw";
import settingsAppLock from "../components/settings/SettingsAppLock.svelte?raw";
import environmentList from "../components/settings/EnvironmentList.svelte?raw";
import settingsAbout from "../components/settings/SettingsAbout.svelte?raw";
import { describe, expect, it } from "vitest";
import { markMatches, searchSettings, SETTING_ENTRIES } from "./settingsSearch";
import { setLanguage } from "./i18n.svelte";
import type { KeybindingGroupDto } from "./types";

const PAGES = [settingsView, environmentList, settingsClientsTools, settingsSecretsAgent, settingsOps, settingsShortcuts, settingsSync, settingsAppLock, settingsAbout];

/** Texts of the pages that name no setting. */
const NOT_SETTINGS = ["No keys loaded", "Last backup created"];

function titles(pattern: RegExp): string[] {
  return PAGES.map((page) => page.replace(/\{tr\("([^"]+)"(?:, \{[^}]*\})?\)\}/g, "$1"))
    .flatMap((page) => [...page.matchAll(pattern)].map((m) => m[1]))
    .map((t) => t.replaceAll("&amp;", "&").replace(/\s+/g, " ").trim())
    .map((t) => t.replace(/ \(v\{appVersion\}\)$/, ""))
    .filter((t) => !t.includes("{") && !NOT_SETTINGS.includes(t));
}

const rows = [
  ...titles(/class="s-meta">\s*<strong>([^<]+)<\/strong>/g),
  ...titles(/class="(?:pref-label|primary-label)"[^>]*>([^<]+)</g),
];
const cards = titles(/class="(?:s-card-title(?: no-pad)?|danger-title)">([^<]+)</g);

const found = (query: string, groups: KeybindingGroupDto[] = []): string[] =>
  searchSettings(query, groups).flatMap((s) => s.entries.map((e) => `${s.id}: ${e.label}`));

describe("settings search", () => {
  it("knows every row and card of the pages, and no others", () => {
    expect(rows.length).toBeGreaterThan(50);
    const labels = SETTING_ENTRIES.map((e) => e.label);
    expect(rows.filter((r) => !labels.includes(r))).toEqual([]);
    expect(cards.filter((c) => !SETTING_ENTRIES.some((e) => e.card === c))).toEqual([]);
    expect(labels.filter((l) => !rows.includes(l) && !cards.includes(l))).toEqual([]);
    expect(SETTING_ENTRIES.filter((e) => !cards.includes(e.card))).toEqual([]);
  });

  it("names the rows that match, also by the title of their card", () => {
    expect(found("ai assi")).toEqual(["general: Allow sharing", "general: Share with AI (MCP)", "general: Give AI access to all connections"]);
    expect(found("proxy")).toEqual(["network: Global Jump Host", "network: Global ProxyJump"]);
    expect(found("theme")).toContain("terminal: Theme");
    expect(found("zzz")).toEqual([]);
  });

  it("lists every section and no rows without a query", () => {
    const all = searchSettings("  ", []);
    expect(all).toHaveLength(10);
    expect(all.every((s) => s.entries.length === 0)).toBe(true);
  });

  it("finds the single shortcuts and the group that holds them", () => {
    const groups = [
      {
        id: "split_view",
        label: "Split View",
        subtitle: "",
        items: [{ action: "split_right", label: "Split Right" }],
      },
    ] as unknown as KeybindingGroupDto[];
    const hit = searchSettings("split right", groups).flatMap((s) => s.entries);
    expect(hit.map((e) => [e.label, e.shortcutGroup])).toEqual([["Split Right", "split_view"]]);
  });

  it("marks the typed words at the start of a word", () => {
    expect(markMatches("AI Assistants", "ai assi")).toEqual([
      { text: "AI", hit: true },
      { text: " ", hit: false },
      { text: "Assi", hit: true },
      { text: "stants", hit: false },
    ]);
    expect(markMatches("Available", "ai")).toEqual([{ text: "Available", hit: false }]);
  });

  it("finds words inside a text that has no spaces between them", async () => {
    await setLanguage("ja");
    const found = searchSettings("共有", []).flatMap((s) => s.entries.map((e) => e.label));
    expect(found).toContain("Allow sharing");
    expect(markMatches("ほかの人と共有", "共有")).toEqual([
      { text: "ほかの人と", hit: false },
      { text: "共有", hit: true },
    ]);
    await setLanguage("en");
  });
});
