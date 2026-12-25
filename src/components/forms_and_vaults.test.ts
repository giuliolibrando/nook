import { cleanup, fireEvent, render, screen } from "@testing-library/svelte";
import { afterEach, expect, it, vi } from "vitest";

vi.mock("../lib/api", async (importOriginal) => {
  const actual = await importOriginal<typeof import("../lib/api")>();
  return {
    ...actual,
    listImportSources: vi.fn().mockResolvedValue([
      { id: "ssh_config_auto", name: "SSH Config", description: "", icon: "", available: true, requires_file: false, extensions: [] },
    ]),
    getVaultStatus: vi.fn().mockRejectedValue(new Error("not available")),
    getConnectionDetail: vi.fn(),
    checkConnectionSecret: vi.fn(),
    saveConnectionDetail: vi.fn(),
    storeConnectionSecret: vi.fn(),
    saveSnippet: vi.fn(),
    getInventory: vi.fn().mockRejectedValue(new Error("not available")),
  };
});

import * as api from "../lib/api";
import { store } from "../lib/stores.svelte";
import ConnectionModal from "./ConnectionModal.svelte";
import ImportModal from "./ImportModal.svelte";
import NewConnectionPickerModal from "./NewConnectionPickerModal.svelte";
import SnippetsPanel from "./SnippetsPanel.svelte";

const mocked = vi.mocked(api);
const settle = () => new Promise((resolve) => setTimeout(resolve, 20));

afterEach(() => {
  store.closeConnectionForm();
  store.importModalOpen = false;
  store.newConnectionPickerOpen = false;
  cleanup();
  vi.restoreAllMocks();
});

const secretOf = (label: string, needs_unlock = false) =>
  ({ has_password: true, needs_unlock, backend_id: "bitwarden", backend_label: label }) as never;

function open(id: string): void {
  store.editingConnection = { id, name: id } as never;
  store.connectionModalOpen = true;
}

it("drops the answers for a connection whose form was closed", async () => {
  const answer: Record<string, () => void> = {};
  mocked.getConnectionDetail.mockImplementation(
    (id) =>
      new Promise((resolve) => {
        answer[id] = () => resolve({ ...api.createEmptyConnectionDetail(), id, name: id, host: id });
      }),
  );
  mocked.checkConnectionSecret.mockImplementation(
    (id) =>
      new Promise((resolve) => {
        answer[`vault ${id}`] = () => resolve(secretOf(`Vault of ${id}`));
      }),
  );
  render(ConnectionModal);
  open("A");
  await settle();
  store.closeConnectionForm();
  await settle();
  open("B");
  await settle();
  for (const key of ["B", "vault B", "A", "vault A"]) {
    answer[key]();
    await settle();
  }
  expect(screen.getByLabelText<HTMLInputElement>("Connection name").value).toBe("B");
  expect(document.body.textContent).not.toContain("Vault of A");
});

it("unlocks the vault to save a password, and otherwise keeps the form", async () => {
  const input = { ...api.createEmptyConnectionDetail(), name: "srv", host: "srv" };
  mocked.saveConnectionDetail.mockResolvedValue({
    connection_id: "new",
    inventory: { config_dir: "", platform: "macos", groups: [], connections: [], warnings: [] },
  } as never);
  mocked.checkConnectionSecret.mockResolvedValue(secretOf("Vault", true));
  mocked.storeConnectionSecret.mockReset().mockResolvedValue("Vault");
  store.connectionModalOpen = true;

  const refused = store.persistConnectionDetail(input, "pw");
  await vi.waitFor(() => expect(store.vaultUnlockPrompt).not.toBeNull());
  store.resolveVaultUnlockPrompt(false);
  expect(await refused).toBe(false);
  expect(store.connectionModalOpen).toBe(true);
  expect(api.storeConnectionSecret).not.toHaveBeenCalled();
  // So that saving again changes the same connection.
  expect(input.id).toBe("new");

  const saved = store.persistConnectionDetail(input, "pw");
  await vi.waitFor(() => expect(store.vaultUnlockPrompt).not.toBeNull());
  store.resolveVaultUnlockPrompt(true);
  expect(await saved).toBe(true);
  expect(api.storeConnectionSecret).toHaveBeenCalledTimes(1);
});

it("asks to unlock one vault at a time, and asks again only if it is still locked", async () => {
  const input = (name: string) => ({ ...api.createEmptyConnectionDetail(), name, host: name });
  mocked.saveConnectionDetail.mockImplementation(async (detail) => ({
    connection_id: detail.name,
    inventory: { config_dir: "", platform: "macos", groups: [], connections: [], warnings: [] },
  }) as never);
  mocked.checkConnectionSecret.mockResolvedValue(secretOf("Vault", true));
  mocked.storeConnectionSecret.mockReset().mockResolvedValue("Vault");
  const first = store.persistConnectionDetail(input("one"), "pw");
  await vi.waitFor(() => expect(store.vaultUnlockPrompt?.connectionName).toBe("one"));
  const second = store.persistConnectionDetail(input("two"), "pw");
  await settle();
  expect(store.vaultUnlockPrompt?.connectionName).toBe("one");
  mocked.checkConnectionSecret.mockResolvedValue(secretOf("Vault", false));
  store.resolveVaultUnlockPrompt(true);
  expect(await Promise.all([first, second])).toEqual([true, true]);
  expect(store.vaultUnlockPrompt).toBeNull();
});

it("does not close the next form when a slow save ends", async () => {
  let finish = (): void => undefined;
  const save = vi.spyOn(store, "persistConnectionDetail").mockImplementation(
    () => new Promise((resolve) => (finish = () => resolve(true))),
  );
  render(ConnectionModal);
  store.openConnectionFormWithProtocol("ssh", 22);
  await settle();
  await fireEvent.input(screen.getByLabelText("Connection name"), { target: { value: "slow" } });
  for (const field of document.querySelectorAll(".cm-input.lg")) {
    await fireEvent.input(field, { target: { value: "slow" } });
  }
  await fireEvent.submit(document.querySelector("form")!);
  await vi.waitFor(() => expect(save).toHaveBeenCalled());
  store.closeConnectionForm();
  await settle();
  store.openConnectionFormWithProtocol("ssh", 22);
  await settle();
  finish();
  await settle();
  expect(store.connectionModalOpen).toBe(true);
  store.closeConnectionForm();
  save.mockRestore();
});

it("does not test what has no server", async () => {
  render(ConnectionModal);
  store.openConnectionFormWithProtocol("serial", 0);
  await settle();
  expect(screen.getByRole<HTMLButtonElement>("button", { name: /Test Connection/ }).disabled).toBe(true);
});

it("leaves Enter to the button that has the focus", async () => {
  const run = vi.spyOn(store, "runConnectionImport").mockResolvedValue(null as never);
  render(ImportModal);
  store.importModalOpen = true;
  await screen.findByText("SSH Config");
  await fireEvent.keyDown(screen.getByRole("button", { name: "Cancel" }), { key: "Enter" });
  expect(run).not.toHaveBeenCalled();
  await fireEvent.keyDown(document.body, { key: "Enter" });
  expect(run).toHaveBeenCalledTimes(1);

  const form = vi.spyOn(store, "openConnectionFormWithProtocol").mockImplementation(() => {});
  render(NewConnectionPickerModal);
  store.newConnectionPickerOpen = true;
  await fireEvent.keyDown(await screen.findByRole("button", { name: /Advanced/ }), { key: "Enter" });
  expect(form).not.toHaveBeenCalled();
});

it("says which snippets of a renamed folder were not moved", async () => {
  store.snippets = [
    { id: "s1", name: "one", command: "ls", category: "Ops", description: null, tags: [], confirm_before_run: false },
  ] as never;
  mocked.saveSnippet.mockRejectedValue(new Error("disk full"));
  render(SnippetsPanel);
  await fireEvent.contextMenu(await screen.findByText("Ops"));
  await fireEvent.click(await screen.findByText(/^Rename/));
  const field = await screen.findByDisplayValue("Ops");
  await fireEvent.input(field, { target: { value: "Dev" } });
  await fireEvent.blur(field);
  await vi.waitFor(() => expect(store.toast?.message).toBe("1 item was not moved: disk full"));
  expect(store.toast?.kind).toBe("error");
});
