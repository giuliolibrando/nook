import { beforeEach, describe, expect, it, vi } from "vitest";
import type { AppTab, ConnectionDto, GroupDto } from "./types";

vi.mock("./api", async (importOriginal) => {
  const actual = await importOriginal<typeof import("./api")>();
  return {
    ...actual,
    closeDesktopSession: vi.fn().mockResolvedValue(undefined),
    closePty: vi.fn().mockResolvedValue(undefined),
    stopMonitoring: vi.fn().mockResolvedValue(undefined),
    getSettings: vi.fn().mockResolvedValue({ ...actual.DEFAULT_SETTINGS }),
    getWorkspacesJson: vi.fn().mockResolvedValue(null),
    setGroupExpanded: vi.fn().mockResolvedValue(undefined),
    deleteConnections: vi.fn().mockResolvedValue({
      config_dir: "/tmp",
      platform: "macos",
      groups: [],
      connections: [],
      warnings: [],
    }),
    moveConnections: vi.fn(),
    changeConnections: vi.fn(),
    getConnectionDetail: vi.fn(),
    saveConnectionDetail: vi.fn(),
    deleteGroup: vi.fn().mockResolvedValue({
      config_dir: "/tmp",
      platform: "macos",
      groups: [],
      connections: [],
      warnings: [],
    }),
    spawnConnection: vi.fn().mockResolvedValue({
      session_id: "s-reconnected",
      title: "server-a",
      command_preview: "ssh root@10.0.0.1",
    }),
    spawnLocalShell: vi.fn().mockResolvedValue({
      session_id: "s-local-2",
      title: "Local Shell",
      command_preview: "zsh",
    }),
    writePty: vi.fn().mockResolvedValue(undefined),
  };
});

import { tick } from "svelte";
import { dialogs, type DialogRequest } from "./dialogs.svelte";
import { store } from "./stores.svelte";

/** Runs `action` and answers every in-app dialog it opens; returns the dialogs shown. */
async function answering(
  action: () => Promise<unknown>,
  answer: boolean | Record<string, string>,
): Promise<DialogRequest[]> {
  const shown: DialogRequest[] = [];
  let done = false;
  const running = action().finally(() => (done = true));
  while (!done) {
    if (dialogs.current) {
      shown.push(dialogs.current);
      if (answer === false) dialogs.cancel();
      else dialogs.accept(answer === true ? {} : answer);
    }
    await tick();
  }
  await running;
  return shown;
}


function makeGroup(overrides: Partial<GroupDto> & { id: string; name: string }): GroupDto {
  return {
    parent_id: null,
    expanded: true,
    sort_order: 0,
    icon: null,
    description: null,
    is_dynamic: false,
    is_proxmox: false,
    dynamic_last_error: null,
    ...overrides,
  };
}

function makeConn(
  overrides: Partial<ConnectionDto> & { id: string; name: string; protocol: string },
): ConnectionDto {
  return {
    host: "10.0.0.1",
    port: 22,
    username: "root",
    domain: null,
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
    ...overrides,
  };
}

function makeTab(overrides: Partial<AppTab> & { id: string; title: string }): AppTab {
  return {
    kind: "terminal",
    status: "connected",
    ...overrides,
  };
}

function resetStore(): void {
  store.groups = [];
  store.connections = [];
  store.searchQuery = "";
  store.sortMode = "order";
  store.clearAllFilters();
  store.settingsOpen = false;
  store.settings = { ...store.settings, ui_confirm_close_connected_tab: false };
  store.tabs = [{ id: "welcome", kind: "welcome", title: "Welcome", status: "connected" }];
  store.activeTabId = "welcome";
  store.closeSplit();
}

describe("NookStore — buildTree, search, sort, and multi-select filters", () => {
  beforeEach(() => {
    resetStore();
    store.groups = [
      makeGroup({ id: "g-casa", name: "Casa", sort_order: 2 }),
      makeGroup({
        id: "g-pve",
        name: "Proxmox Casa",
        parent_id: "g-casa",
        is_dynamic: true,
        is_proxmox: true,
        sort_order: 0,
      }),
      makeGroup({ id: "g-work", name: "Alpha Infra", sort_order: 1 }),
    ];
    store.connections = [
      makeConn({
        id: "c-pve-1",
        name: "wikijs-docs",
        host: "10.0.1.10",
        protocol: "ssh",
        group_id: "g-pve",
        tags: ["docs", "prod"],
        is_pinned: true,
        sort_order: 2,
      }),
      makeConn({
        id: "c-pve-2",
        name: "win-rdp",
        host: "10.0.1.20",
        port: 3389,
        protocol: "rdp",
        group_id: "g-pve",
        tags: ["windows"],
        sort_order: 1,
      }),
      makeConn({
        id: "c-work-1",
        name: "bastion-eu",
        host: "192.168.50.1",
        protocol: "ssh",
        group_id: "g-work",
        tags: ["prod"],
        sort_order: 0,
      }),
      makeConn({
        id: "c-root-vnc",
        name: "kvm-console",
        host: "10.0.9.9",
        port: 5900,
        protocol: "vnc",
        group_id: null,
        tags: ["lab"],
        sort_order: 0,
      }),
    ];
  });

  it("shows what is in a group found by its name", () => {
    store.searchQuery = "casa";
    const [casa] = store.buildTree().roots;
    expect(casa.children[0].connections.map((c) => c.id)).toEqual(["c-pve-2", "c-pve-1"]);
    store.searchQuery = "";
  });

  it("finds words in any order, also those of the group", () => {
    const found = (query: string): string[] => {
      store.searchQuery = query;
      return store.buildTree().roots.flatMap((n) => [n, ...n.children]).flatMap((n) => n.connections.map((c) => c.id));
    };
    expect(found("docs casa")).toEqual(["c-pve-1"]);
    expect(found("rdp  win")).toEqual(["c-pve-2"]);
    expect(found("docs nowhere")).toEqual([]);
    store.searchQuery = "";
  });

  it("sorts the numbers in names as numbers", () => {
    store.connections = ["web10", "web2", "Web1"].map((name) => makeConn({ id: name, name, protocol: "ssh", group_id: null }));
    store.sortMode = "name-asc";
    expect(store.buildTree().ungrouped.map((c) => c.id)).toEqual(["Web1", "web2", "web10"]);
    store.sortMode = "order";
  });

  it("opens a web connection on its port", () => {
    const urlOf = (host: string, port: number): string | undefined => {
      store.tabs = [];
      store.openWebBookmark(makeConn({ id: "w", name: "w", host, port, protocol: "web" }));
      return store.tabs[0]?.webConfig?.url;
    };
    expect(urlOf("https://srv", 8443)).toBe("https://srv:8443");
    expect(urlOf("https://srv/path?a=b:1", 8443)).toBe("https://srv:8443/path?a=b:1");
    expect(urlOf("http://srv", 443)).toBe("http://srv");
    expect(urlOf("https://srv:9000/x", 8443)).toBe("https://srv:9000/x");
    expect(urlOf("https://[::1]", 8443)).toBe("https://[::1]:8443");
    expect(urlOf("srv", 8443)).toBe("https://srv:8443");
  });

  it("builds nested hierarchy and respects sort modes (order, name-asc, name-desc)", () => {
    const byOrder = store.buildTree();
    expect(byOrder.roots.map((n) => n.group.id)).toEqual(["g-work", "g-casa"]);
    expect(byOrder.roots[1].children[0].connections.map((c) => c.id)).toEqual([
      "c-pve-2",
      "c-pve-1",
    ]);
    expect(byOrder.ungrouped.map((c) => c.id)).toEqual(["c-root-vnc"]);

    store.cycleSortMode();
    expect(store.sortMode).toBe("name-asc");
    const asc = store.buildTree();
    expect(asc.roots.map((n) => n.group.name)).toEqual(["Alpha Infra", "Casa"]);
    expect(asc.roots[1].children[0].connections.map((c) => c.name)).toEqual([
      "wikijs-docs",
      "win-rdp",
    ]);

    store.cycleSortMode();
    expect(store.sortMode).toBe("name-desc");
    const desc = store.buildTree();
    expect(desc.roots.map((n) => n.group.name)).toEqual(["Casa", "Alpha Infra"]);
  });

  it("filters by search query across name, host, protocol, and tags", () => {
    store.searchQuery = "192.168.50";
    const byHost = store.buildTree();
    expect(byHost.roots).toHaveLength(1);
    expect(byHost.roots[0].connections.map((c) => c.id)).toEqual(["c-work-1"]);
    expect(byHost.ungrouped).toHaveLength(0);

    store.searchQuery = "docs";
    const byTag = store.buildTree();
    expect(byTag.roots[0].children[0].connections.map((c) => c.id)).toEqual(["c-pve-1"]);
  });

  it("supports multi-select filterTypes (active, proxmox, ssh, vnc_rdp), favorites, and tags", () => {
    store.tabs = [
      ...store.tabs,
      makeTab({ id: "t-1", title: "wikijs-docs", connectionId: "c-pve-1", status: "connected" }),
    ];

    // Active sessions filter
    store.toggleFilterType("active");
    expect(store.hasActiveFilters()).toBe(true);
    const activeOnly = store.buildTree();
    expect(activeOnly.roots).toHaveLength(1);
    expect(activeOnly.roots[0].children[0].connections.map((c) => c.id)).toEqual(["c-pve-1"]);
    expect(activeOnly.ungrouped).toHaveLength(0);

    // Combine active + vnc_rdp (union across filterTypes)
    store.toggleFilterType("vnc_rdp");
    const activeOrDesktop = store.buildTree();
    expect(activeOrDesktop.roots[0].children[0].connections.map((c) => c.id)).toEqual([
      "c-pve-2",
      "c-pve-1",
    ]);
    expect(activeOrDesktop.ungrouped.map((c) => c.id)).toEqual(["c-root-vnc"]);

    // Favorites intersects with filterTypes
    store.filterFavorites = true;
    const favOnly = store.buildTree();
    expect(favOnly.roots[0].children[0].connections.map((c) => c.id)).toEqual(["c-pve-1"]);
    expect(favOnly.ungrouped).toHaveLength(0);

    // Clear all resets everything
    store.clearAllFilters();
    expect(store.hasActiveFilters()).toBe(false);

    // Filter by Proxmox group inheritance
    store.toggleFilterType("proxmox");
    const pveOnly = store.buildTree();
    expect(pveOnly.roots.map((r) => r.group.id)).toEqual(["g-casa"]);
    expect(pveOnly.ungrouped).toHaveLength(0);

    // Filter by tag (matches connection tag or ancestor group name)
    store.clearAllFilters();
    store.toggleFilterTag("prod");
    const prodOnly = store.buildTree();
    expect(prodOnly.roots.map((r) => r.group.id)).toEqual(["g-work", "g-casa"]);
    expect(prodOnly.ungrouped).toHaveLength(0);
  });
});

describe("NookStore — Settings workspace view, Split View, and Tab operations", () => {
  beforeEach(() => {
    resetStore();
    store.tabs = [
      { id: "welcome", kind: "welcome", title: "Welcome", status: "connected" },
      makeTab({ id: "t-a", title: "server-a", sessionId: "s-a" }),
      makeTab({ id: "t-b", title: "server-b", sessionId: "s-b" }),
      makeTab({ id: "t-c", title: "server-c", sessionId: "s-c" }),
    ];
    store.activeTabId = "t-a";
  });

  it("opens Settings as a dedicated view without creating a TitleBar tab, and closes on selectTab", () => {
    const initialCount = store.tabs.length;
    store.openSettingsTab();
    expect(store.settingsOpen).toBe(true);
    expect(store.tabs).toHaveLength(initialCount);
    expect(store.tabs.some((t) => t.kind === "settings")).toBe(false);

    store.toggleSettings();
    expect(store.settingsOpen).toBe(false);

    store.openSettingsTab();
    store.selectTab("t-b");
    expect(store.settingsOpen).toBe(false);
    expect(store.activeTabId).toBe("t-b");
  });

  it("manages Split View (toggleSplit, selectTab routing across panes, closeSplit)", () => {
    store.toggleSplit("right");
    expect(store.splitMode).toBe("right");
    expect(store.secondaryTabId).toBeNull();
    expect(store.focusedPane).toBe("secondary");

    // Selecting another tab while secondary pane is focused assigns it to secondary pane
    store.selectTab("t-b");
    expect(store.secondaryTabId).toBe("t-b");
    expect(store.activeTabId).toBe("t-a");

    // Selecting the primary tab shifts focus to primary
    store.selectTab("t-a");
    expect(store.focusedPane).toBe("primary");

    // Toggling the same split mode closes split cleanly
    store.toggleSplit("right");
    expect(store.splitMode).toBe("none");
    expect(store.secondaryTabId).toBeNull();
    expect(store.focusedPane).toBe("primary");
  });

  it("pins tabs to the front and protects pinned tabs from closeOtherTabs / closeTabsToSide", async () => {
    store.togglePinTab("t-b");
    expect(store.tabs[0].id).toBe("t-b");
    expect(store.tabs[0].pinned).toBe(true);

    // Close tabs to the right of t-a (should close t-c, leaving pinned t-b, welcome, t-a)
    await store.closeTabsToSide("t-a", "right");
    expect(store.tabs.map((t) => t.id)).toEqual(["t-b", "welcome", "t-a"]);

    // Close other tabs keeping welcome -> pinned t-b survives, unpinned t-a closes
    await store.closeOtherTabs("welcome");
    expect(store.tabs.map((t) => t.id)).toEqual(["t-b", "welcome"]);
  });

  it("parses openQuickDesktop targets (IPv4, custom port, IPv6, ephemeral password)", () => {
    expect(store.openQuickDesktop("rdp", "admin@10.0.0.5:13389", "s3cr3t")).toBe(true);
    const created = store.tabs[store.tabs.length - 1];
    expect(created.kind).toBe("desktop");
    expect(created.desktopConfig?.host).toBe("10.0.0.5");
    expect(created.desktopConfig?.port).toBe(13389);
    expect(created.desktopConfig?.username).toBe("admin");
    // Ephemeral password is consumed once and then cleared
    expect(store.consumeDesktopPassword(created.id)).toBe("s3cr3t");
    expect(store.consumeDesktopPassword(created.id)).toBeNull();

    expect(store.openQuickDesktop("vnc", "[::1]:5999")).toBe(true);
    const vncTab = store.tabs[store.tabs.length - 1];
    expect(vncTab.desktopConfig?.host).toBe("::1");
    expect(vncTab.desktopConfig?.port).toBe(5999);

    expect(store.openQuickDesktop("vnc", "2001:db8::1")).toBe(true);
    expect(store.tabs.at(-1)?.desktopConfig?.host).toBe("2001:db8::1");
  });

  it("broadcasts terminal input only to other connected tabs with broadcast enabled", async () => {
    const api = await import("./api");
    vi.mocked(api.writePty).mockClear();

    store.tabs = [
      makeTab({ id: "t-src", title: "node-1", sessionId: "s-1", broadcast: true, status: "connected" }),
      makeTab({ id: "t-peer", title: "node-2", sessionId: "s-2", broadcast: true, status: "connected" }),
      makeTab({ id: "t-off", title: "node-3", sessionId: "s-3", broadcast: false, status: "connected" }),
      makeTab({ id: "t-dead", title: "node-4", sessionId: "s-4", broadcast: true, status: "exited" }),
    ];

    store.broadcastInput("t-src", "uptime\n");
    expect(api.writePty).toHaveBeenCalledTimes(1);
    expect(api.writePty).toHaveBeenCalledWith("s-2", "uptime\n");

    // A paste is marked only for the terminals whose program asked for it.
    vi.mocked(api.writePty).mockClear();
    store.broadcastPaste("t-src", "a\nb");
    expect(api.writePty).toHaveBeenLastCalledWith("s-2", "a\rb");
    const handle = { getOutput: () => "", getSelection: () => "", marksPaste: () => true };
    const unregister = store.registerTerminalHandle("t-peer", handle);
    store.broadcastPaste("t-src", "a\nb");
    expect(api.writePty).toHaveBeenLastCalledWith("s-2", "\x1b[200~a\rb\x1b[201~");

    // The same for a snippet of several lines that is only inserted; elsewhere it would run, so ask.
    store.activeTabId = "t-peer";
    const snippet = {
      id: "sn", name: "Two", command: "a\nb", description: null, category: null, tags: [], confirm_before_run: false,
    };
    const insert = () => store.runSnippetInActiveTerminal(snippet, false);
    expect(await answering(insert, true)).toHaveLength(0);
    expect(api.writePty).toHaveBeenLastCalledWith("s-2", "\x1b[200~a\rb\x1b[201~");
    unregister();
    vi.mocked(api.writePty).mockClear();
    expect(await answering(insert, false)).toHaveLength(1);
    expect(api.writePty).not.toHaveBeenCalled();
  });

  it("never shows one tab in both panes after the primary one closes", async () => {
    store.tabs = [
      makeTab({ id: "t-1", title: "1" }),
      makeTab({ id: "t-2", title: "2" }),
      makeTab({ id: "t-3", title: "3" }),
    ];
    store.activeTabId = "t-2";
    store.splitMode = "right";
    store.secondaryTabId = "t-1";
    await store.closeTab("t-2", true);
    expect([store.activeTabId, store.secondaryTabId]).toEqual(["t-3", "t-1"]);

    // With a single tab left there is nothing to split.
    await store.closeTab("t-3", true);
    expect(store.activeTabId).toBe("t-1");
    expect(store.splitMode).toBe("none");
  });

  it("records in the backend and shows the recording when it ends", async () => {
    const api = await import("./api");
    const start = vi.spyOn(api, "startRecording").mockResolvedValue(undefined);
    const stop = vi.spyOn(api, "stopRecording").mockResolvedValue("a.cast");
    const isRecording = () => store.tabs.find((t) => t.id === "t-a")?.recording;
    store.tabs = store.tabs.map((t) => (t.id === "t-a" ? { ...t, sessionId: "s-a", title: "web" } : t));
    await store.toggleTabRecording("t-a");
    expect(start).toHaveBeenCalledWith("s-a", "web");
    expect(isRecording()).toBe(true);
    await store.toggleTabRecording("t-a");
    expect(stop).toHaveBeenCalledWith("s-a");
    expect(isRecording()).toBe(false);
    expect(store.recordingsView).toEqual({ id: "a.cast" });
    store.recordingsView = null;

    start.mockRejectedValue("disk full");
    await store.toggleTabRecording("t-a");
    expect(isRecording()).toBe(false);
    expect(store.toast?.kind).toBe("error");
  });

  it("never sends snippets or scripts to a background terminal when Welcome is active, and respects confirm_before_run", async () => {
    const api = await import("./api");
    vi.clearAllMocks();
    store.activeTabId = "welcome";

    const snippet = {
      id: "sn-1",
      name: "Reboot",
      command: "sudo reboot",
      description: null,
      category: null,
      tags: [],
      confirm_before_run: true,
    };

    // From Welcome tab, nothing must be sent even though t-a/t-b/t-c are connected.
    await store.runSnippetInActiveTerminal(snippet, true);
    expect(api.writePty).not.toHaveBeenCalled();
    expect(store.toast?.kind).toBe("error");

    await store.runScriptInActiveTerminal({
      id: "check.sh",
      kind: "bash",
      path: "/tmp/check.sh",
      content: "echo hi",
    });
    expect(api.writePty).not.toHaveBeenCalled();

    // Switch to active terminal t-a: confirm_before_run=true cancels when user declines.
    store.activeTabId = "t-a";
    const run = () => store.runSnippetInActiveTerminal(snippet, true);
    expect(await answering(run, false)).toHaveLength(1);
    expect(api.writePty).not.toHaveBeenCalled();

    // When user confirms, command is sent strictly to t-a ("s-a").
    await answering(run, true);
    expect(api.writePty).toHaveBeenCalledTimes(1);
    expect(api.writePty).toHaveBeenCalledWith("s-a", "sudo reboot\r");
  });

  it("asks before scripts, broadcasts and pastes that reach a protected system", async () => {
    const api = await import("./api");
    vi.clearAllMocks();
    const { groups, connections, tabs, activeTabId, settings } = store;
    const group = { expanded: true, sort_order: 0, icon: null, description: null, is_dynamic: false, is_proxmox: false, dynamic_last_error: null };
    store.groups = [
      { ...group, id: "g-live", name: "Live", parent_id: null, environment: "PROD" },
      { ...group, id: "g-inner", name: "Inner", parent_id: "g-live" },
    ];
    store.connections = [
      makeConn({ id: "c-prod", name: "db", protocol: "ssh", group_id: "g-inner" }),
      makeConn({ id: "c-dev", name: "dev", protocol: "ssh", group_id: "g-inner", environment: "development" }),
    ];
    expect([store.environmentOf("c-prod"), store.environmentOf("c-dev"), store.environmentOf(null)]).toEqual(["production", "development", null]);
    store.tabs = [
      makeTab({ id: "t-prod", title: "db", connectionId: "c-prod", sessionId: "s-prod", protocol: "ssh" }),
      makeTab({ id: "t-dev", title: "dev", connectionId: "c-dev", sessionId: "s-dev", protocol: "ssh", broadcast: true }),
    ];
    store.settings = { ...settings, terminal_confirm_multiline_paste: false };
    const snippet = { id: "s", name: "Up", command: "uptime", description: null, category: null, tags: [], confirm_before_run: false };
    const script = { id: "a.sh", kind: "bash" as const, path: "/tmp/a.sh", content: "ls" };

    store.activeTabId = "t-dev";
    expect(await answering(() => store.runSnippetInActiveTerminal(snippet, true), true)).toHaveLength(0);
    store.activeTabId = "t-prod";
    vi.mocked(api.writePty).mockClear();
    expect(await answering(() => store.runSnippetInActiveTerminal(snippet, true), false)).toHaveLength(1);
    expect(await answering(() => store.runScriptInActiveTerminal(script), false)).toHaveLength(1);
    expect(api.writePty).not.toHaveBeenCalled();

    expect([store.asksBeforePaste("t-prod"), store.asksBeforePaste("t-dev")]).toEqual([true, false]);
    expect(await answering(() => store.toggleTabBroadcast("t-prod"), false)).toHaveLength(1);
    expect(store.tabs[0].broadcast).toBeFalsy();
    expect(await answering(() => store.toggleTabBroadcast("t-prod"), true)).toHaveLength(1);
    expect(store.tabs[0].broadcast).toBe(true);
    expect(store.asksBeforePaste("t-dev")).toBe(true);
    // Turning it off never asks.
    expect(await answering(() => store.toggleTabBroadcast("t-prod"), false)).toHaveLength(0);

    // Inserting several lines asks too, where the program marks a paste or not.
    const lines = { ...snippet, command: "one\ntwo" };
    expect(await answering(() => store.runSnippetInActiveTerminal(lines, false), false)).toHaveLength(1);

    // A terminal that becomes a protected one leaves a broadcast that nobody confirmed.
    expect(store.tabs[1].broadcast).toBe(true);
    const live = store.connections.map((c) => ({ ...c, environment: "production" }));
    const inside = store as unknown as { applyInventory(snap: unknown): void };
    inside.applyInventory({ config_dir: "", platform: "macos", groups: store.groups, connections: live, warnings: [] });
    expect(store.tabs[1].broadcast).toBe(false);

    // So does one whose environment the user protects, and one that is no longer protected is not asked about.
    inside.applyInventory({ config_dir: "", platform: "macos", groups: store.groups, connections, warnings: [] });
    store.connections = [makeConn({ id: "c-dev", name: "dev", protocol: "ssh", environment: "development" }), makeConn({ id: "c-prod", name: "db", protocol: "ssh", environment: "production" })];
    store.tabs = store.tabs.map((t) => ({ ...t, broadcast: t.id === "t-dev" }));
    const ui_environments = [{ name: "production", protected: false }, { name: "development", protected: true }];
    vi.mocked(api.getSettings).mockResolvedValueOnce({ ...store.settings, ui_environments });
    await store.loadSettings();
    expect(store.tabs.find((t) => t.id === "t-dev")?.broadcast).toBe(false);
    expect([store.asksBeforePaste("t-prod"), store.asksBeforePaste("t-dev")]).toEqual([false, true]);
    Object.assign(store, { groups, connections, tabs, activeTabId, settings });
  });

  it("asks confirmation before deleting connections or groups and aborts when declined", async () => {
    const api = await import("./api");
    vi.clearAllMocks();

    const conn = makeConn({ id: "c-del", name: "db-prod", host: "10.0.0.5", protocol: "ssh" });
    const grp = makeGroup({ id: "g-del", name: "Prod" });

    await answering(() => store.removeConnection(conn), false);
    await answering(() => store.deleteGroupById(grp), false);
    expect(api.deleteConnections).not.toHaveBeenCalled();
    expect(api.deleteGroup).not.toHaveBeenCalled();

    await answering(() => store.removeConnection(conn), true);
    await answering(() => store.deleteGroupById(grp), true);
    expect(api.deleteConnections).toHaveBeenCalledWith(["c-del"]);
    expect(api.deleteGroup).toHaveBeenCalledWith("g-del");
  });

  it("asks before an edit leaves a stored password behind, and repeats it only when confirmed", async () => {
    const api = await import("./api");
    vi.clearAllMocks();
    const blocked = "vault-move-blocked: \"web\": Bitwarden is locked. Unlock it first.";
    const grp = makeGroup({ id: "g-del", name: "Prod" });
    const remove = () => store.deleteGroupById(grp, true);

    vi.mocked(api.deleteGroup).mockRejectedValueOnce(blocked);
    await answering(remove, false);
    expect(vi.mocked(api.deleteGroup).mock.calls).toEqual([["g-del"]]);

    vi.mocked(api.deleteGroup)
      .mockRejectedValueOnce(blocked)
      .mockResolvedValueOnce({
        config_dir: "/tmp",
        platform: "macos",
        groups: [],
        connections: [],
        warnings: [],
        vault_warning: "Password not moved",
      });
    await answering(remove, true);
    expect(vi.mocked(api.deleteGroup).mock.calls.slice(1)).toEqual([["g-del"], ["g-del", true]]);
    expect(store.toast?.kind).toBe("error");
    expect(store.toast?.message).toContain("Password not moved");
  });

  it("confirms before closing a connected tab when ui_confirm_close_connected_tab is enabled", async () => {
    store.settings = { ...store.settings, ui_confirm_close_connected_tab: true };

    expect(store.activeSessionCount()).toBe(3);

    await answering(() => store.closeTab("t-a"), false);
    expect(store.tabs.some((t) => t.id === "t-a")).toBe(true);

    await answering(() => store.closeTab("t-a"), true);
    expect(store.tabs.some((t) => t.id === "t-a")).toBe(false);

    // Exited tabs close without prompting
    store.markSessionExited("s-b");
    expect(await answering(() => store.closeTab("t-b"), false)).toHaveLength(0);
    expect(store.tabs.some((t) => t.id === "t-b")).toBe(false);
  });

  it("asks once when closing several connected tabs, and keeps them all when declined", async () => {
    store.settings = { ...store.settings, ui_confirm_close_connected_tab: true };
    const before = store.tabs.length;
    expect(await answering(() => store.closeAllTabs(), false)).toHaveLength(1);
    expect(store.tabs).toHaveLength(before);
    expect(await answering(() => store.closeAllTabs(), true)).toHaveLength(1);
    expect(store.activeSessionCount()).toBe(0);
  });

  it("does not change or save workspaces while workspaces.json is damaged", async () => {
    const api = await import("./api");
    const ws = store.saveWorkspace({ name: "Pair", layout: "dual_horizontal", connectionIds: [] });
    const before = store.workspaces;
    vi.mocked(api.getWorkspacesJson).mockRejectedValueOnce(new Error("workspaces.json is damaged"));
    await store.loadWorkspacesFromDisk();
    expect(store.workspacesError).toContain("damaged");

    store.toggleWorkspaceFavorite(ws!.id);
    expect(store.cloneWorkspace(ws!)).toBeNull();
    store.deleteWorkspace(ws!.id);
    expect(store.workspaces).toEqual(before);
    expect(() => store.importWorkspacesFromJson(JSON.stringify(ws))).toThrow("damaged");

    vi.mocked(api.getWorkspacesJson).mockResolvedValueOnce(null);
    await store.loadWorkspacesFromDisk();
    expect(store.workspacesError).toBeNull();
    store.deleteWorkspace(ws!.id);
  });

  it("reports unreadable settings instead of silently using the defaults", async () => {
    const api = await import("./api");
    vi.mocked(api.getSettings).mockRejectedValueOnce("config.toml is damaged");
    await store.loadSettings();
    expect(store.settingsError).toBe("config.toml is damaged");
    await store.loadSettings();
    expect(store.settingsError).toBeNull();
  });

  it("asks before quitting only while sessions are live, once for repeated requests", async () => {
    store.settings = { ...store.settings, ui_confirm_close_connected_tab: true };
    let results: boolean[] = [];
    const quitTwice = async () => {
      results = await Promise.all([store.confirmQuit(), store.confirmQuit()]);
    };
    expect(await answering(quitTwice, false)).toHaveLength(1);
    expect(results).toEqual([false, false]);

    store.tabs = [{ id: "welcome", kind: "welcome", title: "Welcome", status: "connected" }];
    expect(await answering(quitTwice, false)).toHaveLength(0);
    expect(results).toEqual([true, true]);
  });

  it("reconnectTab replaces sessionId in-place on the same tab and restores connected status", async () => {
    store.tabs = [
      makeTab({
        id: "t-local",
        title: "Local Shell",
        protocol: "local",
        sessionId: "s-old",
        status: "exited",
      }),
    ];
    store.activeTabId = "t-local";

    const ok = await store.reconnectTab("t-local");
    expect(ok).toBe(true);
    expect(store.tabs).toHaveLength(1);
    expect(store.tabs[0].id).toBe("t-local");
    expect(store.tabs[0].sessionId).toBe("s-local-2");
    expect(store.tabs[0].status).toBe("connected");
  });

  /** Waits until `ready` holds, for work the store does in the background. */
  const until = (ready: () => boolean) => vi.waitFor(() => expect(ready()).toBe(true));

  it("reconnects and closes the panes of a workspace", async () => {
    const api = await import("./api");
    vi.spyOn(api, "checkConnectionHostKeys").mockResolvedValue({ status: "known" } as never);
    const conns = ["w1", "w2"].map((id) => makeConn({ id, name: id, protocol: "ssh" }));
    const rdp = makeConn({ id: "w3", name: "w3", protocol: "rdp", domain: "LAB", rdp_disable_nla: true });
    store.connections = [...conns, rdp];
    const layout = {
      type: "split",
      id: "s1",
      direction: "vertical",
      ratio: 50,
      first: { type: "pane", id: "a" },
      second: {
        type: "split",
        id: "s2",
        direction: "horizontal",
        ratio: 50,
        first: { type: "pane", id: "b" },
        second: { type: "pane", id: "c" },
      },
    } as const;
    store.tabs = [];
    let next = 0;
    vi.mocked(api.spawnConnection).mockImplementation(async (id) => {
      next += 1;
      if (id === "w2" && next === 2) throw new Error("no route to host");
      return { session_id: `pane-${next}`, title: id, command_preview: "ssh", connecting: true };
    });
    await store.openWorkspace({
      id: "ws",
      name: "Lab",
      layout: "custom",
      customLayout: layout,
      connectionIds: ["w1", "w2", "w3"],
    } as never);
    const panes = () => store.tabs[0].workspacePanes!.map((p) => p.tab);
    expect(panes()[2].desktopConfig).toMatchObject({
      domain: "LAB",
      nlaEnabled: false,
      ignoreCertificate: false,
    });

    expect(panes()[0].status).toBe("connecting");
    store.markSessionReady("pane-1");
    expect(panes()[0].status).toBe("connected");
    expect(panes()[1]).toMatchObject({ status: "exited", error: "no route to host" });

    expect(await store.reconnectTab(panes()[1].id)).toBe(true);
    expect(panes()[1]).toMatchObject({ status: "connecting", sessionId: "pane-3" });
    expect(store.activePane(store.tabs[0])?.id).toBe(panes()[1].id);

    await store.closeTab(panes()[0].id, true);
    expect(api.closePty).toHaveBeenCalledWith("pane-1");
    expect(panes().map((t) => t.connectionId)).toEqual(["w2", "w3"]);
    expect(store.tabs[0].workspaceCustomLayout).toEqual(layout.second);
  });

  it("opens the connections of a workspace in tabs, without waiting for those that are off", async () => {
    const api = await import("./api");
    const known = { status: "known" } as never;
    let refuse = (_: Error) => {};
    const check = vi.spyOn(api, "checkConnectionHostKeys").mockImplementation((id) =>
      id === "off" ? new Promise((_, reject) => (refuse = reject)) : Promise.resolve(known),
    );
    check.mockClear();
    vi.mocked(api.spawnConnection).mockImplementation(async (id) => ({ session_id: `s-${id}`, title: id, command_preview: "ssh" }));
    store.connections = ["one", "off", "two"].map((id) => makeConn({ id, name: id, protocol: "ssh" }));
    store.tabs = [];
    const opening = store.openWorkspaceInTabs({
      id: "ws",
      name: "Lab",
      layout: "grid_2x2",
      connectionIds: ["one", "off", "two", "two", "deleted"],
      favorite: false,
    });
    // All are asked while the one that is off has not answered.
    await until(() => check.mock.calls.length === 3);
    refuse(new Error("no route to host"));
    await opening;
    expect(store.tabs.map((t) => [t.kind, t.connectionId])).toEqual([
      ["terminal", "one"],
      ["terminal", "two"],
      ["terminal", "two"],
    ]);
    expect(store.toast?.message).toContain("no longer exists");
    expect(store.toast?.message).toContain("off: no route to host");

    // Those that are open are shown again. A key that is not known is asked about.
    check.mockClear();
    check.mockResolvedValue({ status: "unknown", known_hosts_name: "off", fingerprint: "SHA256:x" } as never);
    const again = store.openConnections(store.connections);
    await until(() => store.hostKeyPrompt !== null);
    check.mockResolvedValue(known);
    store.cancelHostKeyPrompt();
    await again;
    expect(check.mock.calls.every(([id]) => id === "off")).toBe(true);
    expect(store.tabs).toHaveLength(3);
    check.mockRestore();
  });

  it("asks once to unlock the vault for all, and opens none when the user does not", async () => {
    const api = await import("./api");
    const secret = vi.spyOn(api, "checkConnectionSecret").mockResolvedValue({ needs_unlock: true, backend_label: "Vault" } as never);
    store.connections = ["a", "b"].map((id) => makeConn({ id, name: id, protocol: "rdp", password_source: "vault" }));
    store.tabs = [];
    const opening = store.openConnections(store.connections);
    await until(() => store.vaultUnlockPrompt !== null);
    store.resolveVaultUnlockPrompt(false);
    await opening;
    expect(store.vaultUnlockPrompt).toBeNull();
    expect(store.tabs).toHaveLength(0);
    secret.mockRestore();
  });

  it("hides the sidebar when a workspace opens, only when told to", async () => {
    const api = await import("./api");
    vi.spyOn(api, "checkConnectionHostKeys").mockResolvedValue({ status: "known" } as never);
    store.connections = [makeConn({ id: "w1", name: "w1", protocol: "ssh" })];
    const ws = { id: "ws", name: "Lab", layout: "single", connectionIds: ["w1"] } as never;
    const open = async () => {
      store.tabs = [];
      store.sidebarOpen = true;
      await store.openWorkspace(ws);
    };
    store.settings = { ...api.DEFAULT_SETTINGS };
    await open();
    expect(store.sidebarOpen).toBe(true);

    store.settings = { ...api.DEFAULT_SETTINGS, ui_workspace_hide_sidebar_on_open: true };
    await open();
    expect(store.sidebarOpen).toBe(false);
    await store.closeTab(store.tabs[0].id, true);
    expect(store.sidebarOpen).toBe(true);

    await store.openLocalShell();
    expect(store.sidebarOpen).toBe(true);
    store.settings = { ...api.DEFAULT_SETTINGS };
  });

  it("keeps the panes of a workspace in place when one of its connections was deleted", async () => {
    const api = await import("./api");
    vi.spyOn(api, "checkConnectionHostKeys").mockResolvedValue({ status: "known" } as never);
    store.connections = ["w2", "w3"].map((id) => makeConn({ id, name: id, protocol: "ssh" }));
    store.tabs = [];
    const pane = (id: string) => ({ type: "pane", id }) as const;
    const split = { type: "split", id: "s", direction: "vertical", ratio: 30 } as const;
    await store.openWorkspace({
      id: "ws",
      name: "Lab",
      layout: "custom",
      customLayout: { ...split, first: pane("a"), second: { ...split, first: pane("b"), second: pane("c") } },
      connectionIds: ["deleted", "w2", "w3"],
      favorite: false,
    });
    expect(store.tabs[0].workspaceCustomLayout).toEqual({ ...split, first: pane("b"), second: pane("c") });
    expect(store.tabs[0].workspacePanes!.map((p) => p.connectionId)).toEqual(["w2", "w3"]);
    expect(store.toast?.message).toContain("no longer exists");
  });

  it("starts the same quick connection again on Reconnect and Duplicate", async () => {
    const api = await import("./api");
    vi.spyOn(api, "checkQuickConnectHostKey").mockResolvedValue({ status: "known" } as never);
    const spawn = vi
      .spyOn(api, "spawnQuickConnect")
      .mockResolvedValue({ session_id: "q-1", title: "root@srv", command_preview: "ssh" });
    store.tabs = [];
    await store.openQuickConnect("root@srv:2222", "ssh", "first");
    const tab = store.tabs[0];
    expect(tab.title).toBe("root@srv");
    expect(JSON.stringify(tab)).not.toContain("first");
    const args = ["root@srv:2222", 100, 30, "ssh", "typed"];
    await answering(() => store.reconnectTab(tab.id), { password: "typed" });
    expect(spawn).toHaveBeenLastCalledWith(...args);
    await answering(() => store.duplicateTab(store.tabs[0]), { password: "typed" });
    expect(spawn).toHaveBeenCalledTimes(3);
    expect(spawn).toHaveBeenLastCalledWith(...args);
    expect(store.tabs).toHaveLength(2);
  });

  it("sends a snippet with its values, once confirmed and only after the login", async () => {
    const api = await import("./api");
    vi.spyOn(api, "checkConnectionHostKeys").mockResolvedValue({ status: "known" } as never);
    vi.mocked(api.spawnConnection).mockResolvedValue({
      session_id: "sn",
      title: "srv",
      command_preview: "ssh",
      connecting: true,
    });
    vi.mocked(api.writePty).mockClear();
    store.tabs = [];
    const conn = makeConn({ id: "sn-conn", name: "srv", protocol: "ssh" });
    const snippet = {
      id: "s",
      name: "Restart",
      command: "restart ${unit}",
      description: null,
      category: null,
      tags: [],
      confirm_before_run: true,
    };
    await answering(() => store.executeSnippetOnConnection(conn, snippet), false);
    expect(store.tabs).toHaveLength(0);

    const running = store.executeSnippetOnConnection(conn, snippet);
    await until(() => dialogs.current?.kind === "input");
    dialogs.accept({ unit: "web" });
    await until(() => dialogs.current?.kind === "confirm");
    dialogs.accept();
    await until(() => store.tabs[0]?.sessionId === "sn");
    expect(api.writePty).not.toHaveBeenCalled();
    store.markSessionReady("sn");
    await running;
    expect(api.writePty).toHaveBeenCalledWith("sn", "restart web\r");
  });

  it("cancels a connection whose tab is closed while it is being opened", async () => {
    const api = await import("./api");
    vi.spyOn(api, "checkConnectionHostKeys").mockResolvedValue({ status: "known" } as never);
    const cancel = vi.spyOn(api, "cancelLaunch").mockResolvedValue(undefined);
    let finish: (s: { session_id: string; title: string; command_preview: string }) => void = () => {};
    vi.mocked(api.spawnConnection).mockReturnValueOnce(new Promise((r) => (finish = r)));
    store.tabs = [];
    const opening = store.openConnection(makeConn({ id: "slow", name: "slow", protocol: "ssh" }));
    await until(() => store.tabs.length === 1);
    await store.closeTab(store.tabs[0].id, true);
    expect(cancel).toHaveBeenCalledTimes(1);
    finish({ session_id: "late", title: "slow", command_preview: "ssh" });
    await opening;
    expect(api.closePty).toHaveBeenCalledWith("late");
    expect(store.tabs.some((t) => t.sessionId === "late")).toBe(false);
  });

  it("shows every unknown host key on the way, jump host first, before connecting", async () => {
    const api = await import("./api");
    const hostKey = (name: string, status: "unknown" | "known", jump: boolean) => ({
      status,
      host: name,
      port: 22,
      is_jump_host: jump,
      known_hosts_name: name,
      known_hosts_file: null,
      key_type: "ssh-ed25519",
      fingerprint: `SHA256:${name}`,
      expected_fingerprint: null,
      detail: null,
    });
    const check = vi
      .spyOn(api, "checkConnectionHostKeys")
      .mockResolvedValueOnce(hostKey("gateway", "unknown", true))
      .mockResolvedValueOnce(hostKey("server", "unknown", false))
      .mockResolvedValueOnce(hostKey("server", "known", false));
    const accept = vi.spyOn(api, "acceptSshHostKey").mockResolvedValue(undefined);
    vi.mocked(api.spawnConnection).mockClear();
    const conn = makeConn({ id: "via-jump", name: "server", protocol: "ssh", ssh_proxy_jump: "gateway" });

    const opening = store.openConnection(conn, true);
    await vi.waitFor(() => expect(store.hostKeyPrompt?.host).toBe("gateway"));
    await store.confirmHostKeyPrompt();
    await vi.waitFor(() => expect(store.hostKeyPrompt?.host).toBe("server"));
    expect(api.spawnConnection).not.toHaveBeenCalled();
    await store.confirmHostKeyPrompt();
    await opening;
    expect(accept.mock.calls).toEqual([
      ["gateway", "SHA256:gateway"],
      ["server", "SHA256:server"],
    ]);
    expect(api.spawnConnection).toHaveBeenCalledTimes(1);

    vi.mocked(api.spawnConnection).mockClear();
    check.mockResolvedValueOnce(hostKey("server", "unknown", false));
    const refused = store.openConnection(conn, true);
    await vi.waitFor(() => expect(store.hostKeyPrompt).not.toBeNull());
    store.cancelHostKeyPrompt();
    await refused;
    expect(api.spawnConnection).not.toHaveBeenCalled();
    check.mockRestore();
    accept.mockRestore();
  });

  it("unlocks the vaults of the jump host and of the server before it checks the host keys", async () => {
    const api = await import("./api");
    const bastion = makeConn({
      id: "bastion",
      name: "bastion",
      protocol: "ssh",
      password_source: "vault",
    });
    // The server itself needs no vault: only the way to it does.
    const inner = makeConn({ id: "inner", name: "inner", protocol: "sftp", password_source: "none" });
    store.connections = [bastion, inner];
    store.tabs = [];
    let locked = true;
    const hops = vi.spyOn(api, "jumpHostConnectionIds").mockResolvedValue(["bastion"]);
    const secret = vi
      .spyOn(api, "checkConnectionSecret")
      .mockImplementation(async () => ({ needs_unlock: locked, backend_label: "Vault" }) as never);
    const check = vi
      .spyOn(api, "checkConnectionHostKeys")
      .mockResolvedValue({ status: "known" } as never);
    check.mockClear();

    const cancelled = store.openConnection(inner);
    await until(() => store.vaultUnlockPrompt !== null);
    expect(store.vaultUnlockPrompt?.actionLabel).toBe('connect to "inner"');
    expect(check).not.toHaveBeenCalled();
    store.resolveVaultUnlockPrompt(false);
    await cancelled;
    expect(check).not.toHaveBeenCalled();
    expect(store.tabs).toHaveLength(0);

    const opening = store.openConnection(inner);
    await until(() => store.vaultUnlockPrompt !== null);
    locked = false;
    store.resolveVaultUnlockPrompt(true);
    await opening;
    expect(check).toHaveBeenCalledTimes(1);
    expect(store.tabs.map((t) => t.kind)).toEqual(["sftp"]);

    for (const spy of [hops, secret, check]) spy.mockRestore();
  });

  it("asks about the host key before it opens SFTP from a menu, and only for a new browser", async () => {
    const api = await import("./api");
    const unknown = { status: "unknown", known_hosts_name: "srv", fingerprint: "SHA256:srv" };
    const check = vi.spyOn(api, "checkConnectionHostKeys").mockResolvedValue(unknown as never);
    check.mockClear();
    const conn = makeConn({ id: "ssh-sftp", name: "srv", protocol: "ssh" });
    store.tabs = [];

    const refused = store.openSftpBrowser(conn);
    await until(() => store.hostKeyPrompt !== null);
    expect(store.tabs).toHaveLength(0);
    store.cancelHostKeyPrompt();
    await refused;
    expect(store.tabs).toHaveLength(0);

    check.mockResolvedValue({ status: "known" } as never);
    await Promise.all([store.openSftpBrowser(conn), store.openSftpBrowser(conn)]);
    expect(store.tabs.map((t) => t.kind)).toEqual(["sftp"]);

    check.mockClear();
    await store.openSftpBrowser(conn);
    expect(check).not.toHaveBeenCalled();
    expect(store.tabs).toHaveLength(1);
    check.mockRestore();
  });

  it("prompts for ${var} placeholders in snippets and substitutes entered values", async () => {
    const api = await import("./api");
    vi.mocked(api.writePty).mockClear();
    store.tabs = [
      makeTab({ id: "t-a", title: "Srv A", sessionId: "s-a", status: "connected" }),
    ];
    store.activeTabId = "t-a";

    const withVars = {
      id: "sn-vars",
      name: "Check service",
      command: "systemctl status ${service:-nginx} && ss -tlnp | grep ${port}",
      description: null,
      category: null,
      tags: [],
      confirm_before_run: false,
    };
    const [asked] = await answering(() => store.runSnippetInActiveTerminal(withVars), {
      service: "caddy",
      port: "443",
    });
    expect(asked.kind === "input" && asked.options.fields).toEqual([
      { name: "service", label: "service", initial: "nginx" },
      { name: "port", label: "port", initial: "" },
    ]);

    expect(api.writePty).toHaveBeenCalledWith(
      "s-a",
      "systemctl status caddy && ss -tlnp | grep 443\r",
    );

    // Cancelling any variable prompt aborts sending
    vi.mocked(api.writePty).mockClear();
    const cancelled = {
      id: "sn-vars-cancel",
      name: "Cancel test",
      command: "echo ${target}",
      description: null,
      category: null,
      tags: [],
      confirm_before_run: false,
    };
    await answering(() => store.runSnippetInActiveTerminal(cancelled), false);
    expect(api.writePty).not.toHaveBeenCalled();
  });
});

describe("NookStore — several connections at once", () => {
  const plain = { metaKey: false, ctrlKey: false, shiftKey: false };
  const inventory = (connections: ConnectionDto[]) => ({
    config_dir: "/tmp",
    platform: "macos" as const,
    groups: store.groups,
    connections,
    warnings: [],
  });

  beforeEach(() => {
    vi.clearAllMocks();
    resetStore();
    store.groups = [makeGroup({ id: "g", name: "Group" }), makeGroup({ id: "closed", name: "Shut" })];
    store.expandedGroups = { g: true };
    store.connections = [
      makeConn({ id: "a", name: "a", protocol: "ssh", group_id: "g", sort_order: 0, tags: ["old"] }),
      makeConn({ id: "b", name: "b", protocol: "ssh", group_id: "g", sort_order: 1 }),
      makeConn({ id: "hidden", name: "hidden", protocol: "ssh", group_id: "closed" }),
      makeConn({ id: "c", name: "c", protocol: "ssh", sort_order: 0 }),
      makeConn({ id: "d", name: "d", protocol: "ssh", sort_order: 1 }),
    ];
  });

  it("selects one by one, as a range, and starts again with a plain click", () => {
    store.selectConnection("a", plain);
    store.selectConnection("c", { ...plain, shiftKey: true });
    expect(store.selectedConnectionIds).toEqual(["a", "b", "c"]);
    store.selectConnection("b", { ...plain, shiftKey: true });
    expect(store.selectedConnectionIds).toEqual(["a", "b"]);
    store.selectConnection("d", { ...plain, metaKey: true });
    store.selectConnection("a", { ...plain, metaKey: true });
    expect(store.selectedConnectionIds).toEqual(["b", "d"]);
    store.openConnectionMenu(store.connections[1], 0, 0);
    expect(store.selectedConnections().map((c) => c.id)).toEqual(["b", "d"]);
    store.selectConnection("c", plain);
    expect(store.selectedConnectionIds).toEqual(["c"]);
  });

  it("moves all of them when one is dragged, in the order of the sidebar", async () => {
    const api = await import("./api");
    vi.mocked(api.moveConnections).mockImplementation(async () => inventory(store.connections));
    store.selectConnection("d", plain);
    store.selectConnection("b", { ...plain, ctrlKey: true });
    await store.dropConnections("b", "closed");
    expect(vi.mocked(api.moveConnections).mock.calls.map((c) => c[0])).toEqual([["b", "d"]]);
    vi.mocked(api.moveConnections).mockClear();
    await store.dropConnections("a", null);
    expect(vi.mocked(api.moveConnections).mock.calls.map((c) => c[0])).toEqual([["a"]]);
  });

  it("changes several with one call, and says why when it fails", async () => {
    const api = await import("./api");
    const save = vi.mocked(api.changeConnections);
    save.mockResolvedValueOnce(inventory(store.connections)).mockRejectedValueOnce(new Error("read-only"));
    const change = { username: "ada", port: null, addTags: ["new"], removeTags: ["old"] };
    const several = store.connections.slice(0, 3);
    expect(await store.changeConnections(several, change)).toBe(true);
    expect(save).toHaveBeenCalledExactlyOnceWith(several.map((c) => c.id), change);
    expect(await store.changeConnections(several, change)).toBe(false);
    expect(store.toast?.message).toContain("read-only");
  });

  it("changes SSH options only where there are any", async () => {
    const api = await import("./api");
    const [ssh, rdp] = store.connections;
    const both = [{ ...ssh, protocol: "ssh" }, { ...rdp, protocol: "rdp" }];
    const save = vi.mocked(api.changeConnections);
    save.mockReset().mockImplementation(async () => inventory(store.connections));
    const change = { username: null, port: null, addTags: [], removeTags: [], ssh: { ssh_x11_forwarding: false } };
    expect(await store.changeConnections(both, change)).toBe(true);
    await store.changeConnections(both, { ...change, addTags: ["new"] });
    expect(save.mock.calls.map((c) => c[0])).toEqual([[ssh.id], [ssh.id, rdp.id]]);
  });

  it("asks once before deleting several", async () => {
    const api = await import("./api");
    store.selectConnection("a", plain);
    store.selectConnection("b", { ...plain, shiftKey: true });
    const shown = await answering(() => store.removeConnections(store.selectedConnections()), false);
    expect(shown).toHaveLength(1);
    expect(api.deleteConnections).not.toHaveBeenCalled();
  });
});
