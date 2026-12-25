import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import * as api from "../lib/api";
import { store } from "../lib/stores.svelte";
import type { GroupDto, InventorySnapshot, SshHostKeyCheckDto } from "../lib/types";
import FolderModal from "./FolderModal.svelte";
import GroupContextMenu from "./GroupContextMenu.svelte";
import NewConnectionPickerModal from "./NewConnectionPickerModal.svelte";

const FOLDER: GroupDto = {
  id: "f",
  name: "Homelab",
  parent_id: null,
  expanded: true,
  sort_order: 0,
  icon: "proxmox",
  description: null,
  is_dynamic: true,
  is_proxmox: true,
  dynamic_last_error: null,
};

const KNOWN: SshHostKeyCheckDto = {
  status: "known",
  host: "",
  port: 22,
  is_jump_host: false,
  known_hosts_name: "",
  known_hosts_file: null,
  key_type: null,
  fingerprint: null,
  expected_fingerprint: null,
  detail: null,
};

const inventory = (): InventorySnapshot => ({
  config_dir: "",
  platform: "macos",
  groups: [FOLDER],
  connections: [],
  warnings: [],
});

const button = (name: string) => screen.getByRole<HTMLButtonElement>("button", { name });
const type = (label: string, value: string) =>
  fireEvent.input(screen.getByLabelText(label), { target: { value } });

beforeEach(() => {
  vi.spyOn(api, "getSshAgentInfo").mockRejectedValue(new Error("none"));
  store.groups = [FOLDER];
  store.connections = [];
  store.expandedGroups = {};
  store.newConnectionInitialGroupId = null;
});

afterEach(() => {
  cleanup();
  store.folderForm = null;
  store.newConnectionPickerOpen = false;
  store.groups = [];
  vi.restoreAllMocks();
});

describe("Proxmox VE wizard", () => {
  it("tests and creates a folder from one page", async () => {
    const hostKeys = vi.spyOn(api, "checkFolderHostKeys").mockResolvedValue(KNOWN);
    const probe = vi
      .spyOn(api, "probeFolder")
      .mockResolvedValue({ names: ["pve", "web"], warnings: [] });
    const save = vi
      .spyOn(api, "saveFolder")
      .mockResolvedValue({ group_id: "f", inventory: inventory() });
    render(NewConnectionPickerModal);
    render(FolderModal);
    store.openNewConnectionModal("f");
    await fireEvent.click(await screen.findByText("Proxmox VE"));

    expect(await screen.findByText("New Proxmox VE")).toBeTruthy();
    expect(screen.queryByText("Standard")).toBeNull();
    expect(screen.queryByText(/Script|Step/)).toBeNull();
    expect(button("Create").disabled).toBe(true);
    await type("Name", " Lab ");
    await type("Host", "pve.lan");
    await fireEvent.change(screen.getByLabelText("SSH login with"), {
      target: { value: "password" },
    });
    await type("SSH password", "pw");
    await fireEvent.click(button("Test Connection"));
    expect(await screen.findByText("2 connections found")).toBeTruthy();
    expect(hostKeys).toHaveBeenCalledOnce();
    expect(probe.mock.calls[0][1]).toBe("pw");

    await fireEvent.click(button("Options"));
    await fireEvent.click(screen.getByLabelText("Serial Console Fallback"));
    await fireEvent.click(button("Create"));
    await waitFor(() => expect(store.folderForm).toBeNull());
    expect(save.mock.calls[0]).toMatchObject([
      {
        kind: "proxmox",
        name: "Lab",
        parent_id: "f",
        host: "pve.lan",
        username: "root",
        auth: "password",
        ssh_through_host: true,
        serial_fallback: false,
      },
      "pw",
    ]);
  });

  it("keeps the settings for the sessions in its guests", async () => {
    vi.spyOn(api, "getFolder").mockResolvedValue({
      ...api.createEmptyFolder("proxmox"),
      id: "f",
      name: "Homelab",
      host: "pve.lan",
    });
    const save = vi
      .spyOn(api, "saveFolder")
      .mockResolvedValue({ group_id: "f", inventory: inventory() });
    render(FolderModal);
    await store.openEditFolderForm("f");
    await fireEvent.click(await screen.findByText("Variables & Data"));
    expect(screen.getByText(/every VM and container of the folder/)).toBeTruthy();
    await fireEvent.click(button("+ Add Variable"));
    await fireEvent.input(screen.getByPlaceholderText("Value"), { target: { value: "admin" } });
    await fireEvent.click(button("Save"));
    expect(save).not.toHaveBeenCalled();

    // A row that was typed and not added is saved too.
    await fireEvent.input(screen.getByPlaceholderText("variable_name"), {
      target: { value: "vm_user" },
    });
    await fireEvent.click(button("Logging"));
    await fireEvent.click(screen.getByLabelText("Record Every Session"));
    await fireEvent.click(button("Automation"));
    expect(screen.getByText("Connection Hooks")).toBeTruthy();
    await fireEvent.click(button("Advanced"));
    expect(screen.getByText("Highlight Rules")).toBeTruthy();
    await fireEvent.click(button("Save"));
    await waitFor(() => expect(save).toHaveBeenCalledOnce());
    expect(save.mock.calls[0][0].session).toMatchObject({
      local_variables: [{ name: "vm_user", value: "admin", is_secret: false }],
      session_recording_enabled: true,
    });
  });

  it("edits a folder, and stays open when saving fails", async () => {
    vi.spyOn(api, "getFolder").mockResolvedValue({
      ...api.createEmptyFolder("proxmox"),
      id: "f",
      name: "Homelab",
      host: "pve.lan",
      auth: "password",
    });
    const save = vi.spyOn(api, "saveFolder").mockRejectedValue(new Error("no"));
    render(GroupContextMenu);
    render(FolderModal);
    store.groupContextMenu = { x: 0, y: 0, group: FOLDER };
    await fireEvent.click(await screen.findByText("Edit Proxmox VE…"));
    expect(await screen.findByDisplayValue("pve.lan")).toBeTruthy();
    expect(screen.getByPlaceholderText("unchanged")).toBeTruthy();
    await fireEvent.click(button("Save"));
    await waitFor(() => expect(save).toHaveBeenCalledOnce());
    expect(save.mock.calls[0][1]).toBeNull();
    expect(screen.getByDisplayValue("pve.lan")).toBeTruthy();

    await fireEvent.keyDown(window, { key: "Escape" });
    expect(store.folderForm).toBeNull();
  });
});

describe("Dynamic script wizard", () => {
  it("has nothing of Proxmox, and shows why a script failed", async () => {
    const probe = vi.spyOn(api, "probeFolder").mockRejectedValue(new Error("exit code 3"));
    const hostKeys = vi.spyOn(api, "checkFolderHostKeys");
    const save = vi
      .spyOn(api, "saveFolder")
      .mockResolvedValue({ group_id: "f", inventory: inventory() });
    render(NewConnectionPickerModal);
    render(FolderModal);
    store.openNewConnectionModal();
    await fireEvent.click(await screen.findByText("Dynamic Script"));

    expect(await screen.findByText("New Dynamic Script")).toBeTruthy();
    expect(screen.queryByText(/Proxmox/)).toBeNull();
    expect(screen.queryByLabelText("Host")).toBeNull();
    expect(screen.queryByText("Logging")).toBeNull();
    expect(button("Test Script").disabled).toBe(true);
    await type("Name", "Fleet");
    await type("Command", "./hosts.py");
    await type("Working Directory", "~/scripts");
    await fireEvent.click(button("Test Script"));
    expect(await screen.findByText("exit code 3")).toBeTruthy();
    expect(probe).toHaveBeenCalledOnce();
    expect(hostKeys).not.toHaveBeenCalled();

    await fireEvent.click(button("Script Output"));
    expect(screen.getByText(/"web-01"/)).toBeTruthy();
    await fireEvent.click(button("Create"));
    await waitFor(() => expect(save).toHaveBeenCalledOnce());
    expect(save.mock.calls[0]).toMatchObject([
      { kind: "script", name: "Fleet", script: "./hosts.py", working_directory: "~/scripts" },
      null,
    ]);
  });
});

describe("Serial connections", () => {
  it("are not offered on Windows, where nothing opens them", async () => {
    render(NewConnectionPickerModal);
    store.openNewConnectionModal();
    expect(await screen.findByText("Console port")).toBeTruthy();
    store.platform = "windows";
    await waitFor(() => expect(screen.queryByText("Console port")).toBeNull());
    store.platform = "macos";
  });
});
