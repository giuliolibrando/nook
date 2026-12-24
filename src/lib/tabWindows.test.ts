import { beforeEach, describe, expect, it, vi } from "vitest";
import type { MovedTab } from "./tabWindows";
import type { AppTab } from "./types";

const windows = vi.hoisted(() => ({
  isTabWindow: vi.fn(() => false),
  openTabWindow: vi.fn(),
  returnTab: vi.fn(),
  focusWindow: vi.fn(),
  takeMovedTab: vi.fn(),
}));
vi.mock("./tabWindows", () => windows);
const api = vi.hoisted(() => ({ closePty: vi.fn(), stopMonitoring: vi.fn() }));
vi.mock("./api", async (importOriginal) => ({ ...(await importOriginal<typeof import("./api")>()), ...api }));

import { dialogs } from "./dialogs.svelte";
import { store } from "./stores.svelte";

const terminal: AppTab = {
  id: "t-1",
  kind: "terminal",
  title: "web",
  connectionId: "c-1",
  sessionId: "s-1",
  protocol: "ssh",
  status: "connected",
  broadcast: true,
};

describe("tabs in windows of their own", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    windows.openTabWindow.mockResolvedValue("tab-1");
    windows.focusWindow.mockResolvedValue(undefined);
    store.tabWindows = {};
    store.toast = null;
    store.tabs = [{ ...terminal }];
    store.activeTabId = "t-1";
  });

  it("moves a terminal without ending its session, and takes it back", async () => {
    const view = { cols: 100, rows: 30, alternate: true, modes: "\x1b[?1h" };
    const unregister = store.registerTerminalHandle("t-1", {
      getOutput: () => "",
      getSelection: () => "",
      getView: () => view,
    });
    await store.moveTabToNewWindow("t-1");
    unregister();
    const moved = windows.openTabWindow.mock.calls[0][0] as MovedTab;
    expect(moved.tab).toMatchObject({ id: "t-1", sessionId: "s-1", broadcast: false });
    expect(moved.views).toEqual({ "t-1": view });
    expect(api.closePty).not.toHaveBeenCalled();
    expect(store.tabs.map((t) => t.kind)).toEqual(["welcome"]);
    expect(store.activeConnectionIds().has("c-1")).toBe(true);

    store.receiveTab(moved);
    store.setTabWindow("tab-1", null);
    expect(store.activeTabId).toBe("t-1");
    expect(store.takeMovedView("t-1")).toEqual(view);
    expect(store.takeMovedView("t-1")).toBeUndefined();
  });

  it("asks before quitting when a session is in another window", async () => {
    await store.moveTabToNewWindow("t-1");
    store.setTabWindow("tab-1", { tabs: [terminal], live: 1, unsaved: ["notes.txt"] });
    const quit = store.confirmQuit();
    expect(dialogs.current?.options.message).toContain("notes.txt");
    dialogs.cancel();
    expect(await quit).toBe(false);

    store.setTabWindow("tab-1", null);
    expect(await store.confirmQuit()).toBe(true);
  });

  it("keeps a tab that is being recorded, and one whose window did not open", async () => {
    store.tabs = [{ ...terminal, recording: true }];
    await store.moveTabToNewWindow("t-1");
    expect(windows.openTabWindow).not.toHaveBeenCalled();
    expect(store.toast?.kind).toBe("error");

    store.tabs = [{ ...terminal }];
    windows.openTabWindow.mockRejectedValue("no display");
    await store.moveTabToNewWindow("t-1");
    expect(store.tabs.map((t) => t.id)).toEqual(["t-1"]);
    expect(store.tabWindows).toEqual({});
  });
});
