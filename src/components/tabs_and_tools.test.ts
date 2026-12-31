import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { AppTab, ConnectionDto, WorkspaceDto } from "../lib/types";

const xterm = vi.hoisted(() => ({
  linkHandlers: [] as ((e: MouseEvent, uri: string) => void)[],
  linkOptions: [] as {
    hover?: (e: MouseEvent, uri: string) => void;
    leave?: (e: MouseEvent, uri: string) => void;
  }[],
}));

vi.mock("@xterm/xterm", () => ({
  Terminal: class {
    unicode = { register(): void {}, activeVersion: "6" };
    cols = 80;
    rows = 24;
    options: Record<string, unknown> = {};
    buffer = { active: { length: 0, getLine: () => null } };
    loadAddon(): void {}
    attachCustomKeyEventHandler(): void {}
    open(): void {}
    focus(): void {}
    dispose(): void {}
    write(): void {}
    writeln(): void {}
    onData(): void {}
    onSelectionChange(): void {}
    onTitleChange(): void {}
    parser = { registerOscHandler: () => ({ dispose() {} }) };
    getSelection(): string {
      return "";
    }
  },
}));
vi.mock("@xterm/addon-fit", () => ({
  FitAddon: class {
    fit(): void {}
  },
}));
vi.mock("@xterm/addon-web-links", () => ({
  WebLinksAddon: class {
    constructor(
      handler: (e: MouseEvent, uri: string) => void,
      options: (typeof xterm.linkOptions)[number],
    ) {
      xterm.linkHandlers.push(handler);
      xterm.linkOptions.push(options);
    }
  },
}));

vi.mock("../lib/api", async (importOriginal) => {
  const actual = await importOriginal<typeof import("../lib/api")>();
  return {
    ...actual,
    closePty: vi.fn().mockResolvedValue(undefined),
    stopMonitoring: vi.fn().mockResolvedValue(undefined),
    openExternalUrl: vi.fn().mockResolvedValue(undefined),
    resizePty: vi.fn().mockResolvedValue(undefined),
    writePty: vi.fn().mockResolvedValue(undefined),
    spawnConnectionTool: vi.fn(),
    mcpOpened: vi.fn(),
    mcpWaits: vi.fn(),
    checkConnectionSecret: vi.fn(),
    spawnLocalShell: vi.fn(),
    spawnConnection: vi.fn(),
    spawnQuickConnect: vi.fn(),
    checkConnectionHostKeys: vi.fn().mockResolvedValue({ status: "known" }),
    checkQuickConnectHostKey: vi.fn().mockResolvedValue({ status: "known" }),
    addConnectionsToFavorites: vi.fn(),
    setSessionShare: vi.fn().mockResolvedValue(undefined),
    testHostPort: vi.fn(),
    onPtyData: vi.fn().mockResolvedValue(() => {}),
  };
});

import * as api from "../lib/api";
import { dialogs } from "../lib/dialogs.svelte";
import { isProxyTab } from "../lib/protocol";
import { store } from "../lib/stores.svelte";
import TabActionModal from "./TabActionModal.svelte";
import TabBarContextMenu from "./TabBarContextMenu.svelte";
import TabContextMenu from "./TabContextMenu.svelte";
import TerminalView from "./TerminalView.svelte";
import TitleBar from "./TitleBar.svelte";
import WebBookmarkView from "./WebBookmarkView.svelte";

const mockedApi = vi.mocked(api);

const conn: ConnectionDto = {
  id: "c-1",
  name: "edge",
  host: "192.0.2.10",
  port: 22,
  username: "ops",
  domain: null,
  protocol: "ssh",
  group_id: null,
  tags: [],
  is_pinned: false,
  sort_order: 0,
  icon: null,
  description: null,
  is_dynamic: false,
  ssh_key_path: null,
  ssh_proxy_jump: null,
  ssh_startup_command: null,
  rdp_ignore_cert: false,
  rdp_disable_nla: false,
  view_only: false,
  vnc_scaling: true,
  password_source: "prompt",
};

beforeEach(() => {
  vi.clearAllMocks();
  xterm.linkHandlers.length = 0;
  xterm.linkOptions.length = 0;
  store.platform = "linux";
  store.toast = null;
  store.connections = [conn];
  store.tabs = [{ id: "welcome", kind: "welcome", title: "Welcome", status: "connected" }];
  store.activeTabId = "welcome";
  store.closeSplit();
  globalThis.ResizeObserver ??= class {
    observe(): void {}
    unobserve(): void {}
    disconnect(): void {}
  } as unknown as typeof ResizeObserver;
});

afterEach(() => {
  cleanup();
});

describe("SOCKS proxy", () => {
  it("shows the proxy address once the session is ready, and opens no browser", async () => {
    // Another proxy already listens on the first port.
    mockedApi.testHostPort.mockImplementation(async (host, port) => ({
      online: port === 1080,
      latency_ms: 1,
      host,
      port,
      message: "",
    }));
    mockedApi.spawnConnectionTool.mockResolvedValue({
      session_id: "s-1",
      title: "Tunnel :1081 (edge)",
      command_preview: "ssh -D 127.0.0.1:1081 edge",
      connecting: true,
    });

    expect(await store.openConnectionTool(conn, "browser_tunnel")).toBe(true);
    expect(mockedApi.spawnConnectionTool.mock.calls[0].slice(0, 3)).toEqual([
      "c-1",
      "browser_tunnel",
      "1081",
    ]);
    expect(store.tabs.some((t) => t.kind === "web")).toBe(false);
    expect(mockedApi.openExternalUrl).not.toHaveBeenCalled();

    const tab = (): AppTab => store.tabs.find((t) => t.kind === "terminal")!;
    const view = render(TerminalView, { props: { tab: tab(), visible: true } });
    expect(screen.queryByText(/proxy ready/)).toBeNull();

    store.markSessionReady("s-1");
    await view.rerender({ tab: tab(), visible: true });
    expect(screen.getByText("127.0.0.1:1081")).toBeTruthy();
    const copyText = vi.spyOn(store, "copyText").mockResolvedValue();
    await fireEvent.click(screen.getByRole("button", { name: "Copy Address" }));
    expect(copyText).toHaveBeenCalledWith("proxy address", "127.0.0.1:1081");
    copyText.mockRestore();

    // It stays a proxy with another name.
    expect(isProxyTab({ ...tab(), title: "My proxy" })).toBe(true);
    expect(isProxyTab({ ...tab(), title: "Tunnel :1", launch: { kind: "local" } })).toBe(false);
  });
});

describe("Sharing with the assistant", () => {
  it("shows the new mode at once, and ends with Reconnect", async () => {
    mockedApi.spawnLocalShell.mockResolvedValue({
      session_id: "s-new",
      title: "shell",
      command_preview: "sh",
      connecting: false,
    });
    store.tabs = [
      {
        id: "t-1",
        kind: "terminal",
        title: "shell",
        protocol: "local",
        status: "connected",
        sessionId: "s-old",
        launch: { kind: "local" },
      },
    ];
    store.activeTabId = "t-1";
    render(TabActionModal);
    store.tabActionModal = { kind: "share_ai", tab: store.tabs[0] };
    await fireEvent.click(await screen.findByRole("button", { name: /Read-Only/ }));
    expect(screen.getByRole("button", { name: /Read-Only/ }).classList.contains("active")).toBe(true);
    expect(screen.getByRole("button", { name: "Stop Sharing" })).toBeTruthy();
    store.tabActionModal = null;

    expect(await store.reconnectTab("t-1")).toBe(true);
    expect(store.tabs[0].sessionId).toBe("s-new");
    expect(store.tabs[0].shareMode).toBe("none");
    expect(store.toast?.message).toContain("no longer shared");
  });
});

describe("Sharing a workspace with the assistant", () => {
  const pane = (id: string, patch: Partial<AppTab> = {}) => ({
    paneId: id,
    connectionId: `c-${id}`,
    tab: {
      id,
      kind: "terminal" as const,
      title: "web",
      protocol: "ssh",
      status: "connected" as const,
      sessionId: `s-${id}`,
      launch: { kind: "local" as const },
      ...patch,
    },
  });
  const workspace = (): AppTab => store.tabs[0];
  const modes = () => workspace().workspacePanes?.map((p) => p.tab.shareMode ?? "none");

  beforeEach(() => {
    mockedApi.setSessionShare.mockReset().mockResolvedValue(undefined);
    store.tabs = [
      {
        id: "ws",
        kind: "workspace",
        title: "Prod",
        status: "connected",
        workspacePanes: [
          pane("a"),
          pane("b"),
          pane("later", { title: "db", status: "connecting", sessionId: undefined }),
          pane("files", { kind: "sftp", title: "files", sessionId: undefined }),
        ],
      },
    ];
  });
  afterEach(() => {
    store.tabContextMenu = null;
    store.tabs = [];
  });

  it("shares every terminal from the menu of its tab, and stops", async () => {
    render(TabContextMenu);
    store.tabContextMenu = { x: 0, y: 0, tab: workspace() };
    await fireEvent.click(await screen.findByRole("button", { name: /Share with AI/ }));
    await fireEvent.click(screen.getByRole("button", { name: /Share All Windows \(Read-Write\)/ }));
    await vi.waitFor(() => expect(store.toast?.message).toContain("can now read 3 terminals"));
    expect(store.toast?.message).toContain("1 without a terminal left out");
    // Two windows with one name can be told apart.
    expect(mockedApi.setSessionShare.mock.calls).toEqual([
      ["s-a", "web (1)", "ssh", "read_write", null, false],
      ["s-b", "web (2)", "ssh", "read_write", null, false],
    ]);
    expect(store.shareModeOf(workspace())).toBe("read_write");

    // A window keeps its number when it is moved.
    const [first, second] = (workspace().workspacePanes ?? []).map((p) => p.tab);
    store.swapWorkspacePanes("ws", "a", "b");
    expect([first, second].map((t) => store.sharedName(t))).toEqual(["web (1)", "web (2)"]);
    store.swapWorkspacePanes("ws", "a", "b");

    // One window can be taken back alone.
    store.setTabShareMode("a", "none");
    expect(modes()).toEqual(["none", "read_write", "read_write", "none"]);

    store.tabContextMenu = { x: 0, y: 0, tab: workspace() };
    await fireEvent.click(await screen.findByRole("button", { name: /Share with AI/ }));
    await fireEvent.click(screen.getByRole("button", { name: "Stop Sharing" }));
    expect(modes()).toEqual(["none", "none", "none", "none"]);
  });

  it("shares a window whose session starts later, also after Reconnect", async () => {
    mockedApi.spawnLocalShell.mockResolvedValue({
      session_id: "s-new",
      title: "db",
      command_preview: "sh",
      connecting: false,
    });
    store.setTabShareMode("ws", "read_only");
    await vi.waitFor(() => expect(mockedApi.setSessionShare).toHaveBeenCalledTimes(2));
    expect(await store.reconnectTab("later")).toBe(true);
    expect(mockedApi.setSessionShare).toHaveBeenLastCalledWith("s-new", "db", "ssh", "read_only", null, false);
    expect(modes()?.[2]).toBe("read_only");
  });

  it("stops and is out of the menus when turned off in the settings", async () => {
    store.setTabShareMode("ws", "read_write");
    await vi.waitFor(() => expect(store.toast?.message).toContain("can now read 3 terminals"));
    const before = store.settings;
    vi.spyOn(api, "saveSettings").mockImplementation(async (s) => s);
    await store.persistSettings({ ...before, ai_sharing_enabled: false }, true);
    expect(modes()).toEqual(["none", "none", "none", "none"]);

    render(TabContextMenu);
    store.tabContextMenu = { x: 0, y: 0, tab: workspace() };
    expect(await screen.findByText(/Duplicate/)).toBeTruthy();
    expect(screen.queryByText(/Share/)).toBeNull();
    store.settings = before;
  });

  it("shares every terminal by itself when the assistant has access to everything", async () => {
    const before = store.settings;
    const give = vi.spyOn(api, "setAiAllConnections").mockImplementation(async (on) => ({ ...store.settings, ai_all_connections: on }));
    try {
      store.setTabShareMode("a", "read_only");
      await store.setAiAccess(true);
      expect(modes()).toEqual(["read_write", "read_write", "none", "none"]);
      expect(mockedApi.setSessionShare).toHaveBeenLastCalledWith("s-b", "web (2)", "ssh", "read_write", null, true);

      // One that starts later is shared too, and none can be taken back alone.
      mockedApi.spawnLocalShell.mockResolvedValue({ session_id: "s-new", title: "db", command_preview: "sh", connecting: false });
      expect(await store.reconnectTab("later")).toBe(true);
      store.setTabShareMode("a", "none");
      expect(modes()).toEqual(["read_write", "read_write", "read_write", "none"]);

      render(TabContextMenu);
      store.tabContextMenu = { x: 0, y: 0, tab: workspace() };
      await fireEvent.click(await screen.findByRole("button", { name: /Share with AI/ }));
      expect(screen.getByRole<HTMLButtonElement>("button", { name: /Read-Only/ }).disabled).toBe(true);
      expect(screen.queryByRole("button", { name: "Stop Sharing" })).toBeNull();

      // What was shared by hand before is not shared again.
      const [ws] = JSON.parse(JSON.stringify(store.tabs)) as AppTab[];
      await store.setAiAccess(false);
      expect(modes()).toEqual(["none", "none", "none", "none"]);

      // A workspace that comes back from another window, which has not heard of it, is not shared.
      store.tabs = [];
      store.receiveTab({ tab: ws, views: {} } as never);
      expect(modes()).toEqual(["none", "none", "none", "none"]);
    } finally {
      store.settings = before;
      give.mockRestore();
    }
  });

  it("does not show a window as shared when that failed", async () => {
    mockedApi.setSessionShare.mockRejectedValueOnce(new Error("no such session"));
    store.setTabShareMode("ws", "read_only");
    await vi.waitFor(() => expect(store.toast?.message).toBe("no such session"));
    expect(modes()?.slice(0, 2)).toEqual(["none", "read_only"]);
  });
});

describe("Terminal links", () => {
  it("open with the modifier only, and only web pages", async () => {
    store.tabs = [
      { id: "t-1", kind: "terminal", title: "a", protocol: "local", status: "connected", sessionId: "s-1" },
    ];
    render(TerminalView, { props: { tab: store.tabs[0], visible: true } });
    await vi.waitFor(() => expect(xterm.linkHandlers).toHaveLength(1));
    const [open] = xterm.linkHandlers;
    const click = (init: MouseEventInit) => new MouseEvent("click", init);

    xterm.linkOptions[0].hover?.(click({}), "https://example.com/a");
    expect(await screen.findByText(/Ctrl\+click to open https:\/\/example\.com\/a/)).toBeTruthy();

    open(click({}), "https://example.com/a");
    open(click({ ctrlKey: true }), "file:///etc/passwd");
    expect(mockedApi.openExternalUrl).not.toHaveBeenCalled();
    open(click({ ctrlKey: true }), "https://example.com/a");
    expect(mockedApi.openExternalUrl).toHaveBeenCalledWith("https://example.com/a");
  });
});

describe("Activity monitor", () => {
  async function openTab(mode: "activity" | "silence") {
    mockedApi.onPtyData.mockClear();
    store.tabs = [
      { id: "t-1", kind: "terminal", title: "build", protocol: "local", status: "connected", sessionId: "s-1" },
    ];
    store.setTabActivityMonitor("t-1", mode);
    store.toast = null;
    const view = render(TerminalView, { props: { tab: store.tabs[0], visible: true } });
    await vi.waitFor(() => expect(mockedApi.onPtyData).toHaveBeenCalled());
    // The session is attached.
    await new Promise((done) => setTimeout(done, 20));
    const show = (visible: boolean) => view.rerender({ tab: store.tabs[0], visible });
    const output = () =>
      mockedApi.onPtyData.mock.calls[0][0]({ session_id: "s-1", data_b64: btoa("x"), seq: 0 });
    return { show, output };
  }

  it("reports new output of a tab that is not in view, until it is", async () => {
    const { show, output } = await openTab("activity");
    output();
    expect(store.tabs[0].activityAlert).toBeFalsy();

    await show(false);
    output();
    expect(store.tabs[0].activityAlert).toBe(true);
    expect(store.toast?.message).toBe('New output in "build"');

    await show(true);
    expect(store.tabs[0].activityAlert).toBe(false);
  });

  it("reports silence after output", async () => {
    const { show, output } = await openTab("silence");
    await show(false);
    vi.useFakeTimers();
    try {
      output();
      vi.advanceTimersByTime(29_000);
      expect(store.tabs[0].activityAlert).toBeFalsy();
      output();
      vi.advanceTimersByTime(29_000);
      expect(store.tabs[0].activityAlert).toBeFalsy();
      vi.advanceTimersByTime(1_000);
      expect(store.tabs[0].activityAlert).toBe(true);
    } finally {
      vi.useRealTimers();
    }
  });
});

describe("Web bookmarks", () => {
  it("run in a frame that cannot navigate the app window", () => {
    const tab: AppTab = {
      id: "w-1",
      kind: "web",
      title: "wiki",
      status: "connected",
      webConfig: { connectionId: null, url: "https://wiki.example.com", openInBrowser: false } as never,
    };
    const { container } = render(WebBookmarkView, { props: { tab, visible: true } });
    const allowed = container.querySelector("iframe")!.getAttribute("sandbox")!.split(" ");
    expect(allowed).toEqual(expect.arrayContaining(["allow-scripts", "allow-same-origin", "allow-forms"]));
    expect(allowed.some((a) => a.startsWith("allow-top-navigation"))).toBe(false);
  });
});

describe("Menu of the tab bar", () => {
  const welcome: AppTab = { id: "welcome", kind: "welcome", title: "Welcome", status: "connected" };
  const local = (id: string): AppTab => ({
    id,
    kind: "terminal",
    title: id,
    protocol: "local",
    status: "connected",
    launch: { kind: "local" },
  });
  const sftp: AppTab = { id: "f", kind: "sftp", title: "SFTP: edge", connectionId: "c-1", protocol: "sftp", status: "connected" };
  const lab = { id: "ws", name: "Lab", layout: "dual_horizontal", connectionIds: ["c-1"], favorite: false } as WorkspaceDto;
  const ids = (): string[] => store.tabs.map((t) => t.id);
  const titles = (): string[] => store.tabs.map((t) => t.title);

  beforeEach(async () => {
    mockedApi.spawnLocalShell.mockResolvedValue({ session_id: "s", title: "Local Shell", command_preview: "sh" });
    mockedApi.spawnConnection.mockResolvedValue({ session_id: "p", title: "edge", command_preview: "ssh" });
    // Forget what the other tests closed.
    store.connections = [conn];
    store.workspaces = [lab];
    store.tabs = [];
    while (store.canReopenTab()) {
      await store.reopenClosedTab();
      store.tabs = [];
    }
    store.workspaces = [];
    store.tabs = [welcome];
    store.activeTabId = "welcome";
    store.settings = { ...store.settings, ui_confirm_close_connected_tab: false };
  });

  it("opens on the empty part of the bar only, instead of another menu", async () => {
    store.tabs = [welcome, local("a")];
    const { container } = render(TitleBar);
    render(TabBarContextMenu);
    render(TabContextMenu);
    const reopen = (): HTMLElement | null => screen.queryByRole("button", { name: "Reopen Closed Tab" });

    await fireEvent.contextMenu(screen.getByLabelText("New Local Shell"));
    expect(reopen()).toBeNull();
    await fireEvent.contextMenu(screen.getByRole("tab", { name: /Welcome/ }));
    expect(store.tabContextMenu).not.toBeNull();
    expect(reopen()).toBeNull();

    for (const part of [".tab-strip", ".drag-fill", "header"]) {
      expect(await fireEvent.contextMenu(container.querySelector(part)!)).toBe(false);
      expect(store.tabContextMenu).toBeNull();
      expect(reopen()).toHaveProperty("disabled", true);
      expect(screen.getByRole("button", { name: "Add All Tabs to Favorites" })).toHaveProperty("disabled", true);
      // The press that starts to drag the window.
      await fireEvent.mouseDown(container.querySelector(".drag-fill")!);
      expect(reopen()).toBeNull();
    }

    await fireEvent.contextMenu(container.querySelector(".drag-fill")!);
    await fireEvent.contextMenu(screen.getByRole("tab", { name: /Welcome/ }));
    expect(reopen()).toBeNull();
    expect(store.tabContextMenu).not.toBeNull();
    store.tabContextMenu = null;
  });

  it("reopens the closed tabs from the last one, each where it was", async () => {
    store.tabs = [{ ...local("a"), pinned: true }, welcome, local("b"), sftp, local("c")];
    store.renameTab("b", "build");
    for (const id of ["b", "f", "a", "welcome"]) await store.closeTab(id);
    expect(ids()).toEqual(["c"]);

    const { container } = render(TitleBar);
    render(TabBarContextMenu);
    await fireEvent.contextMenu(container.querySelector(".drag-fill")!);
    await fireEvent.click(screen.getByRole("button", { name: "Reopen Closed Tab" }));
    expect(titles()).toEqual(["Welcome", "c"]);
    expect(store.activeTabId).toBe("welcome");

    await store.reopenClosedTab();
    expect(titles()).toEqual(["Local Shell", "Welcome", "c"]);
    expect(store.tabs[0].pinned).toBe(true);
    await store.reopenClosedTab();
    await store.reopenClosedTab();
    expect(titles()).toEqual(["Local Shell", "Welcome", "build", "SFTP: edge", "c"]);
    expect(store.activeTabId).toBe(store.tabs[2].id);
    expect(store.tabs[2].sessionId).toBe("s");
    expect(store.canReopenTab()).toBe(false);
  });

  it("reopens a workspace as one tab", async () => {
    store.workspaces = [lab];
    await store.openWorkspace(lab);
    store.tabs = [...store.tabs, local("a")];
    await store.closeTab(store.tabs[1].id);
    await store.reopenClosedTab();
    expect(titles()).toEqual(["Welcome", "Lab", "a"]);
    expect(store.tabs[1].workspacePanes).toHaveLength(1);
  });

  it("skips deleted connections, and what Nook closed or moved by itself", async () => {
    store.tabs = [welcome, local("a"), sftp, local("b")];
    await store.closeTab("a");
    await store.closeTab("f");
    await store.closeTab("b", true, false);
    store.connections = [];
    await store.reopenClosedTab();
    expect(titles()).toEqual(["Welcome", "Local Shell"]);
    expect(store.canReopenTab()).toBe(false);

    store.tabs = [welcome];
    await store.closeTab("welcome");
    expect(store.canReopenTab()).toBe(false);
  });

  it("asks again for a typed password, and keeps the tab in the list when cancelled", async () => {
    mockedApi.spawnQuickConnect.mockResolvedValue({ session_id: "q", title: "vm", command_preview: "ssh" });
    await store.openQuickConnect("vm.example.com", "ssh", "typed");
    await store.closeTab(store.tabs[1].id);

    const cancelled = store.reopenClosedTab();
    await waitFor(() => expect(dialogs.current).not.toBeNull());
    expect(store.canReopenTab()).toBe(false);
    dialogs.cancel();
    await cancelled;
    expect(ids()).toEqual(["welcome"]);

    const reopened = store.reopenClosedTab();
    await waitFor(() => expect(dialogs.current).not.toBeNull());
    dialogs.accept({ password: "again" });
    await reopened;
    expect(mockedApi.spawnQuickConnect).toHaveBeenLastCalledWith("vm.example.com", 100, 30, "ssh", "again");
    expect(titles()).toEqual(["Welcome", "vm"]);
    expect(store.canReopenTab()).toBe(false);
  });

  it("adds each connection and workspace once, and never removes one", async () => {
    const more = ["c-2", "c-3"].map((id) => ({ ...conn, id, name: id }));
    store.connections = [conn, { ...more[0], is_pinned: true }, more[1]];
    store.workspaces = [lab];
    store.tabs = [
      welcome,
      local("a"),
      sftp,
      { ...sftp, id: "t", kind: "terminal" },
      { ...sftp, id: "u", connectionId: "c-2" },
      { id: "w", kind: "workspace", title: "Lab", status: "connected", workspaceId: "ws" },
    ];
    mockedApi.addConnectionsToFavorites.mockRejectedValueOnce(new Error("disk full"));
    await store.addTabsToFavorites();
    expect(store.toast).toEqual({ message: "disk full", kind: "error" });
    expect(store.workspaces[0].favorite).toBe(false);

    mockedApi.addConnectionsToFavorites.mockResolvedValue({
      connections: [{ ...conn, is_pinned: true }, { ...more[0], is_pinned: true }, more[1]],
      groups: [],
      warnings: [],
    } as never);
    await store.addTabsToFavorites();
    expect(mockedApi.addConnectionsToFavorites).toHaveBeenLastCalledWith(["c-1"]);
    expect(store.workspaces[0].favorite).toBe(true);
    expect(store.toast?.message).toBe("Added 2 favorites");
    expect(store.tabsToFavorite()).toEqual({ connections: [], workspaces: [] });
  });
});

describe("A connection that an assistant opens", () => {
  const before = { settings: store.settings, connections: store.connections };
  const opened = mockedApi.mcpOpened;
  const answer = () => opened.mock.lastCall?.slice(1);

  beforeEach(() => {
    opened.mockReset().mockResolvedValue(undefined);
    mockedApi.setSessionShare.mockReset().mockResolvedValue(undefined);
    mockedApi.spawnConnection
      .mockReset()
      .mockResolvedValue({ session_id: "s-edge", title: "edge", command_preview: "ssh", connecting: false });
    mockedApi.mcpWaits.mockReset().mockResolvedValue(true);
    mockedApi.checkConnectionSecret.mockReset().mockResolvedValue({ needs_unlock: false } as never);
    mockedApi.checkConnectionHostKeys.mockReset().mockResolvedValue({ status: "known", fingerprint: "x" } as never);
    store.settings = { ...before.settings, ai_all_connections: true };
    store.connections = [{ ...conn, protocol: "ssh", password_source: "vault" }];
    store.tabs = [{ id: "mine", kind: "terminal", title: "mine", status: "connected", sessionId: "s-mine", launch: { kind: "local" } }];
    store.selectTab("mine");
    store.selectedConnectionId = null;
  });
  afterEach(() => {
    store.settings = before.settings;
    store.connections = before.connections;
    store.tabs = [];
  });

  it("gets a shared tab behind the one in use, and only one", async () => {
    await store.openForAssistant("r-1", conn.id);
    expect(opened).toHaveBeenLastCalledWith("r-1", "s-edge", null);
    expect(store.activeTabId).toBe("mine");
    expect(store.selectedConnectionId).toBeNull();
    expect(mockedApi.setSessionShare).toHaveBeenLastCalledWith("s-edge", "edge", "ssh", "read_write", conn.id, true);

    await store.openForAssistant("r-2", conn.id);
    expect(answer()).toEqual(["s-edge", null]);
    expect(mockedApi.spawnConnection).toHaveBeenCalledTimes(1);

    // Its tab is used again once the session is over.
    store.tabs = store.tabs.map((t) => (t.id === "mine" ? t : { ...t, status: "exited" as const }));
    mockedApi.spawnConnection.mockResolvedValue({ session_id: "s-2", title: "edge", command_preview: "ssh", connecting: false });
    await store.openForAssistant("r-3", conn.id);
    expect(answer()).toEqual(["s-2", null]);
    expect(store.tabs).toHaveLength(2);
    expect(store.activeTabId).toBe("mine");
  });

  it("never brings up a question", async () => {
    mockedApi.checkConnectionSecret.mockResolvedValue({ needs_unlock: true } as never);
    await store.openForAssistant("r", conn.id);
    expect(answer()?.[1]).toContain("vault");
    expect(store.vaultUnlockPrompt).toBeNull();

    mockedApi.checkConnectionSecret.mockResolvedValue({ needs_unlock: false } as never);
    mockedApi.checkConnectionHostKeys.mockResolvedValue({ status: "unknown", fingerprint: "x" } as never);
    await store.openForAssistant("r", conn.id);
    expect(answer()?.[1]).toContain("host key");
    expect(store.hostKeyPrompt).toBeNull();
    expect(mockedApi.spawnConnection).not.toHaveBeenCalled();
  });

  it("does not open without the setting, once nobody waits, or a second at a time", async () => {
    mockedApi.mcpWaits.mockResolvedValue(false);
    await store.openForAssistant("r", conn.id);
    expect(answer()?.[1]).toContain("no longer gives access");

    let go = (_: boolean): void => {};
    mockedApi.mcpWaits.mockReturnValue(new Promise((resolve) => (go = resolve)));
    const first = store.openForAssistant("r-first", conn.id);
    await store.openForAssistant("r-second", conn.id);
    expect(opened).toHaveBeenLastCalledWith("r-second", null, "Nook is still opening another connection");
    store.settings = before.settings;
    go(true);
    await first;
    expect(answer()?.[0]).toBeNull();
    expect(mockedApi.spawnConnection).not.toHaveBeenCalled();
  });

  it("keeps the text of an error from the assistant, which may hold a secret", async () => {
    mockedApi.spawnConnection.mockRejectedValue(new Error("Task exited: token=hunter2"));
    await store.openForAssistant("r", conn.id);
    expect(store.tabs[1].error).toContain("hunter2");
    expect(answer()?.[0]).toBeNull();
    expect(answer()?.[1]).not.toContain("hunter2");
  });
});
