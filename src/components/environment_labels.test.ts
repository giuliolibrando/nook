import { cleanup, fireEvent, render, screen } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { dialogs } from "../lib/dialogs.svelte";
import { store } from "../lib/stores.svelte";
import type { ConnectionDto, SettingsDto } from "../lib/types";
import EnvironmentBadge from "./EnvironmentBadge.svelte";
import EnvironmentDialog from "./EnvironmentDialog.svelte";
import EnvironmentField from "./EnvironmentField.svelte";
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
    render(EnvironmentDialog);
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
    await vi.waitFor(() => expect(store.settings.ui_environments.at(-1)).toMatchObject({ name: "Demo", short: "DM" }));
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

  it("asks before it deletes one that is used, and never deletes a protected one", async () => {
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

  it("protects the ones that the user chooses, and always at least one", async () => {
    const lock = (name: string) => screen.getByRole<HTMLButtonElement>("button", { name: `Protect ${name}` });
    const chosen = () => store.settings.ui_environments.filter((e) => e.protected).map((e) => e.name);
    expect(lock("Production").disabled).toBe(true);
    await fireEvent.click(lock("Staging"));
    await vi.waitFor(() => expect(chosen()).toEqual(["production", "staging"]));
    expect(screen.getByRole<HTMLButtonElement>("button", { name: "Delete Staging" }).disabled).toBe(true);

    // Taking the protection away asks first.
    await fireEvent.click(lock("Production"));
    await vi.waitFor(() => expect(dialogs.current).not.toBeNull());
    expect(chosen()).toEqual(["production", "staging"]);
    dialogs.accept();
    await vi.waitFor(() => expect(chosen()).toEqual(["staging"]));
    expect(lock("Staging").disabled).toBe(true);
    expect(screen.getByRole<HTMLButtonElement>("button", { name: "Delete Production" }).disabled).toBe(false);
  });

  it("keeps a protected one protected while it is renamed", async () => {
    store.connections = [{ id: "c", name: "web", environment: "production" } as ConnectionDto];
    vi.mocked(store.replaceEnvironment).mockImplementation(async () => {
      const chosen = store.settings.ui_environments.filter((e) => e.protected).map((e) => e.name);
      expect(chosen).toEqual(["production", "Shop"]);
      store.connections = [{ id: "c", name: "web", environment: "Shop" } as ConnectionDto];
      return true;
    });
    await fireEvent.click(screen.getByRole("button", { name: "Edit Production" }));
    await fireEvent.input(screen.getByRole("textbox", { name: "Name" }), { target: { value: "Shop" } });
    await fireEvent.click(screen.getByRole("button", { name: "Save" }));
    await vi.waitFor(() => expect(names()).toEqual(["Shop", "staging", "development"]));
    expect(store.settings.ui_environments[0].protected).toBe(true);
  });

  it("is ordered with the keyboard too", async () => {
    await fireEvent.keyDown(screen.getByRole("button", { name: /^Move Staging/ }), { key: "ArrowUp" });
    await vi.waitFor(() => expect(names()).toEqual(["staging", "production", "development", "QA Lab"]));
  });

  it("gives one a color, and takes it back", async () => {
    await fireEvent.click(screen.getByRole("button", { name: "Color of QA Lab" }));
    await fireEvent.click(screen.getByRole("button", { name: "Select #ef4444" }));
    await vi.waitFor(() => expect(store.settings.ui_environments.at(-1)).toMatchObject({ name: "QA Lab", color: "#ef4444" }));
    await fireEvent.click(await screen.findByRole("button", { name: "Use the default color" }));
    await vi.waitFor(() => expect(store.settings.ui_environments.at(-1)?.color).toBeNull());
  });
});

describe("The environment of a connection or group", () => {
  const field = () => screen.getByRole<HTMLSelectElement>("combobox", { name: "Environment" });
  const options = () => [...field().options].map((o) => o.textContent?.trim());

  afterEach(() => vi.restoreAllMocks());

  it("is one of those that there are", async () => {
    render(EnvironmentField, { value: "staging" });
    expect(options()).toEqual(["None", "Production", "Staging", "Development", "QA Lab", "Add Environment…"]);
    expect(field().value).toBe("staging");
    expect(screen.queryByRole("textbox")).toBeNull();
  });

  it("can be a new one, with the dialog of the settings", async () => {
    vi.spyOn(store, "persistSettings").mockImplementation(async (next: SettingsDto) => {
      store.settings = next;
      return true;
    });
    render(EnvironmentDialog);
    render(EnvironmentField, { value: "staging" });
    await fireEvent.change(field(), { target: { value: "+" } });
    expect(field().value).toBe("staging");
    await fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    expect(field().value).toBe("staging");

    await fireEvent.change(field(), { target: { value: "+" } });
    await fireEvent.input(screen.getByRole("textbox", { name: "Name" }), { target: { value: "Demo" } });
    await fireEvent.click(screen.getByRole("button", { name: "Add" }));
    await vi.waitFor(() => expect(field().value).toBe("Demo"));
    expect(store.settings.ui_environments.at(-1)?.name).toBe("Demo");
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(store.settings.ui_environments.at(-1)?.color).toMatch(/^#[0-9a-f]{6}$/);
  });

  it("has the color that was chosen for it, and Escape closes the colors first", async () => {
    vi.spyOn(store, "persistSettings").mockImplementation(async (next: SettingsDto) => {
      store.settings = next;
      return true;
    });
    render(EnvironmentDialog);
    render(EnvironmentField, { value: null });
    await fireEvent.change(field(), { target: { value: "+" } });
    const colors = () => screen.getByRole("button", { name: "Custom color picker" });
    await fireEvent.click(colors());
    await fireEvent.keyDown(document.body, { key: "Escape" });
    expect(colors().getAttribute("aria-expanded")).toBe("false");
    await fireEvent.click(colors());
    const code = screen.getAllByRole("textbox").find((box) => (box as HTMLInputElement).value.startsWith("#"))!;
    expect(await fireEvent.keyDown(code, { key: "Enter" })).toBe(false);
    await fireEvent.click(screen.getByRole("button", { name: "Select #f5b942" }));
    await fireEvent.input(screen.getByRole("textbox", { name: "Name" }), { target: { value: "Demo" } });
    await fireEvent.click(screen.getByRole("button", { name: "Add" }));
    await vi.waitFor(() => expect(store.settings.ui_environments.at(-1)).toMatchObject({ name: "Demo", color: "#f5b942" }));
  });

  it("can have one of the colors shown, be protected, and get a short name by itself", async () => {
    vi.spyOn(store, "persistSettings").mockImplementation(async (next: SettingsDto) => {
      store.settings = next;
      return true;
    });
    render(EnvironmentDialog);
    render(EnvironmentField, { value: null });
    await fireEvent.change(field(), { target: { value: "+" } });
    expect(screen.getAllByRole<HTMLInputElement>("radio").filter((swatch) => swatch.checked)).toHaveLength(1);
    await fireEvent.click(screen.getByRole("radio", { name: "Cyan" }));
    await fireEvent.click(screen.getByRole("checkbox", { name: "Mark as protected" }));
    await fireEvent.input(screen.getByRole("textbox", { name: "Name" }), { target: { value: "Testing" } });
    await fireEvent.click(screen.getByRole("button", { name: "Add" }));
    await vi.waitFor(() =>
      expect(store.settings.ui_environments.at(-1)).toEqual({ name: "Testing", short: "TEST", color: "#22c7e8", protected: true }),
    );
  });
});
