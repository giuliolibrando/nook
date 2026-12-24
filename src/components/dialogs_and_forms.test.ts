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

import * as api from "../lib/api";
import { store } from "../lib/stores.svelte";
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
