import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { ConnectionDto, GroupDto } from "../lib/types";

vi.mock("../lib/api", async (importOriginal) => {
  const actual = await importOriginal<typeof import("../lib/api")>();
  return {
    ...actual,
    closeDesktopSession: vi.fn().mockResolvedValue(undefined),
    closePty: vi.fn().mockResolvedValue(undefined),
    stopMonitoring: vi.fn().mockResolvedValue(undefined),
    getSettings: vi.fn().mockResolvedValue({ ...actual.DEFAULT_SETTINGS }),
    saveSettings: vi.fn().mockImplementation(async (s) => s),
    listTerminalThemes: vi.fn().mockResolvedValue(["Follow System", "Catppuccin Mocha", "Nord"]),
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
      preferred_backend: "system_keyring",
      preferred_backend_label: "System Keyring",
      backends: [],
    }),
    spawnQuickConnect: vi.fn().mockResolvedValue({
      session_id: "qc-1",
      title: "10.0.0.5",
      command_preview: "ssh root@10.0.0.5",
    }),
    listImportSources: vi.fn().mockResolvedValue([
      {
        id: "rustconn_native",
        name: "RustConn Native (.rcn)",
        description: "Import from a RustConn native export file",
        icon: "code-file",
        available: true,
        requires_file: true,
        extensions: ["rcn"],
      },
      {
        id: "csv_file",
        name: "CSV",
        description: "Import connections from a comma-separated CSV file",
        icon: "table",
        available: true,
        requires_file: true,
        extensions: ["csv"],
      },
    ]),
    pickImportFile: vi.fn().mockResolvedValue("/tmp/hosts.csv"),
    runImportSource: vi.fn().mockResolvedValue({
      imported_count: 2,
      skipped_duplicates: 0,
      passwords_not_imported: 0,
      skipped_entries: 0,
      warning_count: 0,
      error_count: 0,
      issues: [],
      waiting: [],
      inventory: {
        config_dir: "/tmp",
        platform: "macos",
        groups: [],
        connections: [],
        warnings: [],
      },
    }),
    setGroupExpanded: vi.fn().mockResolvedValue(undefined),
  };
});

import ConnectionContextMenu from "./ConnectionContextMenu.svelte";
import ConnectionModal from "./ConnectionModal.svelte";
import GroupContextMenu from "./GroupContextMenu.svelte";
import GroupModal from "./GroupModal.svelte";
import ImportModal from "./ImportModal.svelte";
import NewConnectionPickerModal from "./NewConnectionPickerModal.svelte";
import QuickConnectModal from "./QuickConnectModal.svelte";
import SettingsView from "./SettingsView.svelte";
import Sidebar from "./Sidebar.svelte";
import TabContextMenu from "./TabContextMenu.svelte";
import TitleBar from "./TitleBar.svelte";
import { runImportSource } from "../lib/api";
import { store } from "../lib/stores.svelte";

function sampleGroup(id: string, name: string): GroupDto {
  return {
    id,
    name,
    parent_id: null,
    expanded: true,
    sort_order: 0,
    icon: null,
    description: null,
    is_dynamic: false,
    is_proxmox: false,
    dynamic_last_error: null,
  };
}

function sampleConn(id: string, name: string, protocol: string, groupId: string | null): ConnectionDto {
  return {
    id,
    name,
    host: "10.0.0.10",
    port: protocol === "rdp" ? 3389 : 22,
    username: "ops",
    domain: null,
    protocol,
    group_id: groupId,
    tags: ["prod"],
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
}

function resetUiStore(): void {
  store.platform = "macos";
  store.loading = false;
  store.loadError = null;
  store.sidebarOpen = true;
  store.activeRail = "connections";
  store.searchQuery = "";
  store.clearAllFilters();
  store.settingsOpen = false;
  store.quickConnectOpen = false;
  store.newConnectionPickerOpen = false;
  store.connectionModalOpen = false;
  store.editingConnection = null;
  store.newConnectionInitialProtocol = null;
  store.groups = [];
  store.connections = [];
  store.expandedGroups = {};
  store.tabs = [{ id: "welcome", kind: "welcome", title: "Welcome", status: "connected" }];
  store.activeTabId = "welcome";
  store.closeSplit();
}

beforeEach(() => {
  resetUiStore();
});

afterEach(() => {
  cleanup();
});

describe("Svelte 5 Component UI Tests", () => {
  it("QuickConnectModal updates default port on protocol switch and launches Quick Desktop for RDP", async () => {
    store.quickConnectOpen = true;
    render(QuickConnectModal);

    expect(screen.getByText("Quick Connect")).toBeTruthy();
    expect(screen.getAllByText(/Temporary session/).length).toBeGreaterThanOrEqual(2);

    const protoSelect = screen.getByLabelText("Protocol") as HTMLSelectElement;
    const portInput = screen.getByLabelText("Port") as HTMLInputElement;
    const hostInput = screen.getByLabelText("Host") as HTMLInputElement;

    expect(portInput.value).toBe("22");

    await fireEvent.change(protoSelect, { target: { value: "rdp" } });
    expect(portInput.value).toBe("3389");

    await fireEvent.change(protoSelect, { target: { value: "vnc" } });
    expect(portInput.value).toBe("5900");

    await fireEvent.change(protoSelect, { target: { value: "rdp" } });
    await fireEvent.input(hostInput, { target: { value: "10.0.1.99" } });

    const connectBtn = screen.getByRole("button", { name: "Connect" });
    await fireEvent.click(connectBtn);

    expect(store.quickConnectOpen).toBe(false);
    const createdTab = store.tabs.find((t) => t.kind === "desktop");
    expect(createdTab?.desktopConfig?.protocol).toBe("rdp");
    expect(createdTab?.desktopConfig?.host).toBe("10.0.1.99");
    expect(createdTab?.desktopConfig?.port).toBe(3389);
  });

  it("NewConnectionPickerModal filters protocols live and opens ConnectionModal with selected protocol", async () => {
    store.newConnectionPickerOpen = true;
    render(NewConnectionPickerModal);

    expect(screen.getByText("New Connection")).toBeTruthy();
    expect(screen.getByText("SECURE SHELL")).toBeTruthy();
    expect(screen.getByText("REMOTE DESKTOP & WEB")).toBeTruthy();
    expect(screen.getByText("TERMINAL & SHELL")).toBeTruthy();
    expect(screen.getByText("INFRASTRUCTURE")).toBeTruthy();

    const filterInput = screen.getByPlaceholderText("Filter protocols...");
    await fireEvent.input(filterInput, { target: { value: "kubernetes" } });

    expect(screen.getByText("Kubernetes")).toBeTruthy();
    expect(screen.queryByText("Mosh")).toBeNull();

    await fireEvent.click(screen.getByText("Kubernetes"));
    expect(store.newConnectionPickerOpen).toBe(false);
    expect(store.connectionModalOpen).toBe(true);
    expect(store.newConnectionInitialProtocol).toEqual({ id: "kubernetes", port: 6443 });
  });

  it("offers a custom command, also when editing one, and no Zero Trust", async () => {
    store.openNewConnectionModal();
    render(NewConnectionPickerModal);
    render(ConnectionModal);
    expect(await screen.findByText("Custom Command")).toBeTruthy();
    expect(screen.queryByText(/Zero Trust/i)).toBeNull();
    await fireEvent.click(screen.getByText("Custom Command"));
    // The backend stores a custom command under this name.
    const chosen = await screen.findByDisplayValue<HTMLSelectElement>("Custom Command");
    expect(chosen.value).toBe("zerotrust");
    expect(screen.getByPlaceholderText("command to run")).toBeTruthy();
    expect(screen.queryByText(/Zero Trust/i)).toBeNull();
    store.connectionModalOpen = false;
  });

  it("SettingsView renders all 7 consolidated sections, filters navigation by search, and switches active section", async () => {
    store.settingsOpen = true;
    render(SettingsView);

    expect(screen.getByRole("heading", { name: "General & Appearance" })).toBeTruthy();
    expect(screen.getByText("Backup & Restore")).toBeTruthy();
    expect(screen.getByText("Monitoring")).toBeTruthy();
    expect(screen.getByText("Secrets & SSH Agent")).toBeTruthy();

    const searchInput = screen.getByPlaceholderText("Search settings...");
    await fireEvent.input(searchInput, { target: { value: "proxy" } });

    const navBtn = screen.getByRole("button", { name: "Network & Clients" });
    expect(navBtn).toBeTruthy();
    expect(screen.queryByRole("button", { name: "General & Appearance" })).toBeNull();

    await fireEvent.click(navBtn);
    expect(screen.getByRole("heading", { name: "Network & Clients" })).toBeTruthy();
  });

  it("the settings search names the matching rows and leads to them", async () => {
    const scrolled: Element[] = [];
    Element.prototype.scrollIntoView = function (this: Element) {
      scrolled.push(this);
    };
    store.settingsOpen = true;
    render(SettingsView);

    const search = screen.getByPlaceholderText("Search settings...");
    await fireEvent.input(search, { target: { value: "ai assi" } });
    await fireEvent.click(screen.getByRole("button", { name: /Share with AI \(MCP\)/ }));
    await waitFor(() => expect(scrolled).toHaveLength(1));
    expect(scrolled[0].classList.contains("setting-found")).toBe(true);
    expect(scrolled[0].textContent).toContain("Share with AI (MCP)");

    // Enter opens the first match, in another section too.
    await fireEvent.input(search, { target: { value: "scrollback" } });
    await fireEvent.keyDown(search, { key: "Enter" });
    await waitFor(() => expect(scrolled).toHaveLength(2));
    expect(screen.getByRole("heading", { name: "Terminal & Shell" })).toBeTruthy();

    // A shortcut lies in a closed group: it is opened.
    await fireEvent.input(search, { target: { value: "split right" } });
    await fireEvent.keyDown(search, { key: "Enter" });
    await waitFor(() => expect(scrolled).toHaveLength(3), { timeout: 3000 });
    expect(scrolled[2].classList.contains("kb-item")).toBe(true);
  });

  it("TitleBar leaves the window buttons to the system and toggles Split View", async () => {
    store.platform = "macos";
    const mac = render(TitleBar);

    expect(screen.getByRole("tab", { name: /Welcome/ })).toBeTruthy();
    expect(mac.container.querySelector(".traffic-spacer")).toBeTruthy();

    await fireEvent.click(screen.getByLabelText("Split Right"));
    expect(store.splitMode).toBe("right");

    // Windows and Linux put their own title bar above this one.
    for (const platform of ["windows", "linux"]) {
      cleanup();
      store.platform = platform;
      const { container } = render(TitleBar);
      expect(container.querySelector(".traffic-spacer")).toBeNull();
      const controls = [...container.querySelectorAll(".right-controls button")].map((b) => b.getAttribute("aria-label"));
      expect(controls).toEqual(["Split Right", "Split Down"]);
    }
  });

  it("Sidebar filters connections via search and Filter Popover multi-select checkboxes", async () => {
    store.groups = [sampleGroup("g-1", "Homelab")];
    store.expandedGroups = { "g-1": true };
    store.connections = [
      sampleConn("c-ssh", "proxmox-node", "ssh", "g-1"),
      sampleConn("c-rdp", "windows-workstation", "rdp", "g-1"),
    ];

    render(Sidebar);

    expect(screen.getByText("proxmox-node")).toBeTruthy();
    expect(screen.getByText("windows-workstation")).toBeTruthy();

    // Open Filter Popover and select SSH
    await fireEvent.click(screen.getByLabelText("Filter connections"));
    await fireEvent.click(screen.getByText("SSH"));

    expect(screen.getByText("proxmox-node")).toBeTruthy();
    expect(screen.queryByText("windows-workstation")).toBeNull();

    // Clicking "All" clears filters and restores both
    await fireEvent.click(screen.getByText("All"));
    expect(screen.getByText("windows-workstation")).toBeTruthy();
  });

  it("Sidebar can be used with the keyboard alone", async () => {
    store.groups = [sampleGroup("g-1", "Homelab")];
    store.expandedGroups = { "g-1": false };
    store.connections = [sampleConn("c-1", "one", "ssh", "g-1"), sampleConn("c-2", "two", "ssh", "g-1")];
    const open = vi.spyOn(store, "openConnection").mockResolvedValue(null);
    const remove = vi.spyOn(store, "removeConnections").mockResolvedValue(undefined);
    render(Sidebar);
    const focused = (): string => (document.activeElement as HTMLElement).dataset.conn ?? (document.activeElement as HTMLElement).dataset.group ?? "";
    const press = (key: string, more = {}) => fireEvent.keyDown(document.activeElement!, { key, ...more });

    // A click gives the focus, which WebKit does not do by itself.
    await fireEvent.click(screen.getByText("Homelab"));
    expect([focused(), store.expandedGroups["g-1"]]).toEqual(["g-1", true]);
    await press("ArrowDown");
    expect([focused(), store.selectedConnectionId]).toEqual(["c-1", "c-1"]);
    await press("ArrowDown", { shiftKey: true });
    expect(store.selectedConnectionIds).toEqual(["c-1", "c-2"]);
    await press("ArrowUp");
    await press("Enter");
    expect(open).toHaveBeenCalledWith(expect.objectContaining({ id: "c-1" }));
    await press("Delete");
    expect(remove).toHaveBeenCalledTimes(1);

    // Delete on a group must not touch the connection that was selected before.
    await press("ArrowLeft");
    expect([focused(), store.selectedConnectionId]).toEqual(["g-1", null]);
    store.selectedConnectionId = "c-2";
    await press("Delete");
    expect(remove).toHaveBeenCalledTimes(1);
    await press("ArrowLeft");
    expect(store.expandedGroups["g-1"]).toBe(false);
    await press("ArrowRight");
    expect(store.expandedGroups["g-1"]).toBe(true);
    open.mockRestore();
    remove.mockRestore();
  });

  it("ImportModal lists sources, filters by keyword, and runs selected file import", async () => {
    store.importModalOpen = true;
    render(ImportModal);

    expect(await screen.findByText("RustConn Native (.rcn)")).toBeTruthy();
    expect(screen.getByText("CSV")).toBeTruthy();

    const search = screen.getByPlaceholderText("Search import sources...");
    await fireEvent.input(search, { target: { value: "csv" } });
    expect(screen.queryByText("RustConn Native (.rcn)")).toBeNull();
    expect(screen.getByText("CSV")).toBeTruthy();

    await fireEvent.click(screen.getByRole("button", { name: /Import File/ }));
    await vi.waitFor(() => {
      expect(store.importModalOpen).toBe(false);
    });
  });

  it("ImportModal shows what a file has, and imports only what is chosen", async () => {
    const inventory = { config_dir: "/tmp", platform: "macos", groups: [], connections: [], warnings: [] };
    const none = { imported_count: 0, skipped_duplicates: 0, passwords_not_imported: 0, skipped_entries: 0, warning_count: 0, error_count: 0, issues: [], waiting: [], inventory };
    const key = (name: string) => ({ name, host: `${name}.lan`, port: 22, protocol: "ssh", folder: "Lab", nth: 0 });
    const planned = { username: null, via: null, existing: null, refused: null };
    vi.mocked(runImportSource).mockResolvedValueOnce({
      ...none,
      preview: {
        connections: [{ ...planned, key: key("web") }, { ...planned, key: key("db"), via: "gate (gate.lan)" }, { ...planned, key: key("old"), existing: "old" }],
        new_folders: 1,
        issues: ["Skipped line 4: Invalid syntax"],
      },
    });
    store.importModalOpen = true;
    render(ImportModal);
    await fireEvent.click(await screen.findByText("CSV"));
    await fireEvent.click(screen.getByRole("button", { name: /Import File/ }));

    expect(await screen.findByText("Already here")).toBeTruthy();
    expect(screen.getByText("Skipped line 4: Invalid syntax")).toBeTruthy();
    expect(screen.getByText(/through gate \(gate\.lan\)/)).toBeTruthy();
    expect(runImportSource).toHaveBeenLastCalledWith("csv_file", "/tmp/hosts.csv", null, null, []);
    await fireEvent.click(screen.getByRole("checkbox", { name: /db/ }));
    await fireEvent.click(screen.getByRole("button", { name: "Import 1 Connection" }));
    await vi.waitFor(() => expect(store.importModalOpen).toBe(false));
    expect(runImportSource).toHaveBeenLastCalledWith("csv_file", "/tmp/hosts.csv", null, [key("web")], []);
  });

  it("ImportModal updates those already here only when they are chosen", async () => {
    const inventory = { config_dir: "/tmp", platform: "macos", groups: [], connections: [], warnings: [] };
    const none = { imported_count: 0, skipped_duplicates: 0, passwords_not_imported: 0, skipped_entries: 0, warning_count: 0, error_count: 0, issues: [], waiting: [], inventory };
    const key = (name: string) => ({ name, host: `${name}.lan`, port: 22, protocol: "ssh", folder: "", nth: 0 });
    const planned = { username: null, via: null, refused: null };
    vi.mocked(runImportSource).mockResolvedValueOnce({
      ...none,
      preview: {
        connections: [
          { ...planned, key: key("web"), existing: "web", changes: [{ field: "key_path", before: null, after: '"/k"' }, { field: "startup_command", before: '"****"', after: '"****"' }, { field: "tags", before: "[]", after: '["a","b"]' }] },
          { ...planned, key: key("same"), existing: "same", changes: [] },
        ],
        new_folders: 0,
        issues: [],
      },
    });
    store.importModalOpen = true;
    render(ImportModal);
    await fireEvent.click(await screen.findByText("CSV"));
    await fireEvent.click(screen.getByRole("button", { name: /Import File/ }));

    expect(await screen.findByText("SSH key file: (None) → /k")).toBeTruthy();
    expect(screen.getByText("Tags: (None) → a, b")).toBeTruthy();
    expect(screen.getByText("startup command: (changed, not shown)")).toBeTruthy();
    expect(screen.getByRole<HTMLInputElement>("checkbox", { name: /same\.lan/ }).disabled).toBe(true);
    expect(screen.getByRole<HTMLInputElement>("checkbox", { name: /web\.lan/ }).checked).toBe(false);
    await fireEvent.click(screen.getByRole("checkbox", { name: /Update those already here/ }));
    await fireEvent.click(screen.getByRole("button", { name: "Update 1 Connection" }));
    await vi.waitFor(() => expect(store.importModalOpen).toBe(false));
    expect(runImportSource).toHaveBeenLastCalledWith("csv_file", "/tmp/hosts.csv", null, [key("web")], []);
  });

  it("ImportModal shows what an import left out before it closes", async () => {
    vi.mocked(runImportSource).mockResolvedValueOnce({
      imported_count: 3,
      skipped_duplicates: 1,
      passwords_not_imported: 2,
      skipped_entries: 1,
      warning_count: 0,
      error_count: 0,
      issues: ["Skipped line 4: Invalid syntax"],
      waiting: [],
      inventory: { config_dir: "/tmp", platform: "macos", groups: [], connections: [], warnings: [] },
    });
    store.importModalOpen = true;
    render(ImportModal);
    await fireEvent.click(await screen.findByText("CSV"));
    await fireEvent.click(screen.getByRole("button", { name: /Import File/ }));

    expect(await screen.findByText("Skipped line 4: Invalid syntax")).toBeTruthy();
    expect(screen.getByText("Passwords not imported").nextElementSibling?.textContent).toBe("2");
    await fireEvent.click(screen.getByRole("button", { name: "Done" }));
    expect(store.importModalOpen).toBe(false);
  });

  it("ImportModal shows the commands of a file before it imports them", async () => {
    const waiting = [{ name: "web", commands: [{ when: "before_connect" as const, command: "touch x" }] }];
    const inventory = { config_dir: "/tmp", platform: "macos", groups: [], connections: [], warnings: [] };
    const nothing = { imported_count: 0, skipped_duplicates: 0, passwords_not_imported: 0, skipped_entries: 0, warning_count: 0, error_count: 0, issues: [], inventory };
    vi.mocked(runImportSource).mockResolvedValueOnce({ ...nothing, waiting });
    store.importModalOpen = true;
    render(ImportModal);
    await fireEvent.click(await screen.findByText("CSV"));
    await fireEvent.click(screen.getByRole("button", { name: /Import File/ }));

    expect(await screen.findByText("touch x")).toBeTruthy();
    expect(store.importModalOpen).toBe(true);
    await fireEvent.click(screen.getByRole("button", { name: "Allow and Import" }));
    await vi.waitFor(() => expect(store.importModalOpen).toBe(false));
    expect(runImportSource).toHaveBeenLastCalledWith("csv_file", "/tmp/hosts.csv", null, null, waiting);
  });

  it("GroupModal creates and edits plain groups only", async () => {
    store.groups = [sampleGroup("g-parent", "Root Folder")];
    store.openGroupModal();
    render(GroupModal);

    expect(screen.getByText("New Group")).toBeTruthy();
    expect(screen.queryByText("Proxmox VE")).toBeNull();
    expect(screen.queryByText("Dynamic Script")).toBeNull();

    cleanup();
    store.editingGroup = sampleGroup("g-edit", "Homelab");
    store.groupModalOpen = true;
    render(GroupModal);

    expect(screen.getByText("Edit Group")).toBeTruthy();
    const nameInput = screen.getByDisplayValue("Homelab") as HTMLInputElement;
    expect(nameInput.value).toBe("Homelab");
  });

  it("ConnectionContextMenu opens Tools flyout on hover for SSH connections and closes on Escape", async () => {
    const sshConn = sampleConn("c-ssh", "edge-01", "ssh", null);
    store.contextMenu = { x: 100, y: 100, connection: sshConn };
    render(ConnectionContextMenu);

    expect(screen.getByText("Connect")).toBeTruthy();
    const toolsBtn = screen.getByRole("button", { name: /Tools/ });
    expect(toolsBtn).toBeTruthy();

    await fireEvent.mouseEnter(toolsBtn.parentElement ?? toolsBtn);
    expect(screen.getByText("Open SFTP")).toBeTruthy();
    expect(screen.getByText("Edit Remote File…")).toBeTruthy();
    expect(screen.getByText("Start SOCKS Proxy")).toBeTruthy();

    await fireEvent.keyDown(window, { key: "Escape" });
    expect(store.contextMenu).toBeNull();
  });

  it("GroupContextMenu shows Refresh Proxmox VE for its folder and opens Sub-Group modal", async () => {
    const dynGroup: GroupDto = {
      ...sampleGroup("g-pve", "Proxmox Casa"),
      is_dynamic: true,
      is_proxmox: true,
    };
    store.groupContextMenu = { x: 80, y: 80, group: dynGroup };
    render(GroupContextMenu);

    expect(screen.getByText("Refresh Proxmox VE")).toBeTruthy();
    await fireEvent.click(screen.getByText("New Sub-Group…"));

    expect(store.groupContextMenu).toBeNull();
    expect(store.groupModalOpen).toBe(true);
    expect(store.groupModalInitialParentId).toBe("g-pve");
  });

  it("connects to all of a group, with its subgroups, from its menu", async () => {
    const open = vi.spyOn(store, "openConnections").mockResolvedValue(undefined);
    const conn = (id: string, group_id: string | null) => sampleConn(id, id, "ssh", group_id);
    store.groups = [sampleGroup("g", "Lab"), { ...sampleGroup("sub", "Sub"), parent_id: "g" }, sampleGroup("empty", "Empty")];
    store.connections = [conn("a", "g"), conn("b", "sub"), conn("other", null)];
    render(GroupContextMenu);
    store.groupContextMenu = { x: 80, y: 80, group: store.groups[0] };
    await fireEvent.click(await screen.findByText("Connect to All (2)"));
    expect(open.mock.lastCall?.[0].map((c) => c.id)).toEqual(["b", "a"]);

    store.groupContextMenu = { x: 80, y: 80, group: store.groups[2] };
    expect(await screen.findByText("New Sub-Group…")).toBeTruthy();
    expect(screen.queryByText(/Connect to All/)).toBeNull();
    open.mockRestore();
  });

  it("TabContextMenu pins tab and toggles Broadcast Input", async () => {
    const termTab = {
      id: "t-1",
      kind: "terminal" as const,
      title: "web-01",
      sessionId: "s-1",
      status: "connected" as const,
    };
    store.tabs = [...store.tabs, termTab];
    store.tabContextMenu = { x: 200, y: 40, tab: termTab };
    render(TabContextMenu);

    await fireEvent.click(screen.getByText("Pin Tab"));
    expect(store.tabs[0].id).toBe("t-1");
    expect(store.tabs[0].pinned).toBe(true);

    store.tabContextMenu = { x: 200, y: 40, tab: store.tabs[0] };
    cleanup();
    render(TabContextMenu);
    await fireEvent.click(screen.getByText("Broadcast Input"));
    expect(store.tabs[0].broadcast).toBe(true);
  });

  it("Sidebar search keeps all rapidly typed characters (<120ms) and filters to matching connections", async () => {
    const Sidebar = (await import("./Sidebar.svelte")).default;
    store.connections = [
      sampleConn("c-ssh", "ssh-prod", "ssh", null),
      sampleConn("c-vnc", "vnc-desktop", "vnc", null),
    ];
    store.groups = [];
    store.searchQuery = "";
    store.activeRail = "connections";

    render(Sidebar);
    const input = screen.getByPlaceholderText("Search...") as HTMLInputElement;

    // Simulate rapid typing well under the 120ms debounce window
    await fireEvent.input(input, { target: { value: "v" } });
    expect(input.value).toBe("v");
    await fireEvent.input(input, { target: { value: "vn" } });
    expect(input.value).toBe("vn");
    await fireEvent.input(input, { target: { value: "vnc" } });
    expect(input.value).toBe("vnc");

    // Wait for debounce to apply
    await new Promise((r) => setTimeout(r, 160));
    expect(input.value).toBe("vnc");
    expect(store.searchQuery).toBe("vnc");
    expect(screen.getByText("vnc-desktop")).toBeTruthy();
    expect(screen.queryByText("ssh-prod")).toBeNull();
  });

  it("NumberStepper accepts typed/pasted port numbers, supports arrow keys, and shows visible error for out-of-range values", async () => {
    const NumberStepper = (await import("./settings/NumberStepper.svelte")).default;
    let latest = 22;
    render(NumberStepper, {
      props: {
        value: 22,
        min: 1,
        max: 65535,
        step: 1,
        ariaLabel: "Port",
        onchange: (v: number) => {
          latest = v;
        },
      },
    });

    const input = screen.getByLabelText("Port") as HTMLInputElement;
    await fireEvent.focus(input);
    await fireEvent.input(input, { target: { value: "2201" } });
    await fireEvent.blur(input);
    expect(latest).toBe(2201);
    expect(input.value).toBe("2201");
    expect(screen.queryByRole("alert")).toBeNull();

    // ArrowUp increments by step
    await fireEvent.keyDown(input, { key: "ArrowUp" });
    expect(latest).toBe(2202);

    // Out-of-range value shows visible alert error
    await fireEvent.focus(input);
    await fireEvent.input(input, { target: { value: "99999" } });
    await fireEvent.blur(input);
    expect(screen.getByRole("alert").textContent).toContain("1");
    expect(screen.getByRole("alert").textContent).toContain("65535");
    // Neither the number typed so far is kept, nor does the form save without it.
    await fireEvent.focus(input);
    for (const typed of ["9", "999", "99999"]) await fireEvent.input(input, { target: { value: typed } });
    await fireEvent.blur(input);
    expect(latest).toBe(2202);
    expect(input.value).toBe("99999");
    expect(input.checkValidity()).toBe(false);
    await fireEvent.focus(input);
    await fireEvent.input(input, { target: { value: "80" } });
    await fireEvent.blur(input);
    expect(latest).toBe(80);
    expect(input.checkValidity()).toBe(true);
  });
});
