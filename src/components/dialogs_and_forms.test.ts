import { cleanup, fireEvent, render, screen } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { ConnectionDto, CustomLayoutNode, WorkspaceDto } from "../lib/types";

vi.mock("../lib/api", async (importOriginal) => {
  const actual = await importOriginal<typeof import("../lib/api")>();
  return {
    ...actual,
    saveSnippet: vi.fn().mockResolvedValue([]),
    saveScript: vi.fn().mockResolvedValue([]),
    getScripts: vi.fn().mockResolvedValue([]),
    getConnectionDetail: vi.fn(),
    getVaultStatus: vi.fn().mockRejectedValue(new Error("not available")),
    checkConnectionSecret: vi.fn().mockRejectedValue(new Error("not available")),
    checkQuickConnectHostKey: vi.fn(),
    saveConnectionDetail: vi.fn(),
    onMcpApprovalRequest: vi.fn(),
    onMcpApprovalExpired: vi.fn().mockResolvedValue(() => {}),
    resolveMcpApproval: vi.fn().mockResolvedValue(undefined),
  };
});

import { tick } from "svelte";
import * as api from "../lib/api";
import { dialogs } from "../lib/dialogs.svelte";
import { store } from "../lib/stores.svelte";
import ConnectionModal from "./ConnectionModal.svelte";
import GroupModal from "./GroupModal.svelte";
import HostKeyModal from "./HostKeyModal.svelte";
import McpApprovalModal from "./McpApprovalModal.svelte";
import QuickConnectModal from "./QuickConnectModal.svelte";
import ScriptEditorModal from "./ScriptEditorModal.svelte";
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

  it("imports a workspace with the place of a missing host left empty", async () => {
    const hosts = [{ id: "gone", name: "gone" }, { id: "x", name: "db" }];
    store.workspaces = [];
    expect(
      store.importWorkspacesFromJson(JSON.stringify({ name: "Lab", layout: "dual_horizontal", hosts })),
    ).toBe(1);
    expect(store.workspaces[0].connectionIds).toEqual(["missing-0", "db"]);
    render(WorkspaceModal);
    store.openEditWorkspaceModal(store.workspaces[0]);
    await fireEvent.click(await screen.findByRole("button", { name: "Next: Configure Hosts" }));
    expect(screen.getByRole("alert").textContent).toContain("no longer exists");
  });

  it("does not offer web bookmarks, which have nothing to show in a pane", async () => {
    store.connections = [...store.connections, { ...makeConn("wiki"), protocol: "web" }];
    render(WorkspaceModal);
    store.openEditWorkspaceModal(customWorkspace(["web", "db"]));
    await fireEvent.click(await screen.findByRole("button", { name: "Next: Configure Hosts" }));
    expect(screen.getByRole("button", { name: /cache/ })).toBeTruthy();
    expect(screen.queryByRole("button", { name: /wiki/ })).toBeNull();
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

describe("Large script editor", () => {
  it("shares the text with the small editor, shrinks on Escape and saves", async () => {
    mockedApi.getScripts.mockResolvedValue([
      { id: "deploy.sh", kind: "bash", content: "echo one", path: "" },
    ]);
    render(SnippetsPanel);
    render(ScriptEditorModal);
    await fireEvent.click(screen.getByText("Scripts"));
    await fireEvent.click(await screen.findByLabelText("Edit deploy.sh"));
    await fireEvent.click(screen.getByLabelText("Expand editor"));

    const large = screen.getByLabelText<HTMLTextAreaElement>("Script Source");
    expect(large.value).toBe("echo one");
    await fireEvent.input(large, { target: { value: "echo two" } });
    await fireEvent.keyDown(window, { key: "Escape" });
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(screen.getByDisplayValue("echo two")).toBeTruthy();

    await fireEvent.click(screen.getByLabelText("Expand editor"));
    await fireEvent.click(screen.getAllByRole("button", { name: "Update" }).at(-1)!);
    expect(mockedApi.saveScript).toHaveBeenCalledWith({
      id: "deploy.sh",
      content: "echo two",
      create: false,
    });
    await vi.waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(screen.queryByLabelText("Expand editor")).toBeNull();
  });
});

describe("Unsaved snippets and scripts", () => {
  it("keeps the text when another panel is shown, and asks before it is discarded", async () => {
    mockedApi.getScripts.mockResolvedValue([
      { id: "deploy.sh", kind: "bash", content: "echo one", path: "" },
    ]);
    const panel = render(SnippetsPanel);
    await fireEvent.click(screen.getByText("Scripts"));
    await fireEvent.click(await screen.findByLabelText("Edit deploy.sh"));
    expect(store.libraryDraft).toBeNull();
    await fireEvent.input(screen.getByDisplayValue("echo one"), { target: { value: "echo two" } });
    expect(store.libraryDraft?.names).toEqual(["deploy.sh"]);
    panel.unmount();

    render(SnippetsPanel);
    expect(screen.getByDisplayValue("echo two")).toBeTruthy();
    await fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    expect(dialogs.current?.options.title).toBe("Discard unsaved changes?");
    dialogs.cancel();
    await vi.waitFor(() => expect(dialogs.current).toBeNull());
    expect(screen.getByDisplayValue("echo two")).toBeTruthy();

    await fireEvent.click(screen.getByRole("button", { name: "Update" }));
    await vi.waitFor(() => expect(screen.queryByDisplayValue("echo two")).toBeNull());
    expect(store.libraryDraft).toBeNull();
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
    await fireEvent.input(await screen.findByLabelText("Host"), { target: { value: "[::1]:22x" } });
    expect(await screen.findByRole("alert")).toBeTruthy();
    expect(document.querySelector<HTMLButtonElement>("button[type=submit]")!.disabled).toBe(true);
    await fireEvent.input(screen.getByLabelText("Host"), { target: { value: "[zz]" } });
    await fireEvent.submit(document.querySelector("form")!);
    await vi.waitFor(() => expect(store.toast?.message).toBe("Invalid IPv6 host syntax"));
    await tick();
    expect(store.quickConnectOpen).toBe(true);
    const connect = document.querySelector<HTMLButtonElement>("button[type=submit]")!;
    expect(connect.disabled).toBe(false);
    store.quickConnectOpen = false;
  });
});

describe("Escape", () => {
  const escape = () => fireEvent.keyDown(document.body, { key: "Escape" });

  it("closes each form wherever the focus is", async () => {
    render(ConnectionModal);
    render(GroupModal);
    render(QuickConnectModal);
    render(WorkspaceModal);

    store.openConnectionFormWithProtocol("ssh", 22);
    await tick();
    await escape();
    expect(store.connectionModalOpen).toBe(false);

    store.groupModalOpen = true;
    await tick();
    await escape();
    expect(store.groupModalOpen).toBe(false);

    store.workspaceModalOpen = true;
    await tick();
    await escape();
    expect(store.workspaceModalOpen).toBe(false);

    store.quickConnectOpen = true;
    await tick();
    await escape();
    expect(store.quickConnectOpen).toBe(false);
  });

  it("refuses the host key and keeps the form below it", async () => {
    render(QuickConnectModal);
    render(HostKeyModal);
    store.quickConnectOpen = true;
    const answer = vi.fn();
    Object.assign(store, { hostKeyPromptResolve: answer });
    store.hostKeyPrompt = {
      status: "unknown",
      host: "web.example.com",
      port: 22,
      known_hosts_name: "web.example.com",
      fingerprint: "SHA256:x",
    } as unknown as typeof store.hostKeyPrompt;
    await tick();
    await escape();
    expect(answer).toHaveBeenCalledWith(false);
    expect(store.hostKeyPrompt).toBeNull();
    expect(store.quickConnectOpen).toBe(true);
    store.quickConnectOpen = false;
  });

  it("names the file of a changed host key only when ssh-keygen would look in another one", async () => {
    render(HostKeyModal);
    for (const [file, named] of [
      ["/home/ops/.ssh/known_hosts", false],
      ["C:\\Users\\ops\\.ssh\\known_hosts", false],
      ["C:\\keys\\known_hosts", true],
    ] as const) {
      store.hostKeyPrompt = {
        status: "changed",
        host: "web.example.com",
        port: 22,
        known_hosts_name: "web.example.com",
        known_hosts_file: file,
      } as unknown as typeof store.hostKeyPrompt;
      await tick();
      expect(document.body.textContent).toContain("ssh-keygen -R 'web.example.com'");
      expect(document.body.textContent?.includes(` -f '${file}'`), file).toBe(named);
    }
    store.hostKeyPrompt = null;
  });

  it("names the workspace of the terminal, and drops a request nobody answered", async () => {
    mockedApi.onMcpApprovalRequest.mockResolvedValue(() => {});
    store.tabs = [
      {
        id: "ws",
        kind: "workspace",
        title: "Prod",
        status: "connected",
        workspacePanes: [
          {
            paneId: "a",
            connectionId: "web",
            tab: { id: "a", kind: "terminal", title: "web", status: "connected", sessionId: "s-1" },
          },
        ],
      },
    ];
    render(McpApprovalModal);
    await vi.waitFor(() => expect(mockedApi.onMcpApprovalExpired).toHaveBeenCalled());
    mockedApi.onMcpApprovalRequest.mock.calls[0][0]({
      request_id: "r-2",
      kind: "send",
      title: "Send input",
      detail: "ls",
      allow_all_supported: true,
      session_id: "s-1",
    });
    const dialog = await screen.findByRole("dialog");
    expect(dialog.textContent).toContain('Workspace "Prod"');
    // The answer is not only for the program that asks.
    expect(screen.getByRole("button", { name: "Allow All" }).getAttribute("aria-describedby")).toBe(
      "mcp-allow-all-note",
    );
    expect(dialog.querySelector("#mcp-allow-all-note")?.textContent).toContain("every program");
    mockedApi.onMcpApprovalExpired.mock.calls[0][0]("r-2");
    await vi.waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(mockedApi.resolveMcpApproval).not.toHaveBeenCalled();
  });

  it("denies a request of the assistant, which takes the focus", async () => {
    mockedApi.onMcpApprovalRequest.mockResolvedValue(() => {});
    render(QuickConnectModal);
    render(McpApprovalModal);
    store.quickConnectOpen = true;
    await vi.waitFor(() => expect(mockedApi.onMcpApprovalRequest).toHaveBeenCalled());
    mockedApi.onMcpApprovalRequest.mock.calls[0][0]({
      request_id: "r-1",
      kind: "send",
      title: "Send input",
      detail: "ls",
      allow_all_supported: false,
    } as unknown as Parameters<Parameters<typeof api.onMcpApprovalRequest>[0]>[0]);
    const dialog = await screen.findByRole("dialog", { name: "Send input" });
    await vi.waitFor(() => expect(document.activeElement).toBe(dialog));
    expect(store.mcpApprovalOpen).toBe(true);

    await fireEvent.keyDown(dialog, { key: "Enter" });
    expect(mockedApi.resolveMcpApproval).not.toHaveBeenCalled();
    await fireEvent.keyDown(dialog, { key: "Escape" });
    expect(mockedApi.resolveMcpApproval).toHaveBeenCalledWith("r-1", "deny");
    await vi.waitFor(() => expect(store.mcpApprovalOpen).toBe(false));
    expect(store.quickConnectOpen).toBe(true);
    store.quickConnectOpen = false;
  });
});
