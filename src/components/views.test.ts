import { cleanup, fireEvent, render, screen } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { AppTab, ConnectionDetailDto, DesktopEvent } from "../lib/types";

const mockedApi = vi.hoisted(() => ({
  openExternalUrl: vi.fn().mockResolvedValue(undefined),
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
  sftpUpload: vi.fn().mockResolvedValue("/home/ops/report.txt"),
  sftpDownload: vi.fn().mockResolvedValue("/tmp/local/deploy.sh"),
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
  desktopResize: vi.fn().mockResolvedValue(undefined),
}));

vi.mock("../lib/api", async (importOriginal) => {
  const actual = await importOriginal<typeof import("../lib/api")>();
  return {
    ...actual,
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
    listKeybindings: vi.fn().mockResolvedValue([]),
    detectClientsTools: vi.fn().mockResolvedValue({
      core_clients: [],
      zero_trust_clients: [],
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
    getCloudSyncStatus: vi.fn().mockResolvedValue({
      sync_dir: null,
      sync_dir_exists: false,
      device_name: "mac",
      simple_sync_enabled: false,
      synced_groups: [],
      available_cloud_files: [],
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
    sftpListLocal: mockedApi.sftpListLocal,
    sftpListRemote: mockedApi.sftpListRemote,
    sftpUpload: mockedApi.sftpUpload,
    sftpDownload: mockedApi.sftpDownload,
    sftpMkdirRemote: mockedApi.sftpMkdirRemote,
    sftpReadRemoteFile: mockedApi.sftpReadRemoteFile,
    sftpChmodRemote: mockedApi.sftpChmodRemote,
    startDesktopSession: mockedApi.startDesktopSession,
    desktopRefresh: mockedApi.desktopRefresh,
    desktopResize: mockedApi.desktopResize,
  };
});

import App from "../App.svelte";
import { createEmptyConnectionDetail } from "../lib/api";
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
      expect(mockedApi.sftpUpload).toHaveBeenCalledWith(
        "conn-1",
        "/tmp/local/report.txt",
        "/home/ops",
        false,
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
});
