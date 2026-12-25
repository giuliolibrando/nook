import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { AppTab, ConnectionDto } from "../lib/types";
import type { ServerBrowserState } from "../lib/serverBrowser";

vi.mock("../lib/api", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../lib/api")>()),
  checkConnectionHostKeys: vi.fn().mockResolvedValue([]),
  jumpHostConnectionIds: vi.fn().mockResolvedValue([]),
  spawnConnectionTool: vi.fn(),
  closePty: vi.fn().mockResolvedValue(undefined),
  stopMonitoring: vi.fn().mockResolvedValue(undefined),
  getHistory: vi.fn().mockResolvedValue([]),
  testHostPort: vi.fn().mockResolvedValue({ online: false }),
}));

const bar = vi.hoisted(() => ({ show: null as ((s: ServerBrowserState) => void) | null }));
vi.mock("../lib/serverBrowser", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../lib/serverBrowser")>()),
  openServerBrowser: vi.fn(),
  focusServerBrowser: vi.fn(),
  closeServerBrowser: vi.fn().mockResolvedValue(undefined),
  setServerBrowserTunnel: vi.fn().mockResolvedValue(undefined),
  onServerBrowserState: vi.fn(async (handler: (s: ServerBrowserState) => void) => {
    bar.show = handler;
    return () => {};
  }),
  getServerBrowserState: vi.fn(),
  browseTo: vi.fn().mockResolvedValue(undefined),
  browseStep: vi.fn().mockResolvedValue(undefined),
  trustCertificate: vi.fn().mockResolvedValue(undefined),
  logIn: vi.fn().mockResolvedValue(undefined),
  setBarHeight: vi.fn().mockResolvedValue(undefined),
}));

import * as api from "../lib/api";
import * as browser from "../lib/serverBrowser";
import { store } from "../lib/stores.svelte";
import ServerBrowserBar from "./ServerBrowserBar.svelte";

const mockedApi = vi.mocked(api);
const mocked = vi.mocked(browser);

const conn = { id: "c-1", name: "edge", host: "192.0.2.10", port: 22, protocol: "ssh" } as ConnectionDto;
const proxyTab = (status: AppTab["status"]): AppTab => ({
  id: "t-1",
  kind: "terminal",
  title: "Tunnel",
  protocol: "ssh",
  connectionId: "c-1",
  sessionId: "s-1",
  status,
  launch: { kind: "tool", connectionId: "c-1", toolKind: "browser_tunnel", arg: "1085" },
});

beforeEach(() => {
  vi.clearAllMocks();
  localStorage.clear();
  store.toast = null;
  store.connections = [conn];
  store.tabs = [{ id: "welcome", kind: "welcome", title: "Welcome", status: "connected" }];
  store.activeTabId = "welcome";
  mocked.openServerBrowser.mockResolvedValue("browse-window-1");
  mocked.focusServerBrowser.mockResolvedValue(undefined);
  mockedApi.spawnConnectionTool.mockResolvedValue({
    session_id: "s-1",
    title: "Tunnel",
    command_preview: "ssh",
    connecting: true,
  });
});

afterEach(async () => {
  cleanup();
  await store.serverBrowserClosed("browse-window-1");
});

const proxies = (): AppTab[] => store.tabs.filter((t) => t.kind === "terminal");

describe("browsing through a server", () => {
  it("waits on Windows until ssh has opened the proxy", async () => {
    vi.useFakeTimers();
    store.platform = "windows";
    try {
      store.tabs.push(proxyTab("connected"));
      const opened = store.browseThrough(conn);
      await vi.advanceTimersByTimeAsync(1000);
      expect(mocked.openServerBrowser).not.toHaveBeenCalled();
      mockedApi.testHostPort.mockResolvedValue({ online: true } as never);
      await vi.advanceTimersByTimeAsync(500);
      await opened;
      expect(mocked.openServerBrowser).toHaveBeenCalledWith("c-1", "edge", "Cancel", 1085);
    } finally {
      store.platform = "macos";
      mockedApi.testHostPort.mockResolvedValue({ online: false } as never);
      vi.useRealTimers();
    }
  });

  it("does not open on Windows when the login fails", async () => {
    vi.useFakeTimers();
    store.platform = "windows";
    try {
      store.tabs.push(proxyTab("connected"));
      const opened = store.browseThrough(conn);
      await vi.advanceTimersByTimeAsync(500);
      store.updateTabState("t-1", { status: "exited" });
      await vi.advanceTimersByTimeAsync(500);
      await opened;
      expect(mocked.openServerBrowser).not.toHaveBeenCalled();
    } finally {
      store.platform = "macos";
      vi.useRealTimers();
    }
  });

  it("opens the window when the tunnel is up, and closes the tunnel with it", async () => {
    const opened = store.browseThrough(conn);
    await vi.waitFor(() => expect(proxies()[0]?.sessionId).toBe("s-1"));
    expect(mocked.openServerBrowser).not.toHaveBeenCalled();
    store.markSessionReady("s-1");
    await opened;
    expect(mocked.openServerBrowser).toHaveBeenCalledWith("c-1", "edge", "Cancel", 1080);

    // A second time it only comes to the front.
    await store.browseThrough(conn);
    expect(mocked.focusServerBrowser).toHaveBeenCalledWith("browse-window-1");
    expect(mocked.openServerBrowser).toHaveBeenCalledTimes(1);

    store.markSessionExited("s-1");
    expect(mocked.setServerBrowserTunnel).toHaveBeenLastCalledWith("browse-window-1", false);

    await store.serverBrowserClosed("browse-window-1");
    expect(proxies()).toEqual([]);
  });

  it("uses a proxy that is already running, and leaves it there", async () => {
    store.tabs = [...store.tabs, proxyTab("connected")];
    await store.browseThrough(conn);
    expect(mockedApi.spawnConnectionTool).not.toHaveBeenCalled();
    expect(mocked.openServerBrowser).toHaveBeenCalledWith("c-1", "edge", "Cancel", 1085);
    // The browser depends on this window for its tunnel.
    expect(store.canMoveTab(proxies()[0])).toBe(false);
    await store.serverBrowserClosed("browse-window-1");
    expect(proxies()).toHaveLength(1);
    expect(store.canMoveTab(proxies()[0])).toBe(true);
  });

  it("closes the window with the tab of the tunnel", async () => {
    store.tabs = [...store.tabs, proxyTab("connected")];
    await store.browseThrough(conn);
    await store.closeTab("t-1", true);
    expect(mocked.closeServerBrowser).toHaveBeenCalledWith("browse-window-1");
  });

  it("opens nothing when the login fails", async () => {
    const opened = store.browseThrough(conn);
    await vi.waitFor(() => expect(proxies()[0]?.sessionId).toBe("s-1"));
    store.markSessionExited("s-1");
    await opened;
    expect(mocked.openServerBrowser).not.toHaveBeenCalled();
    expect(proxies()).toHaveLength(1);
  });

  it("ends the tunnel when the window cannot be opened", async () => {
    mocked.openServerBrowser.mockRejectedValue(new Error("no window"));
    const opened = store.browseThrough(conn);
    await vi.waitFor(() => expect(proxies()[0]?.sessionId).toBe("s-1"));
    store.markSessionReady("s-1");
    await opened;
    expect(store.toast?.message).toBe("no window");
    expect(proxies()).toEqual([]);
  });
});

describe("the bar over the page", () => {
  const state = (change: Partial<ServerBrowserState> = {}): ServerBrowserState => ({
    connection_id: "c-1",
    url: "",
    loading: false,
    can_go_back: false,
    can_go_forward: false,
    failure: null,
    certificate: null,
    login: null,
    download: null,
    tunnel_closed: false,
    ...change,
  });

  beforeEach(() => {
    vi.spyOn(store, "loadSettings").mockResolvedValue();
    mocked.getServerBrowserState.mockResolvedValue(state());
    globalThis.ResizeObserver ??= class {
      observe(): void {}
      unobserve(): void {}
      disconnect(): void {}
    } as unknown as typeof ResizeObserver;
  });

  async function open(): Promise<HTMLInputElement> {
    render(ServerBrowserBar);
    await waitFor(() => expect(mocked.getServerBrowserState).toHaveBeenCalled());
    return screen.getByLabelText("Address") as HTMLInputElement;
  }

  it("opens what is typed, and remembers it without its query", async () => {
    const address = await open();
    await fireEvent.input(address, { target: { value: "localhost:3000/a?token=x" } });
    await fireEvent.submit(address.form!);
    expect(mocked.browseTo).toHaveBeenCalledWith("localhost:3000/a?token=x");
    bar.show!(state({ url: "http://localhost:3000/a?token=x", loading: true }));
    bar.show!(state({ url: "http://localhost:3000/a?token=x" }));
    expect(browser.recentAddresses("c-1")).toEqual(["http://localhost:3000/a"]);
    expect(browser.recentAddresses("c-2")).toEqual([]);
  });

  it("does not remember what did not open", async () => {
    await open();
    bar.show!(state({ url: "http://nowhere/", loading: true }));
    bar.show!(state({ url: "http://nowhere/", failure: { kind: "unreachable", host: "nowhere:80" } }));
    expect(await screen.findByText("The server cannot reach nowhere:80")).toBeTruthy();
    expect(browser.recentAddresses("c-1")).toEqual([]);
  });

  it("tells where a download is", async () => {
    await open();
    bar.show!(state({ download: { name: "a.iso", folder: "/home/ops/Downloads", done: true, failed: false } }));
    expect(await screen.findByText('"a.iso" is in /home/ops/Downloads')).toBeTruthy();
    await fireEvent.click(screen.getByRole("button", { name: "Close" }));
    expect(screen.queryByText(/a\.iso/)).toBeNull();
  });

  it("asks before it trusts a certificate, and warns when it has changed", async () => {
    await open();
    bar.show!(state({ certificate: { host: "pve:8006", fingerprint: "AA:BB", previous: null } }));
    expect(await screen.findByText("The certificate of pve:8006 is not trusted")).toBeTruthy();
    bar.show!(state({ certificate: { host: "pve:8006", fingerprint: "AA:BB", previous: "CC:DD" } }));
    expect(await screen.findByText("The certificate of pve:8006 has changed")).toBeTruthy();
    expect(screen.getByText(/CC:DD/)).toBeTruthy();
    expect(mocked.trustCertificate).not.toHaveBeenCalled();
    await fireEvent.click(screen.getByRole("button", { name: "Trust This Certificate" }));
    expect(mocked.trustCertificate).toHaveBeenCalledWith("pve:8006", "AA:BB");
  });

  it("sends a login once and forgets the password", async () => {
    await open();
    bar.show!(state({ login: { host: "router:80", refused: false } }));
    await fireEvent.input(await screen.findByLabelText("Username"), { target: { value: "admin" } });
    const password = screen.getByLabelText("Password") as HTMLInputElement;
    await fireEvent.input(password, { target: { value: "pw" } });
    await fireEvent.submit(password.form!);
    expect(mocked.logIn).toHaveBeenCalledWith("router:80", "admin", "pw");
    await waitFor(() => expect(password.value).toBe(""));
  });
});
