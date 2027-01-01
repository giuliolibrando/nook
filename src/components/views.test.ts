import { cleanup, fireEvent, render, screen } from "@testing-library/svelte";
import { tick } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type {
  AppTab,
  ConnectionDetailDto,
  DesktopEvent,
  SftpTransferProgressDto,
  SftpTransferResultDto,
} from "../lib/types";

const mockedApi = vi.hoisted(() => ({
  openExternalUrl: vi.fn().mockResolvedValue(undefined),
  copyTextNative: vi.fn().mockResolvedValue(undefined),
  sftpListLocal: vi.fn().mockResolvedValue({
    path: "/tmp/local",
    parent: "/tmp",
    entries: [
      {
        name: ".secret",
        path: "/tmp/local/.secret",
        is_dir: false,
        is_symlink: false,
        size: 10,
        modified: "2026-12-21",
        permissions: "-rw-------",
      },
      {
        name: "report.txt",
        path: "/tmp/local/report.txt",
        is_dir: false,
        is_symlink: false,
        size: 512,
        modified: "2026-12-21",
        permissions: "-rw-r--r--",
      },
    ],
  }),
  sftpListRemote: vi.fn().mockResolvedValue({
    path: "/home/ops",
    parent: "/home",
    entries: [
      {
        name: "deploy.sh",
        path: "/home/ops/deploy.sh",
        is_dir: false,
        is_symlink: false,
        size: 2048,
        modified: "2026-12-21",
        permissions: "-rwxr-xr-x",
      },
    ],
  }),
  sftpLinkedFolders: vi.fn().mockResolvedValue([]),
  sftpTransfer: vi.fn(),
  beginDrop: vi.fn(),
  addDroppedPart: vi.fn().mockResolvedValue(undefined),
  endDrop: vi.fn().mockResolvedValue(undefined),
  sftpRenameLocal: vi.fn().mockResolvedValue(true),
  sftpCancelTransfer: vi.fn().mockResolvedValue(true),
  sftpClose: vi.fn().mockResolvedValue(undefined),
  sftpDeleteRemote: vi.fn().mockResolvedValue(undefined),
  sftpMkdirRemote: vi.fn().mockResolvedValue(undefined),
  sftpReadRemoteFile: vi.fn().mockResolvedValue("#!/bin/sh\necho hi\n"),
  sftpChmodRemote: vi.fn().mockResolvedValue(undefined),
  startDesktopSession: vi.fn().mockImplementation(
    async (_input: unknown, _onFrame: unknown, onEvent: (ev: DesktopEvent) => void) => {
      onEvent({ type: "connected", width: 1280, height: 720, protocol: "rdp" });
      return { session_id: "desk-1", protocol: "rdp" };
    },
  ),
  closeDesktopSession: vi.fn().mockResolvedValue(undefined),
  desktopRefresh: vi.fn().mockResolvedValue(undefined),
  desktopSetVisible: vi.fn().mockResolvedValue(undefined),
  desktopResize: vi.fn().mockResolvedValue(undefined),
}));

vi.mock("../lib/api", async (importOriginal) => {
  const actual = await importOriginal<typeof import("../lib/api")>();
  return {
    ...actual,
    beginDrop: mockedApi.beginDrop,
    addDroppedPart: mockedApi.addDroppedPart,
    endDrop: mockedApi.endDrop,
    getConnectionDetail: vi.fn().mockRejectedValue(new Error("not found")),
    getInventory: vi.fn().mockResolvedValue({
      config_dir: "/tmp/nook-test",
      platform: "macos",
      groups: [],
      connections: [],
      warnings: [],
    }),
    getSnippets: vi.fn().mockResolvedValue([]),
    getHistory: vi.fn().mockResolvedValue([]),
    getSettings: vi.fn().mockResolvedValue({ ...actual.DEFAULT_SETTINGS }),
    listTerminalThemes: vi.fn().mockResolvedValue(["Follow System", "Nord"]),
    detectClientsTools: vi.fn().mockResolvedValue({
      core_clients: [],
      container_clients: [],
      openh264_available: false,
    }),
    getSshAgentInfo: vi.fn().mockResolvedValue({
      running: false,
      socket_path: null,
      loaded_keys: [],
      available_keys: [],
      error: null,
    }),
    getVaultStatus: vi.fn().mockResolvedValue({
      preferred_backend: "macos_keychain",
      preferred_backend_label: "macOS Keychain",
      enable_fallback: false,
      kdbx_enabled: false,
      kdbx_path: null,
      kdbx_unlocked: false,
      bitwarden_unlocked: false,
      bitwarden_server_url: null,
      onepassword_unlocked: false,
      passbolt_unlocked: false,
      portable_unlocked: false,
      pass_store_dir: null,
      available_backends: [],
      detected_managers: [],
      backend_profiles: [],
    }),
    checkConnectionSecret: vi.fn().mockResolvedValue({
      has_password: false,
      username: null,
      domain: null,
      password_source: "prompt",
      backend_id: "macos_keychain",
      backend_label: "macOS Keychain",
      needs_unlock: false,
    }),
    revealConnectionSecret: vi.fn().mockResolvedValue({
      needs_unlock: false,
      found: false,
      password: null,
      backend_id: "macos_keychain",
      backend_label: "macOS Keychain",
    }),
    closeDesktopSession: vi.fn().mockResolvedValue(undefined),
    closePty: vi.fn().mockResolvedValue(undefined),
    stopMonitoring: vi.fn().mockResolvedValue(undefined),
    setGroupExpanded: vi.fn().mockResolvedValue(undefined),
    openExternalUrl: mockedApi.openExternalUrl,
    copyTextNative: mockedApi.copyTextNative,
    sftpListLocal: mockedApi.sftpListLocal,
    sftpListRemote: mockedApi.sftpListRemote,
    sftpLinkedFolders: mockedApi.sftpLinkedFolders,
    sftpTransfer: mockedApi.sftpTransfer,
    sftpRenameLocal: mockedApi.sftpRenameLocal,
    sftpCancelTransfer: mockedApi.sftpCancelTransfer,
    sftpClose: mockedApi.sftpClose,
    sftpDeleteRemote: mockedApi.sftpDeleteRemote,
    sftpMkdirRemote: mockedApi.sftpMkdirRemote,
    sftpReadRemoteFile: mockedApi.sftpReadRemoteFile,
    sftpChmodRemote: mockedApi.sftpChmodRemote,
    startDesktopSession: mockedApi.startDesktopSession,
    desktopRefresh: mockedApi.desktopRefresh,
    desktopSetVisible: mockedApi.desktopSetVisible,
    desktopResize: mockedApi.desktopResize,
  };
});

import App from "../App.svelte";
import { createEmptyConnectionDetail } from "../lib/api";
import { dialogs } from "../lib/dialogs.svelte";
import { store } from "../lib/stores.svelte";
import ActivityRail from "./ActivityRail.svelte";
import ConnAutomationSection from "./connection/ConnAutomationSection.svelte";
import RemoteDesktopView from "./RemoteDesktopView.svelte";
import SftpBrowserView from "./SftpBrowserView.svelte";
import WebBookmarkView from "./WebBookmarkView.svelte";

function resetAll(): void {
  store.platform = "macos";
  store.loading = false;
  store.loadError = null;
  store.sidebarOpen = true;
  store.activeRail = "connections";
  store.settingsOpen = false;
  store.quickConnectOpen = false;
  store.commandPaletteOpen = false;
  store.importModalOpen = false;
  store.newConnectionPickerOpen = false;
  store.connectionModalOpen = false;
  store.groupModalOpen = false;
  store.groups = [];
  store.connections = [];
  store.snippets = [];
  store.history = [];
  store.tabs = [{ id: "welcome", kind: "welcome", title: "Welcome", status: "connected" }];
  store.activeTabId = "welcome";
  store.closeSplit();
}

beforeEach(() => {
  vi.clearAllMocks();
  mockedApi.sftpTransfer.mockResolvedValue({
    files_done: 1,
    files_total: 1,
    skipped: 0,
    cancelled: false,
    conflicts: [],
  });
  resetAll();
  if (typeof globalThis.ResizeObserver === "undefined") {
    globalThis.ResizeObserver = class {
      observe(): void {}
      unobserve(): void {}
      disconnect(): void {}
    } as unknown as typeof ResizeObserver;
  }
});

afterEach(() => {
  cleanup();
});

describe("Svelte 5 Views, Sub-panels & Full App Shell Integration", () => {
  it("SftpBrowserView loads local & remote listings, hides dotfiles by default, and uploads selected file", async () => {
    const sftpTab: AppTab = {
      id: "sftp-1",
      kind: "sftp",
      title: "SFTP: Edge",
      connectionId: "conn-1",
      protocol: "sftp",
      status: "connected",
    };
    render(SftpBrowserView, { props: { tab: sftpTab, visible: true } });

    expect(await screen.findByText("report.txt")).toBeTruthy();
    expect(await screen.findByText("deploy.sh")).toBeTruthy();
    // Hidden file `.secret` is filtered out until toggled
    expect(screen.queryByText(".secret")).toBeNull();

    // Right-click local file and trigger Upload from context menu
    await fireEvent.contextMenu(screen.getByText("report.txt"));
    await fireEvent.click(screen.getByRole("menuitem", { name: /^Upload$/i }));
    await vi.waitFor(() => {
      expect(mockedApi.sftpTransfer).toHaveBeenCalledWith(
        { browserId: expect.any(String), connectionId: "conn-1" },
        expect.any(String),
        "upload",
        [{ path: "/tmp/local/report.txt", is_dir: false, size: 512 }],
        "/home/ops",
        false,
        expect.any(Function),
      );
    });

    // Right-click remote file to verify all context menu actions & Properties modal
    await fireEvent.contextMenu(screen.getByText("deploy.sh"));
    expect(screen.getByRole("menuitem", { name: /^Download$/i })).toBeTruthy();
    expect(screen.getByRole("menuitem", { name: /Download to/i })).toBeTruthy();
    expect(screen.getByRole("menuitem", { name: /View \/ Edit/i })).toBeTruthy();
    expect(screen.getByRole("menuitem", { name: /Open with/i })).toBeTruthy();
    expect(screen.getByRole("menuitem", { name: /Permissions \(chmod\)/i })).toBeTruthy();
    await fireEvent.click(screen.getByRole("menuitem", { name: /^Properties$/i }));
    expect(await screen.findByText("/home/ops/deploy.sh")).toBeTruthy();
  });

  describe("SftpBrowserView with several files", () => {
    const entry = (name: string, is_dir = false) => ({
      name,
      path: `/home/ops/${name}`,
      is_dir,
      is_symlink: false,
      size: is_dir ? 4096 : 1000,
      modified: "2026-12-21",
      permissions: is_dir ? "drwxr-xr-x" : "-rw-r--r--",
    });
    const item = ({ path, is_dir, size }: ReturnType<typeof entry>) => ({ path, is_dir, size });
    const [logs, a, b, c] = [entry("logs", true), entry("a.txt"), entry("b.txt"), entry("c.txt")];

    async function openBrowser() {
      mockedApi.sftpListRemote.mockResolvedValueOnce({
        path: "/home/ops",
        parent: "/home",
        entries: [logs, a, b, c],
      });
      const view = render(SftpBrowserView, {
        props: {
          tab: {
            id: "sftp-many",
            kind: "sftp",
            title: "SFTP: Edge",
            connectionId: "conn-1",
            protocol: "sftp",
            status: "connected",
          },
          visible: true,
        },
      });
      await screen.findByText("a.txt");
      return view;
    }

    it("shows as connected only once the server answers", async () => {
      const shown = vi.spyOn(store, "updateTabState");
      mockedApi.sftpListRemote.mockRejectedValueOnce(new Error("refused"));
      const { unmount } = await openBrowser().catch(() => ({ unmount: () => {} }));
      await screen.findByText("refused");
      expect(shown.mock.calls.map((c) => c[1].status)).toEqual(["connecting", "exited"]);
      await fireEvent.click(screen.getByRole("button", { name: "Retry" }));
      await vi.waitFor(() => expect(shown).toHaveBeenLastCalledWith("sftp-many", { status: "connected" }));
      unmount();
      shown.mockRestore();
    });

    it("keeps the folder on screen when another cannot be opened", async () => {
      await openBrowser();
      const toast = vi.spyOn(store, "showToast").mockImplementation(() => {});
      mockedApi.sftpListRemote.mockRejectedValueOnce(new Error("Permission denied"));
      const field = screen.getByLabelText<HTMLInputElement>("Remote directory path");
      await fireEvent.input(field, { target: { value: "/root" } });
      await fireEvent.submit(field.closest("form")!);
      await vi.waitFor(() => expect(toast).toHaveBeenCalledWith("Permission denied", "error"));
      expect(screen.getByText("a.txt")).toBeTruthy();
      expect(field.value).toBe("/home/ops");
      toast.mockRestore();
    });

    it("opens a link to a folder as a folder", async () => {
      const link = { ...entry("current"), is_symlink: true };
      mockedApi.sftpLinkedFolders.mockResolvedValueOnce([link.path]);
      mockedApi.sftpListRemote.mockResolvedValueOnce({ path: "/home/ops", parent: "/home", entries: [link] });
      render(SftpBrowserView, {
        props: {
          tab: { id: "sftp-link", kind: "sftp", title: "SFTP", connectionId: "conn-1", protocol: "sftp", status: "connected" },
          visible: true,
        },
      });
      const name = await screen.findByText("current");
      await vi.waitFor(() => expect(mockedApi.sftpLinkedFolders).toHaveBeenCalled());
      await new Promise((done) => setTimeout(done));
      mockedApi.sftpListRemote.mockResolvedValueOnce({ path: link.path, parent: "/home/ops", entries: [a] });
      await fireEvent.dblClick(name);
      await screen.findByText("a.txt");
      expect(mockedApi.sftpListRemote.mock.lastCall).toContain(link.path);
    });

    it("is used with the keyboard", async () => {
      await openBrowser();
      const selected = () => [...document.querySelectorAll("tr.selected .entry-name")].map((e) => e.textContent);
      const press = (key: string, shiftKey = false) => fireEvent.keyDown(document.activeElement!, { key, shiftKey });
      screen.getByRole("region", { name: "Remote file list" }).focus();
      await press("ArrowDown");
      expect(selected()).toEqual(["logs"]);
      mockedApi.sftpListRemote.mockResolvedValueOnce({ path: "/home/ops/logs", parent: "/home/ops", entries: [a, b, c] });
      await press("Enter");
      await vi.waitFor(() => expect(screen.queryByText("logs")).toBeNull());
      await press("End");
      await press("ArrowUp", true);
      expect(selected()).toEqual(["b.txt", "c.txt"]);
      screen.getByRole("region", { name: "Local file list" }).focus();
      await vi.waitFor(() => expect(selected()).toEqual([]));
    });

    it("downloads a selection, shows its progress and cancels it", async () => {
      let report: (p: SftpTransferProgressDto) => void = () => {};
      let finish: (r: SftpTransferResultDto) => void = () => {};
      mockedApi.sftpTransfer.mockImplementation((_browser, _id, _direction, _items, _dir, _overwrite, onProgress) => {
        report = onProgress;
        return new Promise((resolve) => (finish = resolve));
      });
      await openBrowser();

      await fireEvent.click(screen.getByText("a.txt"));
      await fireEvent.click(screen.getByText("c.txt"), { shiftKey: true });
      await fireEvent.click(screen.getByText("b.txt"), { metaKey: true });
      await fireEvent.click(screen.getByText("logs"), { metaKey: true });
      expect(screen.getByText("3 selected")).toBeTruthy();

      await fireEvent.contextMenu(screen.getByText("c.txt"));
      expect(screen.getByRole("menuitem", { name: "Rename" })).toHaveProperty("disabled", true);
      await fireEvent.click(screen.getByRole("menuitem", { name: "Download 3 Items" }));
      await vi.waitFor(() => expect(mockedApi.sftpTransfer).toHaveBeenCalledOnce());
      const [browser, transferId, direction, items, destDir] = mockedApi.sftpTransfer.mock.calls[0];
      expect(browser.connectionId).toBe("conn-1");
      expect(direction).toBe("download");
      expect(items).toEqual([logs, a, c].map(item));
      expect(destDir).toBe("/tmp/local");
      expect(screen.getByText("Preparing…")).toBeTruthy();
      expect(store.activeSessionCount()).toBe(0);
      expect(store.sftpTransferTabs).toEqual(["sftp-many"]);

      report({
        files_done: 1,
        files_total: 4,
        bytes_done: 512,
        bytes_total: 2048,
        current: "c.txt",
        rate: "1.5MB/s",
      });
      expect(await screen.findByText("File 2 of 4 · 512 B of 2.0 KB · 1.5MB/s")).toBeTruthy();
      expect(screen.getByText("25%")).toBeTruthy();

      await fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
      expect(mockedApi.sftpCancelTransfer).toHaveBeenCalledWith(transferId);
      expect(screen.getByText("Cancelling…")).toBeTruthy();
      finish({ files_done: 1, files_total: 4, skipped: 0, cancelled: true, conflicts: [] });
      await vi.waitFor(() => expect(screen.queryByText("Cancelling…")).toBeNull());
      expect(store.sftpTransferTabs).toEqual([]);
    });

    it("is busy while it reads dropped files, and sends nothing once the tab is closed", async () => {
      let ready: (dir: string) => void = () => {};
      mockedApi.beginDrop.mockImplementation(() => new Promise((resolve) => (ready = resolve)));
      const sent = { files_done: 1, files_total: 1, skipped: 0, cancelled: false, conflicts: [] };
      mockedApi.sftpTransfer.mockResolvedValueOnce(sent);
      const file = { name: "new.txt", size: 0, slice: () => ({ arrayBuffer: async () => new ArrayBuffer(0) }) };
      const drop = async (row: string) => {
        const items = [{ kind: "file", webkitGetAsEntry: () => null, getAsFile: () => file }];
        const event = new Event("drop", { bubbles: true, cancelable: true });
        Object.assign(event, { dataTransfer: { types: ["Files"], items } });
        await fireEvent(await screen.findByText(row), event);
      };

      const view = await openBrowser();
      await drop("a.txt");
      expect(store.sftpTransferTabs).toEqual(["sftp-many"]);
      ready("/tmp/drop");
      await vi.waitFor(() => expect(mockedApi.sftpTransfer).toHaveBeenCalledOnce());
      await vi.waitFor(() => expect(store.sftpTransferTabs).toEqual([]));

      mockedApi.endDrop.mockClear();
      // The list was read again after the upload.
      await drop("deploy.sh");
      view.unmount();
      ready("/tmp/drop");
      await vi.waitFor(() => expect(mockedApi.endDrop).toHaveBeenCalledOnce());
      expect(mockedApi.sftpTransfer).toHaveBeenCalledOnce();
      expect(store.sftpTransferTabs).toEqual([]);
    });

    const chooseFromMenu = async (row: string, action: string) => {
      await fireEvent.contextMenu(screen.getByText(row));
      await fireEvent.click(screen.getByRole("menuitem", { name: action }));
    };
    const answerPrompt = async (value: string, button: string) => {
      await fireEvent.input(document.querySelector("#sftp-prompt-input")!, { target: { value } });
      await fireEvent.click(screen.getByRole("button", { name: button }));
    };

    it("asks before overwriting files in a folder that is not shown", async () => {
      const conflict = {
        files_done: 0,
        files_total: 1,
        skipped: 0,
        cancelled: false,
        conflicts: ["/tmp/other/a.txt"],
      };
      mockedApi.sftpTransfer.mockResolvedValueOnce(conflict).mockResolvedValueOnce(conflict);
      await openBrowser();
      const overwriteFlags = () => mockedApi.sftpTransfer.mock.calls.map((call) => call[5]);

      await chooseFromMenu("a.txt", "Download to...");
      await answerPrompt("/tmp/other", "Download");
      await vi.waitFor(() => expect(dialogs.current?.options).toHaveProperty("detail", "/tmp/other/a.txt"));
      dialogs.cancel();
      await vi.waitFor(() => expect(screen.queryByText("Preparing…")).toBeNull());
      expect(overwriteFlags()).toEqual([false]);

      await chooseFromMenu("a.txt", "Download to...");
      await answerPrompt("/tmp/other", "Download");
      await vi.waitFor(() => expect(dialogs.current).toBeTruthy());
      dialogs.accept();
      await vi.waitFor(() => expect(overwriteFlags()).toEqual([false, false, true]));
      expect(mockedApi.sftpTransfer.mock.calls[2][4]).toBe("/tmp/other");
    });

    it("asks before a rename replaces another file", async () => {
      mockedApi.sftpRenameLocal.mockResolvedValueOnce(false);
      await openBrowser();
      await chooseFromMenu("report.txt", "Rename");
      await answerPrompt("notes.txt", "Rename");
      await vi.waitFor(() => expect(dialogs.current).toBeTruthy());
      const [from, to] = ["/tmp/local/report.txt", "/tmp/local/notes.txt"];
      expect(mockedApi.sftpRenameLocal.mock.calls).toEqual([[from, to, false]]);
      dialogs.accept();
      await vi.waitFor(() =>
        expect(mockedApi.sftpRenameLocal).toHaveBeenLastCalledWith(from, to, true),
      );
    });

    it("opens a terminal on the server of an SFTP connection", async () => {
      const conn = { ...store.connections[0], id: "c-sftp", name: "Files", protocol: "sftp" };
      store.connections = [...store.connections, conn];
      const tab: AppTab = {
        id: "sftp-shell",
        kind: "sftp",
        title: "SFTP: Files",
        connectionId: conn.id,
        protocol: "sftp",
        status: "connected",
      };
      store.tabs = [tab];
      render(SftpBrowserView, { props: { tab, visible: true } });
      const button = await screen.findByRole("button", { name: "SSH Terminal" });
      await fireEvent.click(button);
      await vi.waitFor(() => expect(store.tabs).toHaveLength(2));
      expect(store.tabs[1]).toMatchObject({
        kind: "terminal",
        protocol: "ssh",
        launch: { kind: "connection", connectionId: "c-sftp", asSsh: true },
      });
      await fireEvent.click(button);
      expect(store.tabs).toHaveLength(2);
    });

    it("asks before it discards unsaved edits", async () => {
      await openBrowser();
      const open = async () => {
        await chooseFromMenu("a.txt", "View / Edit");
        await screen.findByText("Up to date");
        return document.querySelector<HTMLTextAreaElement>("textarea.code-editor")!;
      };
      const isOpen = () => document.querySelector("textarea.code-editor") !== null;

      await open();
      await fireEvent.keyDown(window, { key: "Escape" });
      expect(dialogs.current).toBeNull();
      expect(isOpen()).toBe(false);

      const editor = await open();
      await fireEvent.input(editor, { target: { value: "changed" } });
      const close = [
        () => fireEvent.keyDown(window, { key: "Escape" }),
        () => fireEvent.click(document.querySelector(".editor-card .x-btn")!),
        () => fireEvent.click(document.querySelector(".editor-card .foot-btns .m-btn")!),
      ];
      for (const attempt of close) {
        await attempt();
        await vi.waitFor(() => expect(dialogs.current).toBeTruthy());
        dialogs.cancel();
        await vi.waitFor(() => expect(dialogs.current).toBeNull());
        expect(isOpen()).toBe(true);
        expect(editor.value).toBe("changed");
      }

      // Closing the tab or the app would lose them too.
      store.settings = { ...store.settings, ui_confirm_close_connected_tab: false };
      const tab: AppTab = { id: "sftp-many", kind: "sftp", title: "SFTP: Edge", status: "connected" };
      store.tabs = [tab];
      const closing = store.closeTab(tab.id);
      await vi.waitFor(() => expect(dialogs.current?.options.message).toContain("a.txt"));
      dialogs.cancel();
      await closing;
      expect(store.tabs).toHaveLength(1);
      const quitting = store.confirmQuit();
      expect(dialogs.current?.options.message).toContain("a.txt");
      dialogs.cancel();
      expect(await quitting).toBe(false);

      await close[0]();
      await vi.waitFor(() => expect(dialogs.current).toBeTruthy());
      dialogs.accept();
      await vi.waitFor(() => expect(isOpen()).toBe(false));
      expect(await store.confirmQuit()).toBe(true);
    });

    it("asks once before deleting a selection", async () => {
      await openBrowser();
      await fireEvent.click(screen.getByText("logs"));
      await fireEvent.click(screen.getByText("b.txt"), { shiftKey: true });
      await fireEvent.contextMenu(screen.getByText("a.txt"));
      await fireEvent.click(screen.getByRole("menuitem", { name: "Delete 3 Items" }));

      expect(screen.getByText("/home/ops/logs/")).toBeTruthy();
      expect(screen.getByText("/home/ops/b.txt")).toBeTruthy();
      expect(mockedApi.sftpDeleteRemote).not.toHaveBeenCalled();
      await fireEvent.click(screen.getByRole("button", { name: "Delete" }));
      await vi.waitFor(() => expect(mockedApi.sftpDeleteRemote).toHaveBeenCalledOnce());
      expect(mockedApi.sftpDeleteRemote.mock.calls[0][1]).toEqual([logs, a, b].map(item));
    });

    it("leaves out selected files that the filter hides", async () => {
      await openBrowser();
      await fireEvent.click(screen.getByText("a.txt"));
      await fireEvent.click(screen.getByText("c.txt"), { shiftKey: true });
      await fireEvent.input(screen.getByPlaceholderText("Filter remote files..."), {
        target: { value: "b" },
      });
      await fireEvent.contextMenu(screen.getByText("b.txt"));
      expect(screen.getByRole("menuitem", { name: "Delete" })).toBeTruthy();
    });

    it("closes its connection with the view", async () => {
      const view = await openBrowser();
      const { browserId } = mockedApi.sftpListRemote.mock.calls[0][0];
      view.unmount();
      expect(mockedApi.sftpClose).toHaveBeenCalledWith(browserId);
    });
  });

  it("WebBookmarkView normalizes typed URLs and launches external system browser", async () => {
    const webTab: AppTab = {
      id: "web-1",
      kind: "web",
      title: "Proxmox UI",
      protocol: "web",
      status: "connected",
      webConfig: { url: "https://pve.local:8006", connectionId: "c-1" },
    };
    render(WebBookmarkView, { props: { tab: webTab, visible: true } });

    const addrInput = screen.getByDisplayValue("https://pve.local:8006") as HTMLInputElement;
    await fireEvent.input(addrInput, { target: { value: "status.internal" } });
    await fireEvent.click(screen.getByRole("button", { name: "Go" }));
    expect(addrInput.value).toBe("https://status.internal");

    await fireEvent.click(screen.getByRole("button", { name: /Open External/ }));
    expect(mockedApi.openExternalUrl).toHaveBeenCalledWith("https://status.internal");
  });

  it("ActivityRail switches sidebar panels and toggles Settings view without adding a tab", async () => {
    render(ActivityRail);

    await fireEvent.click(screen.getByRole("button", { name: /Snippets/ }));
    expect(store.activeRail).toBe("snippets");
    expect(store.sidebarOpen).toBe(true);

    await fireEvent.click(screen.getByRole("button", { name: /Quick Connect/ }));
    expect(store.quickConnectOpen).toBe(true);

    await fireEvent.click(screen.getByRole("button", { name: /Settings/ }));
    expect(store.settingsOpen).toBe(true);
    expect(store.tabs.some((t) => t.kind === "settings")).toBe(false);
  });

  it("RemoteDesktopView renders auth overlay and connects RDP session cleanly", async () => {
    const rdpTab: AppTab = {
      id: "desk-tab-1",
      kind: "desktop",
      title: "win-server",
      protocol: "rdp",
      status: "connecting",
      desktopConfig: {
        connectionId: null,
        protocol: "rdp",
        host: "10.0.1.50",
        port: 3389,
        username: "Administrator",
        domain: null,
        ignoreCertificate: true,
        nlaEnabled: true,
        viewOnly: false,
        scaleToFit: true,
      },
    };
    store.tabs = [...store.tabs, rdpTab];
    render(RemoteDesktopView, { props: { tab: rdpTab, visible: true, focused: true } });

    expect(screen.getByText(/10\.0\.1\.50/)).toBeTruthy();
    const connectBtn = screen.getByRole("button", { name: /Connect/i });
    await fireEvent.click(connectBtn);

    await vi.waitFor(() => {
      expect(mockedApi.startDesktopSession).toHaveBeenCalledTimes(1);
    });
    // Allow startDesktopSession promise resolution microtask to assign sessionId
    await new Promise((r) => setTimeout(r, 10));

    // Simulate connected + display_control_unavailable (e.g. xrdp resize fallback)
    const onEvent = mockedApi.startDesktopSession.mock.calls[0][2] as (ev: unknown) => void;
    onEvent({ type: "connected", width: 1280, height: 720, protocol: "rdp" });
    onEvent({ type: "display_control_unavailable", width: 1440, height: 900, layout_ignored: true });

    await vi.waitFor(
      () => {
        expect(mockedApi.startDesktopSession).toHaveBeenCalledTimes(2);
      },
      { timeout: 1500 },
    );
    const secondCallInput = mockedApi.startDesktopSession.mock.calls[1][0] as {
      width: number;
      height: number;
    };
    expect(secondCallInput.width).toBe(1440);
    expect(secondCallInput.height).toBe(900);

    // Text copied on the remote side reaches the clipboard, or the user is told.
    mockedApi.copyTextNative.mockRejectedValueOnce("no clipboard");
    await new Promise((r) => setTimeout(r, 10));
    const onNewEvent = mockedApi.startDesktopSession.mock.calls[1][2] as (ev: unknown) => void;
    onNewEvent({ type: "connected", width: 1440, height: 900, protocol: "rdp" });
    // The old session is over only now: the new one stays.
    onEvent({ type: "disconnected", reason: "closed" });
    expect(store.tabs.find((t) => t.id === "desk-tab-1")?.status).toBe("connected");
    onNewEvent({ type: "clipboard_text", text: "one" });
    await vi.waitFor(() => expect(store.toast?.message).toContain("no clipboard"));
    expect(mockedApi.copyTextNative).toHaveBeenCalledWith("one");
  });

  it("asks for the right size again when the tab was hidden during a resize the server ignored", async () => {
    const tab: AppTab = {
      id: "desk-tab-2",
      kind: "desktop",
      title: "xrdp",
      protocol: "rdp",
      status: "connecting",
      desktopConfig: {
        connectionId: null,
        protocol: "rdp",
        host: "10.0.1.51",
        port: 3389,
        username: "ops",
        domain: null,
        ignoreCertificate: true,
        nlaEnabled: true,
        viewOnly: false,
        scaleToFit: true,
      },
    };
    store.tabs = [...store.tabs, tab];
    mockedApi.startDesktopSession.mockClear();
    mockedApi.desktopResize.mockClear();
    const view = render(RemoteDesktopView, { props: { tab, visible: true, focused: true } });
    await fireEvent.click(screen.getByRole("button", { name: /Connect/i }));
    await vi.waitFor(() => expect(mockedApi.startDesktopSession).toHaveBeenCalledTimes(1));
    await new Promise((r) => setTimeout(r, 10));
    const onEvent = mockedApi.startDesktopSession.mock.calls[0][2] as (ev: unknown) => void;
    onEvent({ type: "connected", width: 800, height: 600, protocol: "rdp" });
    onEvent({ type: "display_control_ready" });
    await vi.waitFor(() => expect(mockedApi.desktopResize).toHaveBeenCalledTimes(1));

    await view.rerender({ visible: false });
    onEvent({ type: "display_control_unavailable", width: 1280, height: 720, layout_ignored: true });
    await new Promise((r) => setTimeout(r, 450));
    expect(mockedApi.startDesktopSession).toHaveBeenCalledTimes(1);

    await view.rerender({ visible: true });
    await vi.waitFor(() => expect(mockedApi.desktopResize).toHaveBeenCalledTimes(2));
  });

  it("keeps the typed desktop password and says so when it could not be saved", async () => {
    const tab: AppTab = {
      id: "desk-tab-3",
      kind: "desktop",
      title: "win",
      protocol: "rdp",
      status: "connecting",
      desktopConfig: {
        connectionId: "c-win",
        protocol: "rdp",
        host: "192.0.2.7",
        port: 3389,
        username: "ops",
        domain: null,
        ignoreCertificate: true,
        nlaEnabled: true,
        viewOnly: false,
        scaleToFit: true,
      },
    };
    store.tabs = [...store.tabs, tab];
    mockedApi.startDesktopSession.mockClear();
    mockedApi.startDesktopSession.mockResolvedValueOnce({
      session_id: "d-3",
      title: "win",
      protocol: "rdp",
      target_preview: "192.0.2.7:3389",
      vault_warning: "Bitwarden is locked. Unlock it first.",
    });
    render(RemoteDesktopView, { props: { tab, visible: true, focused: true } });
    const password = (await screen.findByPlaceholderText("Enter password")) as HTMLInputElement;
    await fireEvent.input(password, { target: { value: "typed" } });
    await fireEvent.click(screen.getByRole("checkbox", { name: /vault/i }));
    await fireEvent.click(screen.getByRole("button", { name: /^Connect/i }));
    await vi.waitFor(() => expect(store.toast?.message).toContain("Password not saved"));
    expect(store.toast?.kind).toBe("error");

    // Back at the sign-in form after the session ends, it is still there to try again.
    const onEvent = mockedApi.startDesktopSession.mock.calls[0][2] as (ev: unknown) => void;
    onEvent({ type: "disconnected", reason: "" });
    const again = (await screen.findByPlaceholderText("Enter password")) as HTMLInputElement;
    expect(again.value).toBe("typed");
  });

  it("closes a desktop session that starts after its tab was closed", async () => {
    const api = await import("../lib/api");
    const tab: AppTab = {
      id: "desk-late",
      kind: "desktop",
      title: "PC",
      protocol: "vnc",
      status: "connecting",
      desktopConfig: {
        connectionId: null,
        protocol: "vnc",
        host: "10.0.1.51",
        port: 5900,
        username: null,
        domain: null,
        ignoreCertificate: true,
        nlaEnabled: true,
        viewOnly: false,
        scaleToFit: true,
      },
    };
    let started: (value: { session_id: string; protocol: string }) => void = () => {};
    mockedApi.startDesktopSession.mockClear();
    mockedApi.startDesktopSession.mockImplementationOnce(
      () => new Promise((resolve) => (started = resolve)),
    );
    const view = render(RemoteDesktopView, { props: { tab, visible: true, focused: true } });
    await fireEvent.click(screen.getByRole("button", { name: /Connect/i }));
    await vi.waitFor(() => expect(mockedApi.startDesktopSession).toHaveBeenCalledTimes(1));
    view.unmount();
    vi.mocked(api.closeDesktopSession).mockClear();
    started({ session_id: "desk-late-1", protocol: "vnc" });
    await vi.waitFor(() => expect(api.closeDesktopSession).toHaveBeenCalledWith("desk-late-1"));
  });

  it("a desktop that stays in a hidden tab asks for no pictures until it is shown again", async () => {
    const tab: AppTab = {
      id: "tab-hidden-desktop",
      kind: "desktop",
      title: "PC",
      protocol: "rdp",
      status: "connecting",
      desktopConfig: {
        connectionId: null,
        protocol: "rdp",
        host: "10.0.1.52",
        port: 3389,
        username: null,
        domain: null,
        ignoreCertificate: true,
        nlaEnabled: true,
        viewOnly: false,
        scaleToFit: true,
      },
    };
    mockedApi.desktopSetVisible.mockClear();
    const view = render(RemoteDesktopView, { props: { tab, visible: true, focused: true } });
    await fireEvent.click(screen.getByRole("button", { name: /Connect/i }));
    await vi.waitFor(() => expect(screen.queryByRole("button", { name: /^Connect/i })).toBeNull());
    await view.rerender({ visible: false });
    await vi.waitFor(() => expect(mockedApi.desktopSetVisible).toHaveBeenCalledWith("desk-1", false), 3000);
    await view.rerender({ visible: true });
    await vi.waitFor(() => expect(mockedApi.desktopSetVisible).toHaveBeenLastCalledWith("desk-1", true));
    // Only passing by, it goes on.
    await view.rerender({ visible: false });
    await view.rerender({ visible: true });
    expect(mockedApi.desktopSetVisible).toHaveBeenCalledTimes(2);
  });

  it("ConnAutomationSection edits Pre-Connect and Post-Disconnect hooks", async () => {
    const draft: ConnectionDetailDto = createEmptyConnectionDetail("ssh", 22);
    render(ConnAutomationSection, { props: { draft } });

    expect(screen.getByText("Connection Hooks")).toBeTruthy();
    const preInput = screen.getByLabelText(/Pre-Connect Task/i) as HTMLInputElement;
    const postInput = screen.getByLabelText(/Post-Disconnect Task/i) as HTMLInputElement;
    await fireEvent.input(preInput, { target: { value: "touch /tmp/pre" } });
    await fireEvent.input(postInput, { target: { value: "touch /tmp/post" } });
    expect(draft.pre_connect_command).toBe("touch /tmp/pre");
    expect(draft.post_disconnect_command).toBe("touch /tmp/post");
  });

  it("App full shell handles global shortcuts (Ctrl+P, Ctrl+N, Ctrl+,, Esc, F9, Split) and hides Sidebar in Settings", async () => {
    render(App);

    // Ctrl+P opens Command Palette
    await fireEvent.keyDown(window, { key: "p", ctrlKey: true });
    expect(store.commandPaletteOpen).toBe(true);
    store.commandPaletteOpen = false;

    // Ctrl+N opens New Connection Picker
    await fireEvent.keyDown(window, { key: "n", ctrlKey: true });
    expect(store.newConnectionPickerOpen).toBe(true);
    store.newConnectionPickerOpen = false;

    // Ctrl+, opens dedicated Settings workspace view (hiding Sidebar, adding NO Settings tab)
    await fireEvent.keyDown(window, { key: ",", ctrlKey: true });
    expect(store.settingsOpen).toBe(true);
    expect(store.tabs.some((t) => t.kind === "settings")).toBe(false);
    expect(screen.queryByPlaceholderText("Search...")).toBeNull();

    // Escape closes Settings and restores Sidebar
    await fireEvent.keyDown(window, { key: "Escape" });
    expect(store.settingsOpen).toBe(false);
    expect(screen.getByPlaceholderText("Search...")).toBeTruthy();

    // F9 toggles Sidebar
    await fireEvent.keyDown(window, { key: "F9" });
    expect(store.sidebarOpen).toBe(false);

    // Ctrl+Shift+S activates Split Right
    await fireEvent.keyDown(window, { key: "s", ctrlKey: true, shiftKey: true });
    expect(store.splitMode).toBe("right");
  });

  it("App keeps the shortcuts away from the page behind an open form", async () => {
    render(App);
    store.tabs = [
      ...store.tabs,
      { id: "t-1", kind: "terminal", title: "edge", protocol: "ssh", status: "exited" },
    ];
    store.activeTabId = "t-1";
    const conn = { id: "c-9", name: "edge", host: "192.0.2.9", port: 22, protocol: "ssh", tags: [] };
    // Still loading: a form that cannot load its settings closes.
    vi.mocked((await import("../lib/api")).getConnectionDetail).mockReturnValueOnce(
      new Promise(() => {}),
    );
    store.openEditConnectionModal(conn as never);
    await tick();

    await fireEvent.keyDown(window, { key: "n", ctrlKey: true });
    expect(store.editingConnection?.id).toBe("c-9");
    expect(store.newConnectionPickerOpen).toBe(false);
    await fireEvent.keyDown(window, { key: "w", ctrlKey: true });
    expect(store.tabs.some((t) => t.id === "t-1")).toBe(true);
    await fireEvent.keyDown(window, { key: ",", ctrlKey: true });
    expect(store.settingsOpen).toBe(false);
    store.connectionModalOpen = false;
    store.editingConnection = null;
    await tick();

    // The palette still closes with its own shortcut.
    await fireEvent.keyDown(window, { key: "p", ctrlKey: true });
    await fireEvent.keyDown(window, { key: "p", ctrlKey: true });
    expect(store.commandPaletteOpen).toBe(false);
  });

  it("App edits the connection on screen, or the selected one from the list", async () => {
    render(App);
    await tick();
    const conn = (id: string) => ({ id, name: id, host: "192.0.2.9", port: 22, protocol: "ssh", tags: [] }) as never;
    store.connections = [conn("c-1"), conn("c-2")];
    store.expandedGroups = {};
    store.tabs = [{ id: "t-1", kind: "terminal", title: "c-1", protocol: "ssh", status: "exited", connectionId: "c-1" }];
    store.activeTabId = "t-1";
    await tick();
    store.selectedConnectionId = "c-2";
    const edit = vi.spyOn(store, "openEditConnectionModal").mockImplementation(() => {});
    (document.activeElement as HTMLElement | null)?.blur();
    await fireEvent.keyDown(window, { key: "e", ctrlKey: true });
    expect(edit).toHaveBeenLastCalledWith(expect.objectContaining({ id: "c-1" }));

    document.querySelector<HTMLElement>('[data-conn="c-2"]')?.focus();
    await fireEvent.keyDown(window, { key: "e", ctrlKey: true });
    expect(edit).toHaveBeenLastCalledWith(expect.objectContaining({ id: "c-2" }));
    edit.mockRestore();
  });

  it("App follows the shortcuts set by the user", async () => {
    render(App);
    await tick();
    const defaults = store.keybindings;
    store.keybindings = defaults.map((g) => ({
      ...g,
      items: g.items.map((i) =>
        i.action === "win.new-connection"
          ? { ...i, current_accel: "<Control><Alt>k", is_overridden: true }
          : i,
      ),
    }));
    await fireEvent.keyDown(window, { key: "n", ctrlKey: true });
    expect(store.newConnectionPickerOpen).toBe(false);
    await fireEvent.keyDown(window, { key: "k", ctrlKey: true, altKey: true });
    expect(store.newConnectionPickerOpen).toBe(true);
    store.keybindings = defaults;
  });

  it("go through the tabs, also of a split view", async () => {
    const before = { tabs: store.tabs, active: store.activeTabId };
    const tab = (id: string) => ({ id, kind: "welcome" as const, title: id, protocol: "", status: "connected" as const });
    store.tabs = [tab("a"), tab("b"), tab("c")];
    store.activeTabId = "b";
    render(App);
    const press = (shiftKey = false) => fireEvent.keyDown(window, { key: "Tab", ctrlKey: true, shiftKey });
    await press();
    expect(store.activeTabId).toBe("c");
    await press();
    expect(store.activeTabId).toBe("a");
    await press(true);
    expect(store.activeTabId).toBe("c");

    Object.assign(store, { splitMode: "right", secondaryTabId: "a", focusedPane: "secondary" });
    await press();
    expect([store.activeTabId, store.secondaryTabId]).toEqual(["c", "b"]);
    await press();
    expect([store.focusedTabId(), store.focusedPane]).toEqual(["c", "primary"]);
    Object.assign(store, { splitMode: "none", secondaryTabId: null, focusedPane: "primary" });
    store.tabs = before.tabs;
    store.activeTabId = before.active;
  });

  it("a session keeps its keys unless the app may take them", async () => {
    const keydown = (key: string) =>
      new KeyboardEvent("keydown", { key, ctrlKey: true });
    store.settings = { ...store.settings, ui_terminal_passthrough_ctrl: true };
    expect(store.takesKeyFromSession(keydown("n"))).toBe(false);
    store.settings = { ...store.settings, ui_terminal_passthrough_ctrl: false };
    expect(store.takesKeyFromSession(keydown("n"))).toBe(true);
    // Those of the selected connection never act from a session.
    expect(store.takesKeyFromSession(keydown("e"))).toBe(false);
    expect(store.takesKeyFromSession(keydown("k"))).toBe(false);
    store.settings = { ...store.settings, ui_terminal_passthrough_ctrl: true };
  });
});
