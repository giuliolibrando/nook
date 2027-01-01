import { cleanup, fireEvent, render, screen } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { dialogs } from "../lib/dialogs.svelte";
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

describe("The list of environments", () => {
  const names = () => store.settings.ui_environments.map((e) => e.name);

  beforeEach(() => {
    vi.spyOn(store, "persistSettings").mockImplementation(async (next: SettingsDto) => {
      store.settings = next;
      return true;
    });
    vi.spyOn(store, "replaceEnvironment").mockImplementation(async (from, to) => {
      store.connections = store.connections.map((c) => (c.environment === from ? { ...c, environment: to } : c));
      return true;
    });
    render(SettingsView);
  });
  afterEach(() => vi.restoreAllMocks());

  it("adds one, but not twice", async () => {
    await fireEvent.click(screen.getByRole("button", { name: "Add Environment" }));
    const name = screen.getByRole("textbox", { name: "Name" });
    await fireEvent.input(name, { target: { value: "prod" } });
    expect(screen.getByRole("alert").textContent).toContain("already");
    await fireEvent.input(name, { target: { value: "Demo" } });
    await fireEvent.input(screen.getByRole("textbox", { name: /Short name/ }), { target: { value: "DM" } });
    await fireEvent.click(screen.getByRole("button", { name: "Add" }));
    await vi.waitFor(() => expect(store.settings.ui_environments.at(-1)).toEqual({ name: "Demo", short: "DM" }));
  });

  it("renames one where it is used, and it keeps its place and color", async () => {
    store.connections = [{ id: "c", name: "web", environment: "staging" } as ConnectionDto];
    await fireEvent.click(screen.getByRole("button", { name: "Edit Staging" }));
    await fireEvent.input(screen.getByRole("textbox", { name: "Name" }), { target: { value: "Preprod" } });
    await fireEvent.click(screen.getByRole("button", { name: "Save" }));
    await vi.waitFor(() => expect(names()).toEqual(["production", "Preprod", "development"]));
    expect(store.replaceEnvironment).toHaveBeenCalledWith("staging", "Preprod");
    expect(store.settings.ui_environments[1].color).toBe("#d97706");
  });

  it("asks before it deletes one that is used, and never deletes production", async () => {
    expect(screen.getByRole<HTMLButtonElement>("button", { name: "Delete Production" }).disabled).toBe(true);
    await fireEvent.click(screen.getByRole("button", { name: "Delete Staging" }));
    await vi.waitFor(() => expect(names()).toEqual(["production", "development", "QA Lab"]));
    await fireEvent.click(screen.getByRole("button", { name: "Delete QA Lab" }));
    await vi.waitFor(() => expect(dialogs.current).not.toBeNull());
    expect(store.replaceEnvironment).not.toHaveBeenCalled();
    dialogs.accept();
    await vi.waitFor(() => expect(names()).toEqual(["production", "development"]));
    expect(store.replaceEnvironment).toHaveBeenCalledWith("QA Lab", null);
  });

  it("is ordered with the keyboard too", async () => {
    await fireEvent.keyDown(screen.getByRole("button", { name: /^Move Staging/ }), { key: "ArrowUp" });
    await vi.waitFor(() => expect(names()).toEqual(["staging", "production", "development", "QA Lab"]));
  });

  it("gives one a color, and takes it back", async () => {
    await fireEvent.click(screen.getByRole("button", { name: "Color of QA Lab" }));
    await fireEvent.click(screen.getByRole("button", { name: "Select #ef4444" }));
    await vi.waitFor(() => expect(store.settings.ui_environments.at(-1)).toEqual({ name: "QA Lab", color: "#ef4444" }));
    await fireEvent.click(await screen.findByRole("button", { name: "Use the default color" }));
    await vi.waitFor(() => expect(store.settings.ui_environments.at(-1)?.color).toBeNull());
  });
});
