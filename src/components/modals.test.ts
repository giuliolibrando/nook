import { cleanup, fireEvent, render, screen } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { ConnectionDto } from "../lib/types";

vi.mock("../lib/api", async (importOriginal) => {
  const actual = await importOriginal<typeof import("../lib/api")>();
  return {
    ...actual,
    closeDesktopSession: vi.fn().mockResolvedValue(undefined),
    closePty: vi.fn().mockResolvedValue(undefined),
    stopMonitoring: vi.fn().mockResolvedValue(undefined),
    getSettings: vi.fn().mockResolvedValue({ ...actual.DEFAULT_SETTINGS }),
    clearHistory: vi.fn().mockResolvedValue(undefined),
    saveSnippet: vi.fn().mockImplementation(async (input) => [
      {
        id: "snip-new",
        name: input.name,
        description: input.description,
        command: input.command,
        category: input.category,
        tags: input.tags,
        confirm_before_run: input.confirm_before_run,
      },
    ]),
    getConnectionDetail: vi.fn().mockRejectedValue(new Error("file is damaged")),
    saveConnectionDetail: vi.fn().mockResolvedValue({
      connection_id: "c-created",
      inventory: {
        config_dir: "/tmp",
        platform: "macos",
        groups: [],
        connections: [],
        warnings: [],
      },
    }),
    testHostPort: vi.fn().mockResolvedValue({
      online: true,
      latency_ms: 4,
      host: "10.0.0.5",
      port: 22,
      message: "10.0.0.5:22 is online (4 ms)",
    }),
    checkConnectionSecret: vi.fn().mockResolvedValue({
      has_password: false,
      username: null,
      domain: null,
      password_source: "prompt",
      backend_id: "macos_keychain",
      backend_label: "System Keyring",
      needs_unlock: false,
    }),
    revealConnectionSecret: vi.fn().mockResolvedValue({
      needs_unlock: false,
      found: false,
      password: null,
      backend_id: "macos_keychain",
      backend_label: "System Keyring",
    }),
    storeConnectionSecret: vi.fn().mockResolvedValue("System Keyring"),
    deleteConnectionSecret: vi.fn().mockResolvedValue(null),
    getInventory: vi.fn().mockResolvedValue({
      config_dir: "/tmp",
      platform: "macos",
      groups: [],
      connections: [],
      warnings: [],
    }),
    getSshAgentInfo: vi.fn().mockResolvedValue({
      running: false,
      socket_path: null,
      loaded_keys: [],
      available_keys: [],
      error: null,
    }),
    renameConnection: vi.fn().mockResolvedValue({
      config_dir: "/tmp",
      platform: "macos",
      groups: [],
      connections: [],
      warnings: [],
    }),
    setGroupExpanded: vi.fn().mockResolvedValue(undefined),
  };
});

import ActivitiesPanel from "./ActivitiesPanel.svelte";
import CommandPalette from "./CommandPalette.svelte";
import ConnectionActionModal from "./ConnectionActionModal.svelte";
import ConnectionModal from "./ConnectionModal.svelte";
import SnippetsPanel from "./SnippetsPanel.svelte";
import TabActionModal from "./TabActionModal.svelte";
import WelcomeView from "./WelcomeView.svelte";
import { createEmptyConnectionDetail } from "../lib/api";
import { store } from "../lib/stores.svelte";

function makeConn(id: string, name: string, host: string): ConnectionDto {
  return {
    id,
    name,
    host,
    port: 22,
    username: "ops",
    domain: null,
    protocol: "ssh",
    group_id: null,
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

function resetStore(): void {
  store.platform = "macos";
  store.groups = [];
  store.connections = [];
  store.snippets = [];
  store.history = [];
  store.settingsOpen = false;
  store.quickConnectOpen = false;
  store.importModalOpen = false;
  store.commandPaletteOpen = false;
  store.newConnectionPickerOpen = false;
  store.connectionModalOpen = false;
  store.editingConnection = null;
  store.newConnectionInitialProtocol = null;
  store.connectionActionModal = null;
  store.tabActionModal = null;
  store.tabs = [{ id: "welcome", kind: "welcome", title: "Welcome", status: "connected" }];
  store.activeTabId = "welcome";
  store.closeSplit();
}

beforeEach(() => {
  resetStore();
});

afterEach(() => {
  cleanup();
});

describe("Svelte 5 Remaining Modals & Panels UI Tests", () => {
  it("ConnectionModal navigates all 6 sections, runs Test Connection, and saves new connection", async () => {
    store.newConnectionInitialProtocol = { id: "ssh", port: 22 };
    store.connectionModalOpen = true;
    render(ConnectionModal);

    // Verify all 6 sidebar section buttons exist
    expect(screen.getByRole("button", { name: /Basic/ })).toBeTruthy();
    expect(screen.getByRole("button", { name: /Protocol/ })).toBeTruthy();
    expect(screen.getByRole("button", { name: /Variables & Data/ })).toBeTruthy();
    expect(screen.getByRole("button", { name: /Logging/ })).toBeTruthy();
    expect(screen.getByRole("button", { name: /Automation/ })).toBeTruthy();
    expect(screen.getByRole("button", { name: /Advanced/ })).toBeTruthy();

    // Fill Basic fields
    const nameInput = screen.getByPlaceholderText("Connection name") as HTMLInputElement;
    const hostInput = screen.getByPlaceholderText("hostname or IP") as HTMLInputElement;
    await fireEvent.input(nameInput, { target: { value: "Edge-01" } });
    await fireEvent.input(hostInput, { target: { value: "10.0.0.5" } });

    // Switch through Automation & Advanced sections
    await fireEvent.click(screen.getByRole("button", { name: /Automation/ }));
    expect(screen.getByText("Connection Hooks")).toBeTruthy();

    await fireEvent.click(screen.getByRole("button", { name: /Advanced/ }));
    expect(screen.getByText("Highlight Rules")).toBeTruthy();

    // Run Test Connection
    await fireEvent.click(screen.getByRole("button", { name: /Test Connection/ }));
    // The login was not tried, and any change makes the answer an old one.
    expect(await screen.findByText("The port answers")).toBeTruthy();
    expect(screen.getByRole("status").textContent).toContain("User name and password have not been tried.");
    await fireEvent.click(screen.getByRole("button", { name: /Basic/ }));
    await fireEvent.input(screen.getByPlaceholderText("hostname or IP"), { target: { value: "10.0.0.6" } });
    expect(screen.queryByText("The port answers")).toBeNull();

    // Submit Save
    await fireEvent.click(screen.getByRole("button", { name: /^Save$/ }));
    await vi.waitFor(() => {
      expect(store.connectionModalOpen).toBe(false);
    });
  });

  it.each([
    ["aws_ssm", "Instance"],
    ["azure_bastion", "Resource ID"],
    ["gcp_iap", "Instance"],
  ])("ConnectionModal names the missing field of %s as its label does", (id, label) => {
    store.newConnectionInitialProtocol = { id, port: 0 };
    store.connectionModalOpen = true;
    render(ConnectionModal);
    expect(screen.getByText(`Still needed: ${label}`)).toBeTruthy();
    expect(screen.getByLabelText(label)).toBeTruthy();
  });

  it("ConnectionModal takes the host as name and keeps a password as soon as it is typed", async () => {
    store.newConnectionInitialProtocol = { id: "ssh", port: 22 };
    store.connectionModalOpen = true;
    const save = vi.spyOn(store, "persistConnectionDetail").mockResolvedValue(true);
    render(ConnectionModal);
    const button = screen.getByRole<HTMLButtonElement>("button", { name: /^Save$/ });
    expect(button.disabled).toBe(true);
    expect(screen.getByText("Still needed: Host")).toBeTruthy();
    await fireEvent.input(screen.getByPlaceholderText("hostname or IP"), { target: { value: "web.lan" } });
    expect(button.disabled).toBe(false);
    await fireEvent.input(screen.getByLabelText("Password"), { target: { value: "rc-test-pass-1" } });
    const field = screen.getByLabelText<HTMLInputElement>("Vault Password");
    expect(field.value).toBe("rc-test-pass-1");
    await fireEvent.click(button);
    await vi.waitFor(() => expect(save).toHaveBeenCalledOnce());
    expect(save.mock.calls[0][0]).toMatchObject({ name: "web.lan", password_source: "vault" });
    expect(save.mock.calls[0][1]).toBe("rc-test-pass-1");
    save.mockRestore();
  });

  it("ConnectionModal closes instead of offering an empty form when a connection cannot be loaded", async () => {
    store.editingConnection = makeConn("c-1", "Web-01", "192.0.2.1");
    store.connectionModalOpen = true;
    render(ConnectionModal);
    await vi.waitFor(() => expect(store.connectionModalOpen).toBe(false));
    expect(store.toast?.message).toContain("file is damaged");
  });

  it("CommandPalette filters connections & actions and triggers Open Settings without adding a tab", async () => {
    store.connections = [makeConn("c-1", "bastion-eu", "10.1.1.1")];
    store.commandPaletteOpen = true;
    Element.prototype.scrollIntoView = vi.fn();
    render(CommandPalette);

    const search = screen.getByPlaceholderText(/Type a host, snippet, or command/i);
    await fireEvent.input(search, { target: { value: "bastion" } });
    expect(screen.getByText("bastion-eu")).toBeTruthy();

    await fireEvent.input(search, { target: { value: "Open Settings" } });
    await fireEvent.click(screen.getByText("Open Settings"));

    expect(store.commandPaletteOpen).toBe(false);
    expect(store.settingsOpen).toBe(true);
    expect(store.tabs.some((t) => t.kind === "settings")).toBe(false);
  });

  it("CommandPalette puts the best match first and keeps the chosen row in view", async () => {
    const scroll = vi.fn();
    Element.prototype.scrollIntoView = scroll;
    store.connections = [
      ...Array.from({ length: 40 }, (_, n) => makeConn(`c-${n}`, `old-db-${n}`, "10.0.0.1")),
      makeConn("c-best", "db", "10.0.0.2"),
    ];
    store.commandPaletteOpen = true;
    render(CommandPalette);
    const search = screen.getByRole("combobox");
    await fireEvent.input(search, { target: { value: "db" } });
    expect(screen.getAllByRole("option")[0].textContent).toContain("10.0.0.2");
    await fireEvent.keyDown(search, { key: "ArrowDown" });
    expect(screen.getAllByRole("option")[1].getAttribute("aria-selected")).toBe("true");
    expect(scroll).toHaveBeenLastCalledWith({ block: "nearest" });
    await fireEvent.input(search, { target: { value: "> settings" } });
    expect(screen.getAllByRole("option")).toHaveLength(1);
    store.commandPaletteOpen = false;
  });

  it("SnippetsPanel creates a snippet via form and filters the snippet list live", async () => {
    render(SnippetsPanel);

    expect(screen.getByText("Snippets & Scripts")).toBeTruthy();
    await fireEvent.click(screen.getByRole("button", { name: /Snippet/ }));

    await fireEvent.input(screen.getByPlaceholderText("Snippet name"), {
      target: { value: "Docker PS" },
    });
    await fireEvent.input(screen.getByPlaceholderText(/Command to send/), {
      target: { value: "docker ps -a" },
    });
    await fireEvent.click(screen.getByRole("button", { name: "Save" }));

    expect(await screen.findByText("Docker PS")).toBeTruthy();

    const filterInput = screen.getByPlaceholderText("Filter snippets...");
    await fireEvent.input(filterInput, { target: { value: "nonexistent" } });
    expect(screen.getByText("No matching snippets.")).toBeTruthy();
  });

  it("ActivitiesPanel shows live sessions & history, switches active tab, and clears history", async () => {
    store.tabs = [
      ...store.tabs,
      {
        id: "pty-1",
        kind: "terminal",
        title: "prod-api",
        sessionId: "s-1",
        protocol: "ssh",
        commandPreview: "ssh ops@10.0.0.9",
        status: "connected",
      },
    ];
    store.history = [
      {
        id: "h-1",
        connection_id: "c-9",
        connection_name: "db-primary",
        host: "10.0.0.20",
        port: 22,
        protocol: "ssh",
        username: "root",
        started_at: new Date().toISOString(),
        successful: true,
        is_quick_connect: false,
        ended_at: null,
        exit_code: null,
        error_message: null,
      },
    ];

    render(ActivitiesPanel);

    expect(screen.getByText("Active Sessions (1)")).toBeTruthy();
    expect(screen.getByText("Recent History (1)")).toBeTruthy();
    expect(screen.getByText("prod-api")).toBeTruthy();
    expect(screen.getByText("db-primary")).toBeTruthy();

    await fireEvent.click(screen.getByText("prod-api"));
    expect(store.activeTabId).toBe("pty-1");

    // Its connection is gone: the same computer is reached without it.
    const quick = vi.spyOn(store, "openQuickConnect").mockResolvedValue(true);
    await store.openFromHistory(store.history[0]);
    expect(quick).toHaveBeenCalledWith("root@10.0.0.20", "ssh");
    // What was deleted with it is needed here.
    const toast = vi.spyOn(store, "showToast").mockImplementation(() => {});
    await store.openFromHistory({ ...store.history[0], protocol: "kubernetes" });
    expect(toast).toHaveBeenCalledWith('"db-primary" no longer exists', "error");
    expect(quick).toHaveBeenCalledTimes(1);
    quick.mockRestore();
    toast.mockRestore();

    await fireEvent.click(screen.getByRole("button", { name: "Clear" }));
    await vi.waitFor(() => {
      expect(store.history).toHaveLength(0);
    });
  });

  it("WelcomeView renders Nook branding, Recent Connections, Favorites, and opens Quick Connect & Import modals", async () => {
    store.platform = "linux";
    render(WelcomeView);

    expect(screen.getByText("Nook")).toBeTruthy();
    expect(screen.getByText("Recent Connections")).toBeTruthy();
    expect(screen.getByText("Favorites")).toBeTruthy();

    await fireEvent.click(screen.getByRole("button", { name: /New Connection/ }));
    expect(store.newConnectionPickerOpen).toBe(true);

    await fireEvent.click(screen.getByRole("button", { name: /Quick Connect/ }));
    expect(store.quickConnectOpen).toBe(true);

    await fireEvent.click(screen.getByRole("button", { name: /Import/ }));
    expect(store.importModalOpen).toBe(true);
  });

  it("ConnectionActionModal (Rename) and TabActionModal (Rename Tab) update state cleanly", async () => {
    const conn = makeConn("c-1", "old-server", "10.0.0.1");
    store.connectionActionModal = { kind: "rename", connection: conn };
    render(ConnectionActionModal);

    const renameInput = screen.getByDisplayValue("old-server") as HTMLInputElement;
    await fireEvent.input(renameInput, { target: { value: "new-server" } });
    await fireEvent.click(screen.getByRole("button", { name: /^Rename$/ }));
    await vi.waitFor(() => {
      expect(store.connectionActionModal).toBeNull();
    });

    cleanup();
    const tab = {
      id: "t-rename",
      kind: "terminal" as const,
      title: "server-old",
      sessionId: "s-1",
      status: "connected" as const,
    };
    store.tabs = [...store.tabs, tab];
    store.tabActionModal = { kind: "rename_tab", tab };
    render(TabActionModal);

    const tabInput = screen.getByDisplayValue("server-old") as HTMLInputElement;
    await fireEvent.input(tabInput, { target: { value: "server-prod" } });
    await fireEvent.click(screen.getByRole("button", { name: /^Rename$/ }));

    expect(store.tabs.find((t) => t.id === "t-rename")?.title).toBe("server-prod");
    expect(store.tabActionModal).toBeNull();
  });

  it("ConnectionModal lists macOS Keychain and all configured vault backends directly in Password Source", async () => {
    store.platform = "macos";
    store.vaultStatus = {
      preferred_backend: "macos_keychain",
      preferred_backend_label: "macOS Keychain",
      enable_fallback: true,
      kdbx_enabled: true,
      kdbx_path: "/tmp/vault.kdbx",
      kdbx_unlocked: false,
      bitwarden_unlocked: false,
      bitwarden_server_url: null,
      onepassword_unlocked: false,
      passbolt_unlocked: false,
      portable_unlocked: false,
      pass_store_dir: null,
      available_backends: ["macOS Keychain", "Bitwarden", "KeePass KDBX"],
      detected_managers: [],
      backend_profiles: [
        {
          id: "11111111-1111-1111-1111-111111111111",
          name: "Vaultwarden Casa",
          backend_type: "bitwarden",
          backend_label: "Bitwarden",
        },
      ],
    };
    store.newConnectionInitialProtocol = { id: "ssh", port: 22 };
    store.connectionModalOpen = true;
    render(ConnectionModal);

    // Directly open Password Source while on Prompt — all backends must be visible immediately
    const pwSourceSelect = screen.getByLabelText("Password Source") as HTMLSelectElement;
    const optionTexts = Array.from(pwSourceSelect.options).map((o) => o.textContent?.trim());
    expect(optionTexts).toContain("Prompt");
    expect(optionTexts).toContain("Vault (macOS Keychain)");
    expect(optionTexts).toContain("Vault (Bitwarden · Vaultwarden Casa)");
    expect(optionTexts).toContain("Vault (KeePass KDBX)");
    expect(optionTexts).toContain("Inherit (from group)");
    expect(optionTexts).toContain("None (SSH key / agent)");

    // Select Bitwarden profile directly and verify Vault Password row updates
    await fireEvent.change(pwSourceSelect, {
      target: { value: "vault:11111111-1111-1111-1111-111111111111" },
    });
    expect(screen.getByText(/Will be stored securely in Bitwarden · Vaultwarden Casa/)).toBeTruthy();

    // Switch directly to macOS Keychain and verify subtitle updates
    await fireEvent.change(pwSourceSelect, { target: { value: "vault:__system_keyring__" } });
    expect(screen.getByText(/Will be stored securely in macOS Keychain/)).toBeTruthy();
  });

  /** Opens the form of a saved connection whose password is in the vault. */
  async function editWithStoredPassword() {
    const api = await import("../lib/api");
    vi.clearAllMocks();
    vi.mocked(api.checkConnectionSecret).mockResolvedValueOnce({
      has_password: true,
      username: null,
      domain: null,
      password_source: "vault",
      backend_id: "macos_keychain",
      backend_label: "System Keyring",
      needs_unlock: false,
    } as Awaited<ReturnType<typeof api.checkConnectionSecret>>);
    vi.mocked(api.getConnectionDetail).mockResolvedValueOnce({
      ...createEmptyConnectionDetail("ssh", 22),
      id: "c-1",
      name: "web",
      host: "192.0.2.1",
      password_source: "vault",
    });
    store.editingConnection = makeConn("c-1", "web", "192.0.2.1");
    store.connectionModalOpen = true;
    render(ConnectionModal);
    await screen.findByText(/Stored securely in/);
    const save = async () => {
      await fireEvent.submit(document.querySelector("form")!);
      await vi.waitFor(() => expect(store.connectionModalOpen).toBe(false));
    };
    return { api, save };
  }

  it("ConnectionModal keeps the chosen password source after a password was typed", async () => {
    const { api, save } = await editWithStoredPassword();
    await fireEvent.input(screen.getByPlaceholderText("••••••••••••"), {
      target: { value: "typed" },
    });
    await fireEvent.change(screen.getByLabelText("Password Source"), {
      target: { value: "prompt" },
    });
    await save();
    expect(vi.mocked(api.saveConnectionDetail).mock.calls[0][0].password_source).toBe("prompt");
    expect(api.storeConnectionSecret).not.toHaveBeenCalled();
    expect(api.deleteConnectionSecret).not.toHaveBeenCalled();
  });

  it("ConnectionModal removes a cleared password on save, not before", async () => {
    const { api, save } = await editWithStoredPassword();
    const clear = () => fireEvent.click(screen.getByRole("button", { name: "Clear" }));
    // The first Clear drops what was typed only.
    await fireEvent.input(screen.getByPlaceholderText("••••••••••••"), {
      target: { value: "typed" },
    });
    await clear();
    expect(screen.getByText(/Stored securely in/)).toBeTruthy();
    await clear();
    expect(screen.getByText(/Will be removed from/)).toBeTruthy();
    expect(api.deleteConnectionSecret).not.toHaveBeenCalled();
    await save();
    // The id the (mocked) save returned.
    await vi.waitFor(() => expect(api.deleteConnectionSecret).toHaveBeenCalledWith("c-created"));
    expect(api.storeConnectionSecret).not.toHaveBeenCalled();
  });
});
