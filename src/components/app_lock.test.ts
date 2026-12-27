import { cleanup, fireEvent, render, screen } from "@testing-library/svelte";
import { afterEach, expect, it, vi } from "vitest";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", async (original) => ({
  ...(await original<typeof import("@tauri-apps/api/core")>()),
  invoke,
}));

import { appLock, invokeWhenOpen } from "../lib/appLock.svelte";
import LockScreen from "./LockScreen.svelte";
import SettingsAppLock from "./settings/SettingsAppLock.svelte";

const status = (enabled: boolean, locked = false) => ({ enabled, locked, idle_minutes: 5 });

afterEach(() => {
  cleanup();
  appLock.set(status(false));
  invoke.mockReset();
});

it("holds a command until the lock opens, and then runs it", async () => {
  appLock.set(status(true, true));
  invoke.mockRejectedValueOnce("Nook is locked").mockResolvedValueOnce("list");
  const done = vi.fn();
  const answer = invokeWhenOpen("get_inventory").then(done);
  await new Promise((r) => setTimeout(r, 5));
  expect(done).not.toHaveBeenCalled();
  appLock.set(status(true));
  await answer;
  expect(done).toHaveBeenCalledWith("list");
  invoke.mockRejectedValueOnce("Connection not found");
  await expect(invokeWhenOpen("x")).rejects.toBe("Connection not found");
});

it("says that the password is wrong, and forgets it", async () => {
  appLock.set(status(true, true));
  render(LockScreen);
  const field = screen.getByLabelText<HTMLInputElement>("Password");
  await fireEvent.input(field, { target: { value: "guess" } });
  invoke.mockResolvedValueOnce(false);
  await fireEvent.click(screen.getByRole("button", { name: "Unlock" }));
  expect(await screen.findByText("Wrong password")).toBeTruthy();
  expect(invoke).toHaveBeenCalledWith("unlock_app_cmd", { password: "guess" });
  expect(field.value).toBe("");

  // How long to wait counts down.
  vi.useFakeTimers();
  invoke.mockRejectedValueOnce("Too many wrong passwords. Try again in 2 s");
  await fireEvent.input(field, { target: { value: "guess" } });
  await fireEvent.click(screen.getByRole("button", { name: "Unlock" }));
  await vi.advanceTimersByTimeAsync(1000);
  expect(screen.getByRole("alert").textContent).toContain("in 1 s");
  await vi.advanceTimersByTimeAsync(1000);
  expect(screen.getByRole("alert").textContent).toBe("");
  vi.useRealTimers();
});

it("is off until a password is typed twice", async () => {
  render(SettingsAppLock);
  expect(screen.queryByLabelText("New password")).toBeNull();
  await fireEvent.click(screen.getByRole("button", { name: "Turn On…" }));
  const type = (label: string, value: string) => fireEvent.input(screen.getByLabelText(label), { target: { value } });
  const confirm = () => fireEvent.click(screen.getByRole("button", { name: "Turn On" }));
  await type("New password", "short");
  await confirm();
  expect(screen.getByRole("alert").textContent).toContain("at least 8");
  await type("New password", "long enough");
  await type("Repeat the password", "long enougj");
  await confirm();
  expect(screen.getByRole("alert").textContent).toContain("different");
  expect(invoke).not.toHaveBeenCalled();
  await type("Repeat the password", "long enough");
  invoke.mockResolvedValueOnce(status(true));
  await confirm();
  expect(invoke).toHaveBeenCalledWith("set_app_lock_cmd", { current: null, password: "long enough", idleMinutes: 5 });
  expect(await screen.findByRole("button", { name: "Lock Now" })).toBeTruthy();

  // Turning it off and thinking again leaves it on.
  await fireEvent.click(screen.getByRole("button", { name: "Turn Off…" }));
  await fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
  expect(screen.getByRole("button", { name: "Turn Off…" })).toBeTruthy();
});
