import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import * as api from "../lib/api";
import { store } from "../lib/stores.svelte";
import type { GroupDto, InventorySnapshot } from "../lib/types";
import ConnectionModal from "./ConnectionModal.svelte";
import GroupModal from "./GroupModal.svelte";

const GROUP: GroupDto = {
  id: "g",
  name: "Prod",
  parent_id: null,
  expanded: true,
  sort_order: 0,
  icon: null,
  description: null,
  is_dynamic: false,
  is_proxmox: false,
  dynamic_last_error: null,
  login: {
    username: "deploy",
    domain: null,
    has_password: true,
    ssh_key_path: null,
    ssh_jump_host_id: null,
  },
};

const INVENTORY: InventorySnapshot = {
  config_dir: "",
  platform: "macos",
  groups: [GROUP],
  connections: [],
  warnings: [],
};

beforeEach(() => {
  vi.spyOn(api, "getSshAgentInfo").mockRejectedValue(new Error("none"));
  store.groups = [GROUP];
  store.connections = [];
});

afterEach(() => {
  cleanup();
  store.groupModalOpen = false;
  store.editingGroup = null;
  store.connectionModalOpen = false;
  store.groups = [];
  vi.restoreAllMocks();
});

it("saves the login of a group and leaves an untouched password alone", async () => {
  const update = vi.spyOn(api, "updateGroup").mockResolvedValue(INVENTORY);
  render(GroupModal);
  store.openEditGroupModal(GROUP);
  const username = await screen.findByLabelText<HTMLInputElement>("Username");
  expect(username.value).toBe("deploy");
  await fireEvent.input(username, { target: { value: "ops" } });
  await fireEvent.click(screen.getByRole("button", { name: "Save Changes" }));
  await waitFor(() => expect(update).toHaveBeenCalled());
  expect(update.mock.calls[0].slice(0, 4)).toEqual([
    "g",
    { name: "Prod", parent_id: null, description: null, icon: null, environment: null, theme: null },
    { ...GROUP.login, username: "ops" },
    null,
  ]);
});

it("gives a group terminal colors, and shows those of the group above", async () => {
  const update = vi.spyOn(api, "updateGroup").mockResolvedValue(INVENTORY);
  const child = { ...GROUP, id: "child", name: "Child", parent_id: "g", theme: { background: null, foreground: "#ffffff", cursor: null } };
  store.groups = [{ ...GROUP, theme: { background: "#300000", foreground: "#eeeeee", cursor: null } }, child];
  expect(store.terminalColorsOf("child")).toEqual({ background: "#300000", foreground: "#ffffff", cursor: null });
  render(GroupModal);
  store.openEditGroupModal(child);
  const background = await screen.findByLabelText<HTMLInputElement>("Background");
  expect(background.placeholder).toBe("#300000");
  await fireEvent.input(background, { target: { value: "#003000" } });
  await fireEvent.click(screen.getByRole("button", { name: "Save Changes" }));
  await waitFor(() => expect(update).toHaveBeenCalled());
  expect(update.mock.calls[0][1].theme).toEqual({ background: "#003000", foreground: "#ffffff", cursor: null });
});

it("offers only groups that are not inside the edited one as its parent", async () => {
  store.groups = [
    { ...GROUP, id: "leaf", name: "Leaf", parent_id: "child" },
    GROUP,
    { ...GROUP, id: "child", name: "Child", parent_id: "g" },
    { ...GROUP, id: "other", name: "Other" },
  ];
  render(GroupModal);
  store.openEditGroupModal(GROUP);
  const parent = await screen.findByLabelText<HTMLSelectElement>("Parent group");
  expect([...parent.options].map((o) => o.value)).toEqual(["", "other"]);
});

it("starts a connection in the group with the login of the group", async () => {
  store.newConnectionInitialGroupId = "g";
  store.newConnectionInitialProtocol = { id: "ssh", port: 22 };
  render(ConnectionModal);
  store.connectionModalOpen = true;
  const source = await screen.findByLabelText<HTMLSelectElement>("Password Source");
  expect(source.value).toBe("inherit");
  expect(screen.getByPlaceholderText("deploy (from the group)")).toBeTruthy();
});

it("logs in by key when the group has one and no password", async () => {
  store.groups = [{ ...GROUP, login: { ...GROUP.login!, has_password: false, ssh_key_path: "/keys/prod" } }];
  store.newConnectionInitialGroupId = "g";
  store.newConnectionInitialProtocol = { id: "ssh", port: 22 };
  const { container } = render(ConnectionModal);
  store.connectionModalOpen = true;
  await screen.findByLabelText("Password Source");
  await fireEvent.click(screen.getByRole("button", { name: /Protocol/ }));
  const methods = [...container.querySelectorAll("select")].filter((s) => s.querySelector('[value="public_key"]'));
  expect(methods.map((s) => s.value)).toEqual(["public_key"]);
});

it("unlocks the vault before it saves the password of a group", async () => {
  const update = vi.spyOn(api, "updateGroup").mockResolvedValue(INVENTORY);
  vi.spyOn(api, "checkGroupVault").mockResolvedValue({ needs_unlock: true, backend_label: "Vault" } as never);
  const save = () => store.updateGroupById("g", { name: "Prod", parent_id: null } as never, GROUP.login!, "pw");
  const refused = save();
  await waitFor(() => expect(store.vaultUnlockPrompt?.connectionName).toBe("Prod"));
  store.resolveVaultUnlockPrompt(false);
  expect(await refused).toBe(false);
  expect(update).not.toHaveBeenCalled();

  const saved = save();
  await waitFor(() => expect(store.vaultUnlockPrompt).not.toBeNull());
  store.resolveVaultUnlockPrompt(true);
  expect(await saved).toBe(true);
  expect(update).toHaveBeenCalledTimes(1);
});
