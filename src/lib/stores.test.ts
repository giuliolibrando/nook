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
    deleteConnection: vi.fn().mockResolvedValue({
      config_dir: "/tmp",
      platform: "macos",
      groups: [],
      connections: [],
      warnings: [],
    }),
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
  });

  it("records terminal chunks and exports recording log on stop", () => {
    const origCreate = URL.createObjectURL;
    const origRevoke = URL.revokeObjectURL;
    let capturedBlob: Blob | null = null;
    URL.createObjectURL = vi.fn((blob: Blob) => {
      capturedBlob = blob;
      return "blob:nook-rec";
    });
    URL.revokeObjectURL = vi.fn();

    store.toggleTabRecording("t-a");
    expect(store.tabs.find((t) => t.id === "t-a")?.recording).toBe(true);

    store.appendRecordingChunk("t-a", "hello ");
    store.appendRecordingChunk("t-a", "nook\n");

    store.toggleTabRecording("t-a");
    expect(store.tabs.find((t) => t.id === "t-a")?.recording).toBe(false);
    expect(capturedBlob).not.toBeNull();
    expect(URL.revokeObjectURL).toHaveBeenCalledWith("blob:nook-rec");

    URL.createObjectURL = origCreate;
    URL.revokeObjectURL = origRevoke;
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

  it("asks confirmation before deleting connections or groups and aborts when declined", async () => {
    const api = await import("./api");
    vi.clearAllMocks();

    const conn = makeConn({ id: "c-del", name: "db-prod", host: "10.0.0.5", protocol: "ssh" });
    const grp = makeGroup({ id: "g-del", name: "Prod" });

    await answering(() => store.removeConnection(conn), false);
    await answering(() => store.deleteGroupById(grp), false);
    expect(api.deleteConnection).not.toHaveBeenCalled();
    expect(api.deleteGroup).not.toHaveBeenCalled();

    await answering(() => store.removeConnection(conn), true);
    await answering(() => store.deleteGroupById(grp), true);
    expect(api.deleteConnection).toHaveBeenCalledWith("c-del");
    expect(api.deleteGroup).toHaveBeenCalledWith("g-del");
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
