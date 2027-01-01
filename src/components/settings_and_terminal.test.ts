import { cleanup, fireEvent, render, screen } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type {
  AppTab,
  ConnectionDetailDto,
  ConnectionDto,
  GroupTreeNode,
  MonitoringEventDto,
  PtyDataEvent,
  PtyExitEvent,
  SettingsDto,
} from "../lib/types";

const mocked = vi.hoisted(() => {
  let ptyDataCb: ((ev: PtyDataEvent) => void) | null = null;
  let ptyExitCb: ((ev: PtyExitEvent) => void) | null = null;
  let monitorCb: ((ev: MonitoringEventDto) => void) | null = null;
  const xtermWrites: Uint8Array[] = [];

  return {
    getPtyDataCb: () => ptyDataCb,
    getPtyExitCb: () => ptyExitCb,
    getMonitorCb: () => monitorCb,
    xtermWrites,
    resetCallbacks: () => {
      ptyDataCb = null;
      ptyExitCb = null;
      monitorCb = null;
      xtermWrites.length = 0;
    },
    detectClientsTools: vi.fn().mockResolvedValue({
      core_clients: [
        {
          id: "ssh",
          label: "SSH Client",
          installed: true,
          path: "/usr/bin/ssh",
          version: "OpenSSH 9.8",
          source: "System",
          install_hint: null,
          install_commands: [],
          install_page: null,
        },
        {
          id: "mosh",
          label: "MOSH Client",
          installed: false,
          path: null,
          version: null,
          source: "System",
          install_hint: null,
          install_commands: ["brew install mosh"],
          install_page: null,
        },
      ],
      container_clients: [],
      openh264_available: true,
    }),
    listKeybindings: vi.fn().mockResolvedValue([
      {
        id: "application",
        label: "Application",
        subtitle: "Global shortcuts",
        items: [
          {
            action: "app.settings",
            label: "Open Settings",
            default_accel: "<Primary>comma",
            current_accel: "<Primary>comma",
            is_overridden: false,
          },
        ],
      },
    ]),
    setKeybindingOverride: vi.fn().mockResolvedValue([
      {
        id: "application",
        label: "Application",
        subtitle: "Global shortcuts",
        items: [
          {
            action: "app.settings",
            label: "Open Settings",
            default_accel: "<Primary>comma",
            current_accel: "<Control><Alt>k",
            is_overridden: true,
          },
        ],
      },
    ]),
    resetAllKeybindings: vi.fn().mockResolvedValue([
      {
        id: "application",
        label: "Application",
        subtitle: "Global shortcuts",
        items: [
          {
            action: "app.settings",
            label: "Open Settings",
            default_accel: "<Primary>comma",
            current_accel: "<Primary>comma",
            is_overridden: false,
          },
        ],
      },
    ]),
    getSshAgentInfo: vi.fn().mockResolvedValue({
      running: true,
      socket_path: "/tmp/agent.sock",
      loaded_keys: [
        {
          fingerprint: "SHA256:abc123",
          bits: 256,
          key_type: "ED25519",
          comment: "ops@macbook",
        },
      ],
      available_keys: [{ name: "id_ed25519", path: "/Users/test/.ssh/id_ed25519" }],
      error: null,
    }),
    backupSettingsArchive: vi.fn().mockResolvedValue({
      path: "/tmp/nook-backup.zip",
      files_count: 5,
    }),
    resetAllSettings: vi.fn().mockImplementation(async () => ({})),
    moveConnections: vi.fn().mockResolvedValue({
      config_dir: "/tmp",
      platform: "macos",
      groups: [],
      connections: [],
      warnings: [],
    }),
    onPtyData: vi.fn().mockImplementation(async (cb: (ev: PtyDataEvent) => void) => {
      ptyDataCb = cb;
      return () => {};
    }),
    onPtyExit: vi.fn().mockImplementation(async (cb: (ev: PtyExitEvent) => void) => {
      ptyExitCb = cb;
      return () => {};
    }),
    startMonitoring: vi.fn().mockImplementation(
      async (_sid: string, _cid: string, cb: (ev: MonitoringEventDto) => void) => {
        monitorCb = cb;
      },
    ),
    stopMonitoring: vi.fn().mockResolvedValue(undefined),
    writePty: vi.fn().mockResolvedValue(undefined),
    type: (_data: string): void => {},
    resizePty: vi.fn().mockResolvedValue(undefined),
  };
});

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
    modes = { bracketedPasteMode: true };
    dispose(): void {}
    write(data: Uint8Array | string): void {
      if (ArrayBuffer.isView(data)) {
        mocked.xtermWrites.push(data);
      }
    }
    writeln(): void {}
    onData(type: (data: string) => void): { dispose: () => void } {
      mocked.type = type;
      return { dispose: () => {} };
    }
    onTitleChange(): void {}
    parser = { registerOscHandler: () => ({ dispose() {} }) };
    onSelectionChange(): { dispose: () => void } {
      return { dispose: () => {} };
    }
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
  WebLinksAddon: class {},
}));

vi.mock("../lib/api", async (importOriginal) => {
  const actual = await importOriginal<typeof import("../lib/api")>();
  return {
    ...actual,
    detectClientsTools: mocked.detectClientsTools,
    listKeybindings: mocked.listKeybindings,
    setKeybindingOverride: mocked.setKeybindingOverride,
    resetAllKeybindings: mocked.resetAllKeybindings,
    getSshAgentInfo: mocked.getSshAgentInfo,
    backupSettingsArchive: mocked.backupSettingsArchive,
    pickImportFile: vi.fn(),
    restoreSettingsArchive: vi.fn(),
    resetAllSettings: vi.fn().mockResolvedValue({ ...actual.DEFAULT_SETTINGS }),
    moveConnections: mocked.moveConnections,
    onPtyData: mocked.onPtyData,
    onPtyExit: mocked.onPtyExit,
    startMonitoring: mocked.startMonitoring,
    stopMonitoring: mocked.stopMonitoring,
    writePty: mocked.writePty,
    resizePty: mocked.resizePty,
    getVaultStatus: vi.fn().mockResolvedValue({
      preferred_backend: "portable_encrypted_file",
      preferred_backend_label: "Portable Encrypted File",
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
      available_backends: ["Portable Encrypted File"],
      detected_managers: [],
      backend_profiles: [],
    }),
    unlockVaultBackend: vi.fn().mockResolvedValue({
      preferred_backend: "portable_encrypted_file",
      preferred_backend_label: "Portable Encrypted File",
      enable_fallback: false,
      kdbx_enabled: false,
      kdbx_path: null,
      kdbx_unlocked: false,
      bitwarden_unlocked: false,
      bitwarden_server_url: null,
      onepassword_unlocked: false,
      passbolt_unlocked: false,
      portable_unlocked: true,
      pass_store_dir: null,
      available_backends: ["Portable Encrypted File"],
      detected_managers: [],
      backend_profiles: [],
    }),
    setGroupExpanded: vi.fn().mockResolvedValue(undefined),
  };
});

import {
  createEmptyConnectionDetail,
  DEFAULT_SETTINGS,
  pickImportFile,
  restoreSettingsArchive,
} from "../lib/api";
import { dialogs } from "../lib/dialogs.svelte";
import { store } from "../lib/stores.svelte";
import TerminalView from "./TerminalView.svelte";
import TreeNode from "./TreeNode.svelte";
import ConnAdvancedSection from "./connection/ConnAdvancedSection.svelte";
import SettingsClientsTools from "./settings/SettingsClientsTools.svelte";
import SettingsAbout from "./settings/SettingsAbout.svelte";
import SettingsOps from "./settings/SettingsOps.svelte";
import SettingsSecretsAgent from "./settings/SettingsSecretsAgent.svelte";
import SettingsShortcuts from "./settings/SettingsShortcuts.svelte";

function makeConn(id: string, name: string, groupId: string | null): ConnectionDto {
  return {
    id,
    name,
    host: "10.0.0.1",
    port: 22,
    username: "ops",
    domain: null,
    protocol: "ssh",
    group_id: groupId,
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
}

beforeEach(() => {
  vi.clearAllMocks();
  mocked.resetCallbacks();
  store.platform = "macos";
  store.settings = { ...DEFAULT_SETTINGS };
  store.vaultStatus = null;
  store.draggingConnectionId = null;
  store.expandedGroups = { "g-1": true };
  store.tabs = [{ id: "welcome", kind: "welcome", title: "Welcome", status: "connected" }];
  store.activeTabId = "welcome";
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

describe("Settings Sub-Panels, ConnAdvancedSection, TreeNode D&D & TerminalView", () => {
  it("SettingsClientsTools renders detected binaries and displays install hint for missing tools", async () => {
    render(SettingsClientsTools);

    expect(await screen.findByText("SSH Client")).toBeTruthy();
    expect(screen.getByText("MOSH Client")).toBeTruthy();

    await fireEvent.click(screen.getByRole("button", { name: /Install/i }));
    expect(screen.getByText("brew install mosh")).toBeTruthy();
  });

  it("SettingsShortcuts expands category, records override, and resets all shortcuts", async () => {
    const draft: SettingsDto = { ...DEFAULT_SETTINGS };
    render(SettingsShortcuts, { props: { draft, oncommit: vi.fn() } });

    const catBtn = await screen.findByText("Application");
    await fireEvent.click(catBtn);
    expect(screen.getByText("Open Settings")).toBeTruthy();

    // Click shortcut badge to start recording, then press Ctrl+Alt+K
    const badgeBtn = screen.getByRole("button", { name: "⌘," });
    await fireEvent.click(badgeBtn);
    await fireEvent.keyDown(badgeBtn, { key: "k", ctrlKey: true, altKey: true });

    await vi.waitFor(() => {
      expect(mocked.setKeybindingOverride).toHaveBeenCalledWith("app.settings", "<Control><Alt>k");
    });

    // Now Reset All button appears since an override exists
    const resetAllBtn = await screen.findByRole("button", { name: /Reset All/i });
    await fireEvent.click(resetAllBtn);
    expect(mocked.resetAllKeybindings).toHaveBeenCalledTimes(1);
  });

  it("SettingsSecretsAgent displays SSH Agent keys and vault backend unlock state", async () => {
    const draft: SettingsDto = { ...DEFAULT_SETTINGS };
    render(SettingsSecretsAgent, { props: { draft, oncommit: vi.fn() } });

    expect(await screen.findByText("ops@macbook")).toBeTruthy();
    expect(screen.getByText("id_ed25519")).toBeTruthy();
  });

  it("SettingsOps renders Monitoring metrics and executes Backup ZIP + Danger Zone confirmation", async () => {
    const draft: SettingsDto = { ...DEFAULT_SETTINGS };
    render(SettingsOps, { props: { section: "monitoring", draft, oncommit: vi.fn() } });

    expect(screen.getByText("CPU usage")).toBeTruthy();
    expect(screen.getByText("Memory usage")).toBeTruthy();

    cleanup();
    render(SettingsOps, { props: { section: "backup", draft, oncommit: vi.fn() } });

    await fireEvent.click(screen.getByRole("button", { name: "Back Up…" }));
    await vi.waitFor(() => {
      expect(mocked.backupSettingsArchive).toHaveBeenCalledTimes(1);
    });

    // The question comes in a dialog of its own, never under the pointer that has just clicked.
    const reset = vi.spyOn(store, "resetSettingsToDefaults").mockResolvedValue(true);
    const button = screen.getByRole("button", { name: /Reset All to Defaults/i });
    await fireEvent.click(button);
    await vi.waitFor(() => expect(dialogs.current).not.toBeNull());
    expect(dialogs.current?.kind === "confirm" && dialogs.current.options.danger).toBe(true);
    dialogs.cancel();
    await Promise.resolve();
    expect(reset).not.toHaveBeenCalled();

    await fireEvent.click(button);
    await vi.waitFor(() => expect(dialogs.current).not.toBeNull());
    dialogs.accept();
    await vi.waitFor(() => expect(reset).toHaveBeenCalledTimes(1));
    reset.mockRestore();
  });

  it("says nothing when the place of a backup is not chosen", async () => {
    mocked.backupSettingsArchive.mockResolvedValueOnce(null);
    const toast = vi.spyOn(store, "showToast").mockImplementation(() => {});
    render(SettingsOps, { props: { section: "backup", draft: { ...DEFAULT_SETTINGS }, oncommit: vi.fn() } });
    const button = screen.getByRole<HTMLButtonElement>("button", { name: "Back Up…" });
    await fireEvent.click(button);
    await vi.waitFor(() => expect(button.disabled).toBe(false));
    expect(mocked.backupSettingsArchive).toHaveBeenLastCalledWith("Save Backup");
    expect(toast).not.toHaveBeenCalled();
    expect(screen.queryByText(/Last backup created/)).toBeNull();
    toast.mockRestore();
  });

  it("looks for updates when Nook starts, and not when the page is opened", async () => {
    const check = vi.spyOn(store, "checkForUpdates").mockResolvedValue(null);
    render(SettingsAbout, { props: { appVersion: "1.0.0" } });
    await Promise.resolve();
    expect(check).not.toHaveBeenCalled();
    expect(store.checkUpdatesOnStartup).toBe(true);
    (store as unknown as { startupCompleted: boolean }).startupCompleted = false;
    await store.bootstrap();
    await store.bootstrap();
    expect(check.mock.calls).toEqual([[true]]);
    check.mockRestore();
  });

  it("SettingsOps restores a backup only after confirmation and asks for a restart", async () => {
    vi.mocked(pickImportFile).mockResolvedValue("/tmp/backup.zip");
    vi.mocked(restoreSettingsArchive).mockResolvedValue({
      files_count: 3,
      previous_path: "/tmp/before-restore.zip",
      waiting: [],
    });
    const draft: SettingsDto = { ...DEFAULT_SETTINGS };
    render(SettingsOps, { props: { section: "backup", draft, oncommit: vi.fn() } });
    const button = screen.getByRole("button", { name: "Restore…" });

    await fireEvent.click(button);
    await vi.waitFor(() => expect(dialogs.current).not.toBeNull());
    dialogs.cancel();
    await vi.waitFor(() => expect(button.hasAttribute("disabled")).toBe(false));
    expect(restoreSettingsArchive).not.toHaveBeenCalled();
    expect(store.restartNotice).toBeNull();

    await fireEvent.click(button);
    await vi.waitFor(() => expect(dialogs.current).not.toBeNull());
    dialogs.accept();
    await vi.waitFor(() => expect(store.restartNotice).toContain("/tmp/before-restore.zip"));
    expect(restoreSettingsArchive).toHaveBeenCalledTimes(1);
    store.restartNotice = null;
  });

  it("SettingsOps shows the commands of a backup and restores it only when they are allowed", async () => {
    vi.mocked(pickImportFile).mockResolvedValue("/tmp/backup.zip");
    const waiting = [{ name: "web", commands: [{ when: "before_connect" as const, command: "touch marker" }] }];
    vi.mocked(restoreSettingsArchive).mockReset();
    vi.mocked(restoreSettingsArchive).mockResolvedValueOnce({ files_count: 0, previous_path: null, waiting });
    render(SettingsOps, { props: { section: "backup", draft: { ...DEFAULT_SETTINGS }, oncommit: vi.fn() } });
    const button = screen.getByRole("button", { name: "Restore…" });
    await fireEvent.click(button);
    await vi.waitFor(() => expect(dialogs.current).not.toBeNull());
    dialogs.accept();
    await vi.waitFor(() => expect(dialogs.current?.kind === "confirm" && dialogs.current.options.detail).toContain("touch marker"));
    dialogs.cancel();
    await vi.waitFor(() => expect(button.hasAttribute("disabled")).toBe(false));
    expect(restoreSettingsArchive).toHaveBeenCalledTimes(1);
    expect(store.restartNotice).toBeNull();
  });

  it("ConnAdvancedSection edits theme overrides and adds/removes Highlight Rules", async () => {
    const draft: ConnectionDetailDto = createEmptyConnectionDetail("ssh", 22);
    render(ConnAdvancedSection, { props: { draft } });

    await fireEvent.click(screen.getByText("Terminal Theme"));
    expect(screen.getByPlaceholderText("#111113")).toBeTruthy();

    await fireEvent.click(screen.getByText("Highlight Rules"));
    await fireEvent.input(screen.getByPlaceholderText("Name"), {
      target: { value: "Critical" },
    });
    await fireEvent.input(screen.getByPlaceholderText("Regex pattern"), {
      target: { value: "CRIT|PANIC" },
    });
    await fireEvent.click(screen.getByRole("button", { name: /^Add$/ }));
    expect(screen.getByText("Critical: CRIT|PANIC")).toBeTruthy();
  });

  it("TreeNode handles HTML5 Drag & Drop across groups and before sibling connections", async () => {
    const c1 = makeConn("c-1", "web-01", "g-1");
    const c2 = makeConn("c-2", "web-02", "g-1");
    const node: GroupTreeNode = {
      group: {
        id: "g-1",
        name: "Production",
        parent_id: null,
        expanded: true,
        sort_order: 0,
        icon: null,
        description: null,
        is_dynamic: false,
        is_proxmox: false,
        dynamic_last_error: null,
      },
      children: [],
      connections: [c1, c2],
    };

    render(TreeNode, { props: { node, depth: 0, activeIds: new Set<string>() } });

    const row1 = screen.getByText("web-01").closest("button")!;
    const row2 = screen.getByText("web-02").closest("button")!;

    await fireEvent.dragStart(row2);
    expect(store.draggingConnectionId).toBe("c-2");

    await fireEvent.drop(row1);
    await vi.waitFor(() => {
      expect(mocked.moveConnections).toHaveBeenCalledWith(["c-2"], "g-1", "c-1");
    });
  });

  it("TreeNode indents nested groups & connections consistently and distinguishes VM, container, node, and SSH icons", async () => {
    const plainSsh = makeConn("c-ssh", "Proxmox 1 - Siena", "g-pve-manual");
    const lxc = {
      ...makeConn("c-lxc", "aperisolve (123)", "g-node1"),
      icon: "package-x-generic-symbolic",
      tags: ["proxmox", "container"],
    };
    const vm = {
      ...makeConn("c-vm", "homeassistant (100)", "g-node1"),
      icon: "computer-symbolic",
      tags: ["proxmox", "vm", "ssh"],
    };
    const pveNode = {
      ...makeConn("c-node", "proxmox1-shell", "g-node1"),
      icon: "network-server-symbolic",
      tags: ["proxmox", "node"],
    };
    const rdpHost = {
      ...makeConn("c-rdp", "win-box", "g-pve-manual"),
      protocol: "rdp",
    };

    store.expandedGroups = {
      "g-casa": true,
      "g-pve-manual": true,
      "g-pve-dyn": true,
      "g-node1": true,
    };

    const makeGroup = (
      id: string,
      name: string,
      parent_id: string | null,
      extra?: Partial<GroupTreeNode["group"]>,
    ): GroupTreeNode["group"] => ({
      id,
      name,
      parent_id,
      expanded: true,
      sort_order: 0,
      icon: null,
      description: null,
      is_dynamic: false,
      is_proxmox: false,
      dynamic_last_error: null,
      ...extra,
    });

    const tree: GroupTreeNode = {
      group: makeGroup("g-casa", "Casa", null),
      connections: [],
      children: [
        {
          group: makeGroup("g-pve-manual", "Proxmox", "g-casa"),
          children: [],
          connections: [plainSsh, rdpHost],
        },
        {
          group: makeGroup("g-pve-dyn", "Proxmox Casa", "g-casa", {
            is_dynamic: true,
            is_proxmox: true,
          }),
          connections: [],
          children: [
            {
              group: makeGroup("g-node1", "proxmox1", "g-pve-dyn", {
                icon: "network-server-symbolic",
              }),
              children: [],
              connections: [lxc, vm, pveNode],
            },
          ],
        },
      ],
    };

    render(TreeNode, { props: { node: tree, depth: 0, activeIds: new Set<string>(["c-node"]) } });

    const padLeft = (el: HTMLElement): number => Number.parseInt(el.style.paddingLeft, 10);

    const casaHeader = screen.getByText("Casa").closest(".group-header-row") as HTMLElement;
    const proxmoxHeader = screen.getByText("Proxmox").closest(".group-header-row") as HTMLElement;
    const node1Header = screen.getByText("proxmox1").closest(".group-header-row") as HTMLElement;
    const sshRow = screen.getByText("Proxmox 1 - Siena").closest("button") as HTMLElement;
    const lxcRow = screen.getByText("aperisolve (123)").closest("button") as HTMLElement;
    const vmRow = screen.getByText("homeassistant (100)").closest("button") as HTMLElement;
    const nodeRow = screen.getByText("proxmox1-shell").closest("button") as HTMLElement;
    const rdpRow = screen.getByText("win-box").closest("button") as HTMLElement;

    // Group icon starts at paddingLeft + 20px; child connections must sit strictly further right than parent icon
    expect(padLeft(proxmoxHeader)).toBeGreaterThan(padLeft(casaHeader));
    expect(padLeft(sshRow)).toBe(padLeft(proxmoxHeader) + 20 + 16);
    expect(padLeft(node1Header)).toBeGreaterThan(padLeft(proxmoxHeader));
    expect(padLeft(lxcRow)).toBe(padLeft(node1Header) + 20 + 16);

    // Distinct icons for VM, LXC container, Proxmox node, standard SSH, and RDP
    expect(vmRow.querySelector("[data-icon-kind]")?.getAttribute("data-icon-kind")).toBe("vm");
    expect(lxcRow.querySelector("[data-icon-kind]")?.getAttribute("data-icon-kind")).toBe("container");
    expect(nodeRow.querySelector("[data-icon-kind]")?.getAttribute("data-icon-kind")).toBe("server");
    expect(sshRow.querySelector("[data-icon-kind]")?.getAttribute("data-icon-kind")).toBe("terminal");
    expect(rdpRow.querySelector("[data-icon-kind]")?.getAttribute("data-icon-kind")).toBe("desktop");

    // Regular active connection must NOT display the shared-session keyboard icon
    expect(nodeRow.querySelector(".live-dot")).not.toBeNull();
    expect(nodeRow.querySelector("[data-shared-indicator]")).toBeNull();

    // Sharing the active session turns the trailing shared indicator ON
    store.tabs = [
      ...store.tabs,
      {
        id: "tab-shared-node",
        kind: "terminal",
        title: "proxmox1-shell",
        connectionId: "c-node",
        sessionId: "sess-node",
        protocol: "ssh",
        status: "connected",
        shareMode: "read_only",
      },
    ];
    await vi.waitFor(() => {
      expect(nodeRow.querySelector("[data-shared-indicator]")).not.toBeNull();
    });
  });

  it("TerminalView waits for the first answer, and lets a refused password be typed again", async () => {
    const tab: AppTab = {
      id: "pty-login", kind: "terminal", title: "web-01", connectionId: "c-login", sessionId: "sess-login", protocol: "ssh", status: "connecting",
    };
    const conn = { id: "c-login", name: "web-01", host: "web.lan", port: 22, protocol: "ssh", tags: [], password_source: "vault", is_dynamic: false };
    store.connections = [conn as never];
    store.tabs = [tab];
    const view = render(TerminalView, { props: { tab, visible: true, focused: true } });
    await vi.waitFor(() => expect(mocked.getPtyDataCb()).not.toBeNull());
    await vi.waitFor(() => expect(mocked.getPtyExitCb()).not.toBeNull());
    expect(screen.getByRole("status").textContent).toContain("Connecting to web-01…");

    const said = "Permission denied, please try again.\r\nada@web.lan: Permission denied (password).\r\n";
    mocked.getPtyDataCb()?.({ session_id: "sess-login", data_b64: btoa(said), seq: 0 });
    await vi.waitFor(() => expect(screen.queryByText("Connecting to web-01…")).toBeNull());
    mocked.getPtyExitCb()?.({ session_id: "sess-login", exit_code: 255 });
    await view.rerender({ tab: { ...tab, status: "exited" } });
    expect(screen.getByText("The server refused the password")).toBeTruthy();

    const retry = vi.spyOn(store, "retryWithPassword").mockResolvedValue(true);
    await fireEvent.input(screen.getByLabelText("New password"), { target: { value: "rc-test-pass-1" } });
    await fireEvent.click(screen.getByRole("button", { name: "Save and Retry" }));
    expect(retry).toHaveBeenCalledWith("pty-login", expect.objectContaining({ id: "c-login" }), "rc-test-pass-1");
    retry.mockRestore();
    store.connections = [];
    store.tabs = [];
  });

  it("TerminalView says when a program is not taking its input", async () => {
    const tab: AppTab = {
      id: "pty-busy",
      kind: "terminal",
      title: "edge-01",
      sessionId: "sess-busy",
      protocol: "ssh",
      status: "connected",
    };
    render(TerminalView, { props: { tab, visible: true, focused: true } });
    await vi.waitFor(() => expect(mocked.getPtyDataCb()).not.toBeNull());
    mocked.writePty.mockRejectedValueOnce("Input not sent");
    mocked.type("x");
    await vi.waitFor(() => expect(store.toast?.message).toBe("Input not sent"));
    expect(mocked.writePty).toHaveBeenLastCalledWith("sess-busy", "x");
  });

  it("TerminalView marks a confirmed paste, and broadcasts only what the user types", async () => {
    const tab: AppTab = {
      id: "pty-paste", kind: "terminal", title: "edge-01", sessionId: "sess-paste", protocol: "ssh", status: "connected", broadcast: true,
    };
    store.tabs = [...store.tabs, tab, { ...tab, id: "pty-peer", sessionId: "sess-peer" }];
    const { container } = render(TerminalView, { props: { tab, visible: true, focused: true } });
    await vi.waitFor(() => expect(mocked.getPtyDataCb()).not.toBeNull());
    mocked.writePty.mockClear();

    const paste = new Event("paste", { bubbles: true, cancelable: true });
    Object.assign(paste, { clipboardData: { getData: () => "a\nb" } });
    container.querySelector(".terminal-host")!.dispatchEvent(paste);
    await fireEvent.click(await screen.findByRole("button", { name: "Paste" }));
    expect(mocked.writePty.mock.calls).toEqual([
      ["sess-paste", "\x1b[200~a\rb\x1b[201~"],
      ["sess-peer", "a\rb"],
    ]);

    mocked.writePty.mockClear();
    mocked.type("\x1b[?1;2c");
    mocked.type("x");
    expect(mocked.writePty.mock.calls).toEqual([
      ["sess-paste", "\x1b[?1;2c"],
      ["sess-paste", "x"],
      ["sess-peer", "x"],
    ]);
  });

  it("TerminalView streams pty:data into xterm, marks pty:exit, and renders live SSH Monitoring metrics", async () => {
    const termTab: AppTab = {
      id: "pty-sess-1",
      kind: "terminal",
      title: "edge-01",
      connectionId: "conn-1",
      sessionId: "sess-1",
      protocol: "ssh",
      status: "connected",
    };
    store.tabs = [...store.tabs, termTab];
    render(TerminalView, { props: { tab: termTab, visible: true, focused: true } });

    await vi.waitFor(() => {
      expect(mocked.getPtyDataCb()).not.toBeNull();
    });

    // Stream base64 "hello" (`aGVsbG8=`) into PTY listener -> decoded bytes written to xterm
    mocked.getPtyDataCb()?.({ session_id: "sess-1", data_b64: "aGVsbG8=", seq: 0 });
    await vi.waitFor(() => expect(mocked.xtermWrites).toHaveLength(1));
    expect(new TextDecoder().decode(mocked.xtermWrites[0])).toBe("hello");

    // Push live Metrics + SystemInfo events once the monitor runs, by itself or by its button
    const monitor = screen.getByRole("button", { name: /Monitor/i });
    if (!monitor.classList.contains("active")) await fireEvent.click(monitor);
    await vi.waitFor(() => {
      expect(mocked.getMonitorCb()).not.toBeNull();
    });
    mocked.getMonitorCb()?.({
      type: "update",
      cpu_percent: 42.5,
      mem_used_kib: 2 * 1024 * 1024,
      mem_total_kib: 8 * 1024 * 1024,
      mem_percent: 25.0,
      disk_used_kib: 20 * 1024 * 1024,
      disk_total_kib: 100 * 1024 * 1024,
      disk_percent: 20.0,
      disk_mount: "/",
      net_rx_bps: 10240,
      net_tx_bps: 2048,
      load_1: 0.45,
      load_5: 0.3,
      load_15: 0.2, has_load: true,
      os_type: "Linux",
    });

    expect(await screen.findByText(/43%|42\.5%/)).toBeTruthy();

    // Emit pty:exit -> tab status transitions to "exited"
    mocked.getPtyExitCb()?.({ session_id: "sess-1", exit_code: 0 });
    expect(store.tabs.find((t) => t.id === "pty-sess-1")?.status).toBe("exited");
  });
});
