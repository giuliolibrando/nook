import { expect, it, vi } from "vitest";

vi.mock("./api", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./api")>()),
  setTitleBarTheme: vi.fn().mockResolvedValue(undefined),
  systemTheme: vi.fn().mockResolvedValue("light"),
}));

import { DEFAULT_SETTINGS } from "./api";
import { store } from "./stores.svelte";

it("shows the colours of the system as soon as the window has them", async () => {
  // The page still sees the dark theme that Nook had forced.
  vi.stubGlobal("matchMedia", () => ({ matches: false }));
  store.platform = "windows";
  const show = (scheme: string): void => {
    store.settings = { ...DEFAULT_SETTINGS, ui_color_scheme: scheme } as typeof store.settings;
    store.applyAppearanceSettings();
  };

  show("light_dark");
  expect([document.documentElement.dataset.theme, store.isDark]).toEqual(["light_dark", true]);
  show("system");
  await vi.waitFor(() => expect(document.documentElement.dataset.theme).toBe("light"));
  expect(store.isDark).toBe(false);

  // Another choice made meanwhile wins.
  show("system");
  show("dark");
  await new Promise((done) => setTimeout(done));
  expect(document.documentElement.dataset.theme).toBe("dark");
  vi.unstubAllGlobals();
});
