import { cleanup, fireEvent, render, screen } from "@testing-library/svelte";
import { afterEach, expect, it, vi } from "vitest";
import * as api from "../lib/api";
import { store } from "../lib/stores.svelte";
import ActivityRail from "./ActivityRail.svelte";

afterEach(() => {
  cleanup();
  store.settingsOpen = false;
  vi.restoreAllMocks();
});

it("opens the guide and the shortcuts from Help", async () => {
  const visit = vi.spyOn(store, "openReleaseUrl").mockResolvedValue(undefined);
  vi.spyOn(api, "getSettings").mockRejectedValue(new Error("none"));
  render(ActivityRail);
  await fireEvent.click(screen.getByText("Help"));
  await fireEvent.click(screen.getByText("Guide"));
  expect(visit.mock.calls[0][0]).toMatch(/\/wiki$/);
  expect(screen.queryByText("Guide")).toBeNull();
  await fireEvent.click(screen.getByText("Help"));
  await fireEvent.click(screen.getByText("Keyboard Shortcuts"));
  expect([store.settingsOpen, store.settingsSection]).toEqual([true, "shortcuts"]);
});
