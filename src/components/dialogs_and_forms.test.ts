import { cleanup, fireEvent, render, screen } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { ConnectionDto, CustomLayoutNode, WorkspaceDto } from "../lib/types";

vi.mock("../lib/api", async (importOriginal) => {
  const actual = await importOriginal<typeof import("../lib/api")>();
  return {
    ...actual,
    saveSnippet: vi.fn().mockResolvedValue([]),
    getConnectionDetail: vi.fn(),
    getVaultStatus: vi.fn().mockRejectedValue(new Error("not available")),
    checkConnectionSecret: vi.fn().mockRejectedValue(new Error("not available")),
    checkQuickConnectHostKey: vi.fn(),
    saveConnectionDetail: vi.fn(),
  };
});

import { tick } from "svelte";
import * as api from "../lib/api";
import { store } from "../lib/stores.svelte";
import ConnectionModal from "./ConnectionModal.svelte";
import QuickConnectModal from "./QuickConnectModal.svelte";
import SnippetsPanel from "./SnippetsPanel.svelte";
import WorkspaceModal from "./WorkspaceModal.svelte";

const mockedApi = vi.mocked(api);

function makeConn(id: string): ConnectionDto {
  return {
    id,
    name: id,
    host: `${id}.example.com`,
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
}

beforeEach(() => {
  vi.clearAllMocks();
  store.platform = "linux";
  store.toast = null;
  store.connections = ["web", "db", "cache"].map(makeConn);
  store.tabs = [{ id: "welcome", kind: "welcome", title: "Welcome", status: "connected" }];
  store.activeTabId = "welcome";
  store.closeSplit();
});

afterEach(() => {
  store.closeWorkspaceModal();
  cleanup();
});

const layout: CustomLayoutNode = {
  type: "split",
  id: "s1",
  direction: "vertical",
  ratio: 30,
  first: { type: "pane", id: "a" },
  second: { type: "pane", id: "b" },
};

function customWorkspace(connectionIds: string[]): WorkspaceDto {
  store.workspaces = [
    { id: "ws", name: "Lab", layout: "custom", customLayout: layout, connectionIds, favorite: false },
  ];
  return store.workspaces[0];
}

describe("Workspaces", () => {
  it("edits and clones a workspace with a custom layout", async () => {
    const ws = customWorkspace(["web", "db"]);
    expect(store.cloneWorkspace(ws)?.customLayout).toEqual(layout);

    render(WorkspaceModal);
    store.openEditWorkspaceModal(ws);
    await fireEvent.click(await screen.findByRole("button", { name: "Next: Configure Hosts" }));
    await fireEvent.click(screen.getByRole("button", { name: "Save Workspace" }));
    expect(store.workspaces[0]).toMatchObject({ customLayout: layout, connectionIds: ["web", "db"] });
  });

  it("puts a new host in the place of a deleted one", async () => {
    const ws = customWorkspace(["deleted", "db"]);
    render(WorkspaceModal);
    store.openEditWorkspaceModal(ws);
    await fireEvent.click(await screen.findByRole("button", { name: "Next: Configure Hosts" }));
    expect(screen.getByRole("alert").textContent).toContain("no longer exists");

    await fireEvent.click(screen.getByRole("button", { name: /cache/ }));
    expect(screen.queryByRole("alert")).toBeNull();
    await fireEvent.click(screen.getByRole("button", { name: "Save Workspace" }));
    expect(store.workspaces[0].connectionIds).toEqual(["cache", "db"]);
  });
});

describe("Snippets", () => {
  it("keeps the question and the tags of a snippet that is edited", async () => {
    store.snippets = [
      {
        id: "s-1",
        name: "Restart",
        description: null,
        command: "systemctl restart app",
        category: null,
        tags: ["prod", "ops"],
        confirm_before_run: true,
      },
    ];
    render(SnippetsPanel);
    await fireEvent.click(screen.getByTitle(/^Edit/));
    await fireEvent.input(screen.getByPlaceholderText("Snippet name"), {
      target: { value: "Restart app" },
    });
    await fireEvent.click(screen.getByRole("button", { name: "Update" }));
    expect(mockedApi.saveSnippet).toHaveBeenCalledWith(
      expect.objectContaining({
        name: "Restart app",
        tags: ["prod", "ops"],
        confirm_before_run: true,
      }),
    );
  });
});

describe("Connection form", () => {
  it("duplicates every setting, and says that the stored password stays with the original", async () => {
    const detail = {
      ...api.createEmptyConnectionDetail("ssh", 2222),
      id: "web",
      name: "web",
      host: "web.example.com",
      password_source: "vault",
      ssh_jump_host_id: "db",
      ssh_compression: true,
      pre_connect_command: "true",
      highlight_rules: [
        {
          id: "h",
          name: "err",
          pattern: "err",
          foreground_color: "#ff0000",
          background_color: null,
          enabled: true,
        },
      ],
    };
    mockedApi.getConnectionDetail.mockResolvedValue(detail);
    mockedApi.saveConnectionDetail.mockResolvedValue({
      connection_id: "new",
      inventory: { config_dir: "", platform: "linux", groups: [], connections: [], warnings: [] },
    });
    render(ConnectionModal);
    store.openDuplicateWizardModal(store.connections[0]);
    expect(await screen.findByDisplayValue("web (Copy)")).toBeTruthy();
    expect(screen.getByText(/password stored for the original is not copied/)).toBeTruthy();

    await fireEvent.submit(document.querySelector("form")!);
    expect(mockedApi.saveConnectionDetail).toHaveBeenCalledWith(
      { ...detail, id: null, name: "web (Copy)" },
      "web",
    );
    await tick();
  });

  it("adds a variable, a property and a highlight rule with Enter, or when saving", async () => {
    mockedApi.saveConnectionDetail.mockResolvedValue({
      connection_id: "new",
      inventory: { config_dir: "", platform: "linux", groups: [], connections: [], warnings: [] },
    });
    render(ConnectionModal);
    store.openConnectionFormWithProtocol("ssh", 22);
    await tick();
    const type = (field: string, value: string) =>
      fireEvent.input(screen.getByPlaceholderText(field), { target: { value } });
    await type("Connection name", "edge");
    await type("hostname or IP", "edge.example.com");

    await fireEvent.click(screen.getByRole("button", { name: /Variables/ }));
    await fireEvent.click(screen.getByRole("button", { name: "+ Add Variable" }));
    await type("variable_name", "region");
    // Not prevented, Enter would submit the form.
    expect(await fireEvent.keyDown(screen.getByPlaceholderText("variable_name"), { key: "Enter" })).toBe(
      false,
    );
    await fireEvent.click(screen.getByRole("button", { name: "+ Add Property" }));
    await type("Property name", "owner");

    await fireEvent.click(screen.getByRole("button", { name: "Advanced" }));
    await fireEvent.click(screen.getByRole("button", { name: /Highlight Rules/ }));
    await type("Name", "errors");
    await fireEvent.submit(document.querySelector("form")!);
    expect(mockedApi.saveConnectionDetail).not.toHaveBeenCalled();
    expect(store.toast?.message).toContain("pattern");

    await type("Regex pattern", "ERR");
    await fireEvent.submit(document.querySelector("form")!);
    const saved = mockedApi.saveConnectionDetail.mock.calls[0][0];
    expect(saved.local_variables.map((v) => v.name)).toEqual(["region"]);
    expect(saved.custom_properties.map((p) => p.name)).toEqual(["owner"]);
    expect(saved.highlight_rules.map((r) => r.pattern)).toEqual(["ERR"]);
  });
});

describe("Quick Connect", () => {
  it("shows why a target is refused, and can be used again", async () => {
    mockedApi.checkQuickConnectHostKey.mockRejectedValue(new Error("Invalid IPv6 host syntax"));
    render(QuickConnectModal);
    store.quickConnectOpen = true;
    await fireEvent.input(await screen.findByLabelText("Host"), { target: { value: "[::1" } });
    await fireEvent.submit(document.querySelector("form")!);
    await vi.waitFor(() => expect(store.toast?.message).toBe("Invalid IPv6 host syntax"));
    await tick();
    expect(store.quickConnectOpen).toBe(true);
    const connect = document.querySelector<HTMLButtonElement>("button[type=submit]")!;
    expect(connect.disabled).toBe(false);
    store.quickConnectOpen = false;
  });
});
