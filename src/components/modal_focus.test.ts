import { cleanup, fireEvent, render, screen } from "@testing-library/svelte";
import { tick } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

vi.mock("../lib/api", async (importOriginal) => {
  const actual = await importOriginal<typeof import("../lib/api")>();
  return {
    ...actual,
    getConnectionDetail: vi.fn(),
    getVaultStatus: vi.fn().mockRejectedValue(new Error("not available")),
    checkConnectionSecret: vi.fn().mockRejectedValue(new Error("not available")),
    revealConnectionSecret: vi.fn(),
    getSshAgentInfo: vi.fn().mockRejectedValue(new Error("not available")),
  };
});

import * as api from "../lib/api";
import { dialogs } from "../lib/dialogs.svelte";
import { paneModalFocus } from "../lib/modalFocus";
import { store } from "../lib/stores.svelte";
import type { ConnectionDto } from "../lib/types";
import ConnectionModal from "./ConnectionModal.svelte";
import DialogHost from "./DialogHost.svelte";
import FolderModal from "./FolderModal.svelte";
import GroupModal from "./GroupModal.svelte";
import HostKeyModal from "./HostKeyModal.svelte";
import WorkspaceModal from "./WorkspaceModal.svelte";

const frames = () =>
  new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(() => requestAnimationFrame(done))));
const press = (key: string, shiftKey = false) =>
  fireEvent.keyDown(document.activeElement ?? document.body, { key, shiftKey });

let outside: HTMLButtonElement;

beforeEach(() => {
  outside = document.createElement("button");
  document.body.append(outside);
  outside.focus();
});

afterEach(() => {
  store.closeConnectionForm();
  store.groupModalOpen = false;
  store.folderForm = null;
  store.closeWorkspaceModal();
  store.hostKeyPrompt = null;
  while (dialogs.current) dialogs.cancel();
  cleanup();
  outside.remove();
});

describe("Tab in a dialog", () => {
  it("goes round the host key question, presses nothing by itself, and gives the focus back", async () => {
    render(HostKeyModal);
    store.hostKeyPrompt = {
      status: "unknown",
      host: "web.example.com",
      port: 22,
      known_hosts_name: "web.example.com",
      fingerprint: "SHA256:x",
    } as unknown as typeof store.hostKeyPrompt;
    await tick();
    await frames();
    const dialog = screen.getByRole("dialog");
    expect(document.activeElement).toBe(dialog);

    const buttons = Array.from(dialog.querySelectorAll("button"));
    for (const button of [...buttons, buttons[0]]) {
      await press("Tab");
      expect(document.activeElement).toBe(button);
    }
    await press("Tab", true);
    expect(document.activeElement).toBe(buttons.at(-1));

    // Even when the focus has got out of it.
    outside.focus();
    await press("Tab");
    expect(document.activeElement).toBe(buttons[0]);

    store.hostKeyPrompt = null;
    await tick();
    await tick();
    expect(document.activeElement).toBe(outside);
  });

  it("stays in the question that is in front of a form", async () => {
    render(GroupModal);
    render(DialogHost);
    store.groupModalOpen = true;
    await tick();
    await frames();
    void dialogs.confirm({ title: "Sure?", message: "", danger: true });
    await tick();
    await tick();
    const question = screen.getByRole("alertdialog");
    for (let i = 0; i < 4; i += 1) {
      await press("Tab");
      expect(question.contains(document.activeElement)).toBe(true);
    }
  });

  it("is left alone outside a dialog that covers one pane only", async () => {
    const pane = document.createElement("div");
    pane.innerHTML = "<button></button>";
    document.body.append(pane);
    const close = paneModalFocus(pane);
    outside.focus();
    // `fireEvent` answers false when the key has been taken.
    expect(await press("Tab")).toBe(true);
    pane.querySelector("button")!.focus();
    expect(await press("Tab")).toBe(false);
    close();
    pane.remove();
  });
});

describe("Escape in a form", () => {
  const forms = [
    {
      name: "connection",
      open: () => store.openConnectionFormWithProtocol("ssh", 22),
      isOpen: () => store.connectionModalOpen,
    },
    {
      name: "group",
      open: () => {
        store.groupModalOpen = true;
      },
      isOpen: () => store.groupModalOpen,
    },
    {
      name: "workspace",
      open: () => {
        store.workspaceModalOpen = true;
      },
      isOpen: () => store.workspaceModalOpen,
    },
  ];

  it.each(forms)("asks before losing what was typed: $name", async ({ open, isOpen }) => {
    render(ConnectionModal);
    render(GroupModal);
    render(WorkspaceModal);
    open();
    await tick();
    await frames();
    const field = document.querySelector<HTMLInputElement>("form input[type=text], .wm-modal input")!;

    await fireEvent.input(field, { target: { value: "typed" } });
    await fireEvent.keyDown(window, { key: "Escape" });
    expect(dialogs.current?.options.message).toContain("typed");
    dialogs.cancel();
    await tick();
    expect(isOpen()).toBe(true);
    expect(field.value).toBe("typed");

    await fireEvent.keyDown(window, { key: "Escape" });
    dialogs.accept();
    await vi.waitFor(() => expect(isOpen()).toBe(false));

    // As it was when it opened: nothing to ask.
    open();
    await tick();
    await frames();
    const again = document.querySelector<HTMLInputElement>("form input[type=text], .wm-modal input")!;
    await fireEvent.input(again, { target: { value: "typed" } });
    await fireEvent.input(again, { target: { value: "" } });
    await fireEvent.keyDown(window, { key: "Escape" });
    expect(dialogs.current).toBeNull();
    expect(isOpen()).toBe(false);
  });

  it("does not take a stored password that was only shown for a change", async () => {
    vi.mocked(api.getConnectionDetail).mockResolvedValue({
      ...api.createEmptyConnectionDetail("ssh", 22),
      id: "web",
      name: "web",
      host: "web.example.com",
      password_source: "vault",
    });
    vi.mocked(api.revealConnectionSecret).mockResolvedValue({
      found: true,
      password: "stored",
    } as Awaited<ReturnType<typeof api.revealConnectionSecret>>);
    render(ConnectionModal);
    store.openEditConnectionModal({ id: "web", name: "web", protocol: "ssh", port: 22 } as ConnectionDto);
    await screen.findByDisplayValue("web");
    await tick();
    await fireEvent.click(screen.getByLabelText("Show password"));
    await screen.findByDisplayValue("stored");
    await fireEvent.keyDown(window, { key: "Escape" });
    expect(dialogs.current).toBeNull();
    expect(store.connectionModalOpen).toBe(false);
  });

  it("asks in the folder wizards too", async () => {
    render(FolderModal);
    store.openFolderForm("proxmox");
    await tick();
    await frames();
    const field = document.querySelector<HTMLInputElement>("form input[type=text]")!;
    await fireEvent.input(field, { target: { value: "Lab" } });
    await fireEvent.keyDown(window, { key: "Escape" });
    expect(dialogs.current?.options.message).toContain("Lab");
    expect(store.folderForm).not.toBeNull();
  });
});
