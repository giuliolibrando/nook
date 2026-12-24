import { cleanup, fireEvent, render, screen } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { AppTab, ConnectionDto } from "../lib/types";

const xterm = vi.hoisted(() => ({
  linkHandlers: [] as ((e: MouseEvent, uri: string) => void)[],
  linkOptions: [] as {
    hover?: (e: MouseEvent, uri: string) => void;
    leave?: (e: MouseEvent, uri: string) => void;
  }[],
}));

vi.mock("@xterm/xterm", () => ({
  Terminal: class {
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
    spawnLocalShell: vi.fn(),
    setSessionShare: vi.fn().mockResolvedValue(undefined),
    testHostPort: vi.fn(),
    onPtyData: vi.fn().mockResolvedValue(() => {}),
  };
});

import * as api from "../lib/api";
import { isProxyTab } from "../lib/protocol";
import { store } from "../lib/stores.svelte";
import TabActionModal from "./TabActionModal.svelte";
import TabContextMenu from "./TabContextMenu.svelte";
import TerminalView from "./TerminalView.svelte";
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
    await vi.waitFor(() => expect(store.toast?.message).toContain("Sharing 3 terminals"));
    expect(store.toast?.message).toContain("1 without a terminal left out");
    // Two windows with one name can be told apart.
    expect(mockedApi.setSessionShare.mock.calls).toEqual([
      ["s-a", "web (1)", "ssh", "read_write"],
      ["s-b", "web (2)", "ssh", "read_write"],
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
    expect(mockedApi.setSessionShare).toHaveBeenLastCalledWith("s-new", "db", "ssh", "read_only");
    expect(modes()?.[2]).toBe("read_only");
  });

  it("stops and is out of the menus when turned off in the settings", async () => {
    store.setTabShareMode("ws", "read_write");
    await vi.waitFor(() => expect(store.toast?.message).toContain("Sharing 3 terminals"));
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
