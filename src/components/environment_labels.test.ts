import { cleanup, fireEvent, render, screen } from "@testing-library/svelte";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { store } from "../lib/stores.svelte";
import type { ConnectionDto, SettingsDto } from "../lib/types";
import EnvironmentBadge from "./EnvironmentBadge.svelte";
import SettingsView from "./SettingsView.svelte";

const before = store.settings;
beforeEach(() => {
  store.settings = { ...before };
  store.connections = [{ id: "c", name: "web", environment: "QA Lab" } as ConnectionDto];
});
afterEach(() => {
  cleanup();
  store.settings = before;
  store.connections = [];
});

it.each([
  ["full", "Production"],
  ["short", "PROD"],
  ["letter", "P"],
  ["bar", ""],
] as const)("shows an environment as %s", (form, text) => {
  store.settings = { ...before, ui_environment_labels: form };
  render(EnvironmentBadge, { environment: "production" });
  expect(screen.getByTitle("Environment: Production").textContent?.trim()).toBe(text);
});

it("hides it when asked to", () => {
  store.settings = { ...before, ui_environment_labels: "hidden" };
  render(EnvironmentBadge, { environment: "production" });
  expect(screen.queryByTitle("Environment: Production")).toBeNull();
});

it("lets the user choose the color of each label, also of their own", async () => {
  const save = vi.spyOn(store, "persistSettings").mockImplementation(async (next: SettingsDto) => {
    store.settings = next;
    return true;
  });
  render(SettingsView);
  await fireEvent.change(screen.getByLabelText("Color of QA Lab"), { target: { value: "#123456" } });
  expect(save.mock.lastCall?.[0].ui_environment_colors).toEqual({ "qa lab": "#123456" });
  await fireEvent.click(await screen.findByRole("button", { name: "Use the default color for QA Lab" }));
  expect(save.mock.lastCall?.[0].ui_environment_colors).toEqual({});
  save.mockRestore();
});
