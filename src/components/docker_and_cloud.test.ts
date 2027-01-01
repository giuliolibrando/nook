import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import * as api from "../lib/api";
import { addressOf, protocolLabel } from "../lib/protocol";
import { groupChoices } from "../lib/groupPaths";
import { setLanguage, trBackend } from "../lib/i18n.svelte";
import { keepInside } from "../lib/keepInside";
import { store } from "../lib/stores.svelte";
import type { ConnectionDto, GroupDto, InventorySnapshot } from "../lib/types";
import ConnectionContextMenu from "./ConnectionContextMenu.svelte";
import ConnectionModal from "./ConnectionModal.svelte";
import FolderModal from "./FolderModal.svelte";
import NewConnectionPickerModal from "./NewConnectionPickerModal.svelte";
import VaultUnlockModal from "./VaultUnlockModal.svelte";

const inventory: InventorySnapshot = {
  config_dir: "",
  platform: "macos",
  groups: [],
  connections: [],
  warnings: [],
};
const button = (name: string) => screen.getByRole<HTMLButtonElement>("button", { name });
const type = (label: string, value: string) =>
  fireEvent.input(screen.getByLabelText(label), { target: { value } });

beforeEach(() => {
  vi.spyOn(api, "getSshAgentInfo").mockRejectedValue(new Error("none"));
  store.groups = [];
  store.connections = [];
});

afterEach(() => {
  cleanup();
  store.folderForm = null;
  store.contextMenu = null;
  store.newConnectionPickerOpen = false;
  store.resolveVaultUnlockPrompt(false);
  store.tabs = [];
  vi.restoreAllMocks();
});

it("creates a folder with the containers of a Docker host", async () => {
  const save = vi.spyOn(api, "saveFolder").mockResolvedValue({ group_id: "f", inventory });
  render(NewConnectionPickerModal);
  render(FolderModal);
  store.openNewConnectionModal();
  await fireEvent.click(await screen.findByText("Docker"));
  await type("Name", "Containers");
  await type("Host", "dock.lan");
  await fireEvent.click(button("Options"));
  await fireEvent.click(screen.getByLabelText("Show Stopped Containers"));
  await fireEvent.click(button("Create"));
  await waitFor(() => expect(save).toHaveBeenCalledOnce());
  expect(save.mock.calls[0][0]).toMatchObject({
    kind: "docker",
    host: "dock.lan",
    username: null,
    include_stopped: false,
  });
});

it("creates a connection through a cloud once its fields are filled in", async () => {
  const save = vi.spyOn(api, "saveConnectionDetail").mockRejectedValue(new Error("stop"));
  render(NewConnectionPickerModal);
  render(ConnectionModal);
  store.openNewConnectionModal();
  await fireEvent.click(await screen.findByText("Google Cloud IAP"));
  await fireEvent.input(screen.getByPlaceholderText("Connection name"), { target: { value: "VM" } });
  await type("Instance", "my-vm");
  expect(button("Save").disabled).toBe(true);
  await type("Zone", "europe-west8-a");
  await type("Username", "ada");
  expect(screen.queryByText("Authentication")).toBeNull();
  await fireEvent.click(button("Save"));
  await waitFor(() => expect(save).toHaveBeenCalledOnce());
  expect(save.mock.calls[0][0]).toMatchObject({
    protocol: "gcp_iap",
    host: "my-vm",
    username: "ada",
    cloud: { zone: "europe-west8-a" },
  });
  expect(addressOf({ protocol: "gcp_iap", host: "my-vm", port: 0 })).toBe("my-vm");
  expect(addressOf({ protocol: "ssh", host: "h", port: 22 })).toBe("h:22");
  expect(["aws_ssm", "azure_bastion", "gcp_iap"].map(protocolLabel)).toEqual(["AWS", "AZURE", "GCP"]);
});

it("opens the sign-in of Bitwarden from the question for its password", async () => {
  const spawn = vi.spyOn(api, "spawnBitwardenLogin").mockRejectedValue(new Error("stop"));
  render(VaultUnlockModal);
  const resolve = vi.fn();
  store.vaultUnlockPrompt = {
    connectionName: "",
    actionLabel: "Unlock",
    backendLabel: "Bitwarden",
    accountHint: null,
    backendId: "bitwarden",
    profileId: "p1",
    keyringLabel: "",
    resolve,
  };
  await fireEvent.click(await screen.findByText("Sign in, also with a 2FA code"));
  expect(resolve).toHaveBeenCalledWith(false);
  await waitFor(() => expect(spawn).toHaveBeenCalled());
  expect(spawn.mock.calls[0][0]).toBe("p1");
});

it.each([
  ["aws_ssm", "i-0abc", 0, false],
  ["ssh", "host.lan", 22, true],
])("offers in the menu what a connection over %s can do", async (protocol, host, port, online) => {
  const conn = { id: "c", name: "Box", protocol, host, port } as ConnectionDto;
  store.connections = [conn];
  render(ConnectionContextMenu);
  store.openConnectionMenu(conn, 10, 10);
  await screen.findByText("Connect");
  expect(screen.queryByText("Check if Online") !== null).toBe(online);
  await fireEvent.click(screen.getByText("Copy").closest("button")!);
  await screen.findByText("Address");
  expect(screen.queryByText("Address and Port") !== null).toBe(online);
  if (online) screen.getByText("host.lan:22");
  const copied = vi.spyOn(store, "copyText").mockResolvedValue();
  await fireEvent.click(screen.getByText("Address"));
  expect(copied).toHaveBeenCalledWith("host", host);
  copied.mockRestore();
  store.openConnectionMenu(conn, 10, 10);
  await screen.findByText("Add to Favorites");

  const session = { id: "t", title: "Box", kind: "terminal", connectionId: "c", status: "connected" };
  store.tabs = [session as unknown as (typeof store.tabs)[number]];
  store.activeTabId = "t";
  store.contextMenu = null;
  store.openConnectionMenu(conn, 10, 10);
  await waitFor(() => expect(screen.queryByText("Connect")).toBeNull());
  screen.getByText("Add to Favorites");
});

it("tells apart groups with the same name, and leaves out those inside the group", () => {
  const group = (id: string, name: string, parent_id: string | null) => ({ id, name, parent_id }) as GroupDto;
  const groups = [group("a", "Work", null), group("b", "Lab", "a"), group("c", "Lab", null), group("d", "Deep", "b")];
  expect(groupChoices(groups)).toEqual([["c", "Lab"], ["a", "Work"], ["b", "Work/Lab"], ["d", "Work/Lab/Deep"]]);
  expect(groupChoices(groups, "a")).toEqual([["c", "Lab"]]);
});

it("moves a menu up and to the left when it does not fit", () => {
  const node = document.createElement("div");
  const top = window.innerHeight - 100;
  node.getBoundingClientRect = () => ({ top, bottom: top + 150, left: window.innerWidth - 100, right: window.innerWidth + 50 }) as DOMRect;
  keepInside(node);
  expect([node.style.marginTop, node.style.marginLeft]).toEqual(["-58px", "-58px"]);
});

it("translates why a folder could not be read, also when ssh says more", async () => {
  await setLanguage("it");
  expect(trBackend("dock.lan refused the login. Set a key or a stored password on this folder, and log in as root or as a user that may use sudo (ada@dock.lan: Permission denied (publickey,password).)")).toBe(
    "dock.lan ha rifiutato l'accesso. Imposta una chiave o una password salvata su questa cartella e accedi come root o come utente che può usare sudo (ada@dock.lan: Permission denied (publickey,password).)",
  );
  expect(trBackend('The field "Zone" has characters that are not allowed')).toBe('Il campo "Zona" contiene caratteri non ammessi');
  await setLanguage("en");
});
