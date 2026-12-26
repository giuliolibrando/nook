import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@tauri-apps/api/core")>()),
  invoke,
}));
const pickDirectory = vi.hoisted(() => vi.fn());
vi.mock("../lib/api", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../lib/api")>()),
  isTauriRuntime: () => true,
  pickDirectory,
}));

import { cloudSync, type SyncStatus } from "../lib/cloudSync.svelte";
import { dialogs } from "../lib/dialogs.svelte";
import { store } from "../lib/stores.svelte";
import SettingsSync from "./settings/SettingsSync.svelte";

const off: SyncStatus = {
  enabled: false,
  folder: null,
  device_name: "laptop",
  with_settings: false,
  trust_commands: false,
  automatic: false,
  passwords: false,
  passwords_available: true,
  passwords_shared: false,
  default_vault: "macOS Keychain",
  last_sync: null,
  last_change: null,
  problem: null,
  notes: [],
  waiting: [],
  devices: [],
  missing_vaults: [],
  missing_keys: [],
  deletions: 0,
};
const on: SyncStatus = { ...off, enabled: true, folder: "/shared/Nook Sync", with_settings: true, automatic: true, last_sync: 1_700_000_000_000_000 };

/** Answers the backend's commands; the calls are in `invoke.mock.calls`. */
function backend(answers: Record<string, unknown>): void {
  invoke.mockImplementation(async (command: string) => {
    const answer = answers[command];
    if (answer instanceof Error) throw answer.message;
    return answer;
  });
}
const turnOn = (): HTMLButtonElement => screen.getByText("Turn On Sync");
const sent = (command: string): unknown[] => invoke.mock.calls.filter(([c]) => c === command).map(([, args]) => args);

beforeEach(() => {
  vi.clearAllMocks();
  cloudSync.status = null;
  cloudSync.busy = false;
  cloudSync.due = false;
  store.toast = null;
});
afterEach(cleanup);

describe("sync settings", () => {
  it("shows what is in the folder before joining", async () => {
    pickDirectory.mockResolvedValue("/shared");
    backend({
      cloud_sync_status_cmd: off,
      cloud_sync_look_cmd: { folder: "/shared/Nook Sync", devices: ["desktop"], connections: 3, passwords: true, unreadable: 0 },
      cloud_sync_start_cmd: on,
    });
    render(SettingsSync);
    await fireEvent.click(await screen.findByText("Choose Folder…"));
    await screen.findByText("3 connections, from: desktop");
    await fireEvent.click(screen.getByText("Join"));
    await screen.findByText("Sync Now");
    expect(sent("cloud_sync_start_cmd")).toEqual([
      { folder: "/shared/Nook Sync", deviceName: "laptop", withSettings: true, automatic: true },
    ]);
  });

  it("says that it is off, and can sync only when asked", async () => {
    pickDirectory.mockResolvedValue("/shared");
    const manual = { ...on, automatic: false };
    backend({
      cloud_sync_status_cmd: off,
      cloud_sync_look_cmd: { folder: "/shared/Nook Sync", devices: [], connections: 0, passwords: false, unreadable: 0 },
      cloud_sync_start_cmd: manual,
      cloud_sync_configure_cmd: on,
    });
    render(SettingsSync);
    await screen.findByText("Sync is off");
    await fireEvent.click(screen.getByText("Choose Folder…"));
    await fireEvent.click(await screen.findByLabelText("Sync automatically"));
    await fireEvent.click(turnOn());
    await screen.findByText("Sync is on, by hand");
    expect(sent("cloud_sync_start_cmd")).toMatchObject([{ automatic: false }]);
    await fireEvent.click(screen.getByLabelText("Sync automatically"));
    await screen.findByText("Sync is on");
    expect(sent("cloud_sync_configure_cmd")).toMatchObject([{ automatic: true, withSettings: true, trustCommands: false }]);
  });

  it("does not join while files are missing, and keeps the form after an error", async () => {
    pickDirectory.mockResolvedValue("/shared");
    const preview = { folder: "/shared/Nook Sync", devices: [], connections: 0, passwords: false, unreadable: 1 };
    backend({ cloud_sync_status_cmd: off, cloud_sync_look_cmd: preview });
    render(SettingsSync);
    await fireEvent.click(await screen.findByText("Choose Folder…"));
    await screen.findByText("Turn On Sync");
    expect(turnOn().disabled).toBe(true);

    backend({ cloud_sync_look_cmd: { ...preview, unreadable: 0 }, cloud_sync_start_cmd: new Error("no space") });
    await fireEvent.click(screen.getByText("Choose Folder…"));
    await waitFor(() => expect(turnOn().disabled).toBe(false));
    await fireEvent.click(screen.getByText("Turn On Sync"));
    await waitFor(() => expect(store.toast?.message).toContain("no space"));
    expect(turnOn().disabled).toBe(false);
  });

  it("shows the commands that wait and allows one", async () => {
    const waiting = [{ key: "connection/1", name: "web", commands: [{ when: "before_connect" as const, command: "touch x" }] }];
    backend({ cloud_sync_status_cmd: { ...on, waiting }, cloud_sync_allow_cmd: on });
    render(SettingsSync);
    await screen.findByText("touch x");
    await fireEvent.click(screen.getByText("Allow"));
    await waitFor(() => expect(screen.queryByText("touch x")).toBeNull());
    expect(sent("cloud_sync_allow_cmd")).toEqual([{ keys: ["connection/1"] }]);
  });

  it("asks for a new passphrase twice and for a known one once", async () => {
    backend({ cloud_sync_status_cmd: on, cloud_sync_passwords_on_cmd: [["web"], { ...on, passwords: true }] });
    const { unmount } = render(SettingsSync);
    await fireEvent.click(await screen.findByText("Turn On…"));
    await fireEvent.input(screen.getByLabelText("Passphrase"), { target: { value: "one two" } });
    await fireEvent.click(screen.getByText("Sync Passwords"));
    expect(store.toast?.message).toBe("The two passphrases are different");
    expect(sent("cloud_sync_passwords_on_cmd")).toEqual([]);
    await fireEvent.input(screen.getByLabelText("Repeat the passphrase"), { target: { value: "one two" } });
    await fireEvent.click(screen.getByText("Sync Passwords"));
    await screen.findByText(/They are sent encrypted/);
    expect(sent("cloud_sync_passwords_on_cmd")).toEqual([{ passphrase: "one two", remember: false }]);
    expect(store.toast?.message).toContain("web");
    unmount();

    backend({ cloud_sync_status_cmd: { ...on, passwords_shared: true } });
    render(SettingsSync);
    await fireEvent.click(await screen.findByText("Turn On…"));
    expect(screen.queryByLabelText("Repeat the passphrase")).toBeNull();
  });

  it("asks before it deletes everywhere", async () => {
    backend({ cloud_sync_status_cmd: { ...on, deletions: 12 }, cloud_sync_run_cmd: on });
    render(SettingsSync);
    await fireEvent.click(await screen.findByText("Delete Everywhere…"));
    expect(sent("cloud_sync_run_cmd")).toEqual([]);
    dialogs.accept();
    await waitFor(() => expect(sent("cloud_sync_run_cmd")).toEqual([{ deletions: "confirm" }]));
  });
});

describe("syncs by themselves", () => {
  it("say something only when the user is needed, and once", async () => {
    cloudSync.status = on;
    backend({ cloud_sync_run_cmd: on });
    await cloudSync.runDue();
    expect(store.toast).toBeNull();
    backend({ cloud_sync_run_cmd: { ...on, problem: "The folder is gone" } });
    await cloudSync.runDue();
    expect(store.toast).toMatchObject({ message: "Sync: The folder is gone" });
    store.toast = null;
    await cloudSync.runDue();
    expect(store.toast).toBeNull();
  });

  it("wait for the one that is running", async () => {
    cloudSync.busy = true;
    cloudSync.due = true;
    await cloudSync.runDue();
    expect(invoke).not.toHaveBeenCalled();
    expect(cloudSync.due).toBe(true);
  });
});
