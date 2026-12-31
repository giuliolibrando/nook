import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import * as api from "../lib/api";
import { store } from "../lib/stores.svelte";
import type { ConnectionDto, ContainerDto, GroupDto, InventorySnapshot } from "../lib/types";
import ConnectionModal from "./ConnectionModal.svelte";
import ContainerPickerModal from "./ContainerPickerModal.svelte";
import TreeNode from "./TreeNode.svelte";

function group(id: string, name: string, extra: Partial<GroupDto> = {}): GroupDto {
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
    ...extra,
  };
}

const CLUSTER = group("c", "Web Prod", {
  is_dynamic: true,
  cluster: {
    is_remote: false,
    uses_vault: false,
    environment: "Staging",
    refresh_interval_secs: null,
    retry_interval_secs: 10,
  },
});
const NAMESPACE = group("n", "kube-node-lease", { parent_id: "c" });
const POD = {
  id: "p",
  name: "web-0",
  host: "web-0",
  port: 0,
  username: null,
  domain: null,
  protocol: "kubernetes",
  group_id: "n",
  tags: [],
  is_pinned: false,
  sort_order: 0,
  icon: null,
  description: "Running",
  is_dynamic: true,
  ssh_key_path: null,
  ssh_proxy_jump: null,
  ssh_startup_command: null,
  rdp_ignore_cert: false,
  rdp_disable_nla: false,
  view_only: false,
  vnc_scaling: true,
  password_source: "inherit",
} satisfies ConnectionDto;

const container = (name: string, running = true): ContainerDto => ({
  name,
  image: "image",
  running,
  state: running ? "running" : "CrashLoopBackOff",
});

const inventory = (): InventorySnapshot => ({
  config_dir: "",
  platform: "macos",
  groups: [CLUSTER, NAMESPACE],
  connections: [POD],
  warnings: [],
});

const session = {
  session_id: "s",
  title: "web-0 · app",
  command_preview: "",
  connecting: false,
};

beforeEach(() => {
  store.groups = [CLUSTER, NAMESPACE];
  store.connections = [POD];
  store.expandedGroups = { c: true, n: true };
  store.tabs = [];
});

afterEach(() => {
  cleanup();
  store.closeConnectionForm();
  store.resolveContainerPrompt(null);
  store.groups = [];
  store.connections = [];
  store.tabs = [];
  vi.restoreAllMocks();
  vi.useRealTimers();
});

describe("Kubernetes wizard", () => {
  it("goes through two steps and saves the cluster", async () => {
    vi.spyOn(api, "getSshAgentInfo").mockRejectedValue(new Error("none"));
    vi.spyOn(api, "checkClusterHostKeys").mockResolvedValue({
      status: "known",
      host: "",
      port: 22,
      is_jump_host: false,
      known_hosts_name: "",
      known_hosts_file: null,
      key_type: null,
      fingerprint: null,
      expected_fingerprint: null,
      detail: null,
    });
    const probe = vi.spyOn(api, "probeCluster").mockResolvedValue({
      contexts: ["prod"],
      current_context: "prod",
      namespaces: ["default", "web"],
      error: null,
    });
    const save = vi
      .spyOn(api, "saveCluster")
      .mockResolvedValue({ group_id: "other", inventory: inventory() });
    render(ConnectionModal);
    store.openConnectionFormWithProtocol("kubernetes", 6443);

    expect(await screen.findByText("New Connection — Step 1 of 2")).toBeTruthy();
    await fireEvent.input(screen.getByLabelText("Connection name"), { target: { value: "Prod" } });
    const next = screen.getByRole<HTMLButtonElement>("button", { name: "Next ›" });
    expect(next.disabled).toBe(true);
    expect(screen.getByText("Still needed: Host")).toBeTruthy();
    await fireEvent.input(screen.getByLabelText("Host"), { target: { value: "k8s.lan" } });
    await fireEvent.change(screen.getByLabelText("SSH login with"), {
      target: { value: "password" },
    });
    await fireEvent.input(screen.getByLabelText("SSH password"), { target: { value: "pw" } });
    await fireEvent.click(screen.getByRole("button", { name: "Test Connection" }));
    expect(await screen.findByText("Connection successful")).toBeTruthy();
    await fireEvent.click(next);

    expect(screen.getByText("New Connection — Step 2 of 2")).toBeTruthy();
    expect(save).not.toHaveBeenCalled();
    await fireEvent.click(screen.getByRole("button", { name: "Namespaces" }));
    await fireEvent.click(screen.getByRole("option", { name: "web" }));
    expect(probe).toHaveBeenCalledTimes(1);
    await fireEvent.click(screen.getByRole("button", { name: "+ Add Variable" }));
    await fireEvent.input(screen.getByLabelText("Variable name"), {
      target: { value: "AWS_PROFILE" },
    });
    await fireEvent.click(screen.getByRole("button", { name: "Finish" }));

    await waitFor(() => expect(save).toHaveBeenCalledOnce());
    const [input, password] = save.mock.calls[0];
    expect(password).toBe("pw");
    expect(input).toMatchObject({ name: "Prod", host: "k8s.lan", remote: true, namespaces: ["web"] });
    expect(input.session.local_variables[0].name).toBe("AWS_PROFILE");
    await waitFor(() => expect(store.connectionModalOpen).toBe(false));

    // The next form can be saved: it does not wait for the one before.
    store.openConnectionFormWithProtocol("ssh", 22);
    await fireEvent.input(await screen.findByLabelText("Connection name"), {
      target: { value: "Next" },
    });
    const host = await screen.findByLabelText("Host");
    await fireEvent.input(host, { target: { value: "next.lan" } });
    const button = await screen.findByRole<HTMLButtonElement>("button", { name: "Save" });
    expect(button.disabled).toBe(false);
  });

  it("opens the cluster of a pod for editing, and keeps the saved password", async () => {
    vi.spyOn(api, "getSshAgentInfo").mockRejectedValue(new Error("none"));
    const saved = {
      ...api.createEmptyCluster(),
      id: "c",
      name: "Web Prod",
      host: "k8s.lan",
      auth: "password" as const,
      namespaces: ["web"],
    };
    vi.spyOn(api, "getCluster").mockResolvedValue(saved);
    const save = vi
      .spyOn(api, "saveCluster")
      .mockResolvedValue({ group_id: "other", inventory: inventory() });
    render(ConnectionModal);
    store.openEditConnectionModal(POD);
    expect(await screen.findByText("Edit Cluster — Step 1 of 2")).toBeTruthy();
    expect(await screen.findByDisplayValue("k8s.lan")).toBeTruthy();
    await fireEvent.click(screen.getByRole("button", { name: "Next ›" }));
    await fireEvent.click(screen.getByRole("button", { name: "Finish" }));
    await waitFor(() => expect(save).toHaveBeenCalledOnce());
    expect(save.mock.calls[0][0]).toMatchObject({ id: "c", namespaces: ["web"] });
    expect(save.mock.calls[0][1]).toBeNull();
  });

  it("shows the normal form again when another protocol is chosen", async () => {
    vi.spyOn(api, "getSshAgentInfo").mockRejectedValue(new Error("none"));
    render(ConnectionModal);
    store.openConnectionFormWithProtocol("kubernetes", 6443);
    await screen.findByText("Kubernetes Server (kubectl)");
    await fireEvent.change(screen.getByDisplayValue("Kubernetes"), { target: { value: "ssh" } });
    expect(screen.queryByText("Kubernetes Server (kubectl)")).toBeNull();
    expect(screen.getByRole("button", { name: "Save" })).toBeTruthy();
  });
});

describe("Kubernetes in the sidebar", () => {
  it("tells clusters, namespaces and pods apart", () => {
    const { container: root } = render(TreeNode, {
      node: {
        group: CLUSTER,
        children: [{ group: NAMESPACE, children: [], connections: [POD] }],
        connections: [],
      },
      activeIds: new Set<string>(),
    });
    expect(screen.getByText("k8s")).toBeTruthy();
    expect(root.querySelector('[data-icon-kind="cluster"]')).toBeTruthy();
    expect(root.querySelector('[data-icon-kind="namespace"]')).toBeTruthy();
    expect(screen.getByText("(Running)")).toBeTruthy();
    expect(root.querySelector(".proto-pill")).toBeNull();
  });

  it("tries a failed cluster again three times at most", async () => {
    vi.useFakeTimers();
    vi.spyOn(api, "getInventory").mockResolvedValue(inventory());
    const refresh = vi.spyOn(api, "refreshDynamicFolder").mockRejectedValue(new Error("no answer"));
    await store.loadInventory();
    await store.refreshDynamicFolderById("c");
    await vi.advanceTimersByTimeAsync(120_000);
    expect(refresh).toHaveBeenCalledTimes(4);

    refresh.mockRejectedValue(new Error("k8s.lan refused the SSH login"));
    await store.refreshDynamicFolderById("c");
    await vi.advanceTimersByTimeAsync(120_000);
    expect(refresh).toHaveBeenCalledTimes(5);
  });
});

describe("Container picker", () => {
  it("asks which container to enter and starts it there", async () => {
    vi.spyOn(api, "listPodContainers").mockResolvedValue([
      container("app"),
      container("proxy"),
      container("broken", false),
    ]);
    const spawn = vi.spyOn(api, "spawnConnection").mockResolvedValue(session as never);
    render(ContainerPickerModal);
    const opened = store.openConnection(POD);

    expect(await screen.findByText("Connection to pod: web-0")).toBeTruthy();
    expect(screen.getByText("Namespace: kube-node-lease · Staging")).toBeTruthy();
    const option = (name: RegExp): HTMLButtonElement => screen.getByRole("option", { name });
    await screen.findByRole("option", { name: /app/ });
    expect(option(/app/).getAttribute("aria-selected")).toBe("true");
    expect(option(/broken/).disabled).toBe(true);
    await fireEvent.keyDown(window, { key: "ArrowDown" });
    expect(option(/proxy/).getAttribute("aria-selected")).toBe("true");
    await fireEvent.keyDown(window, { key: "Enter" });

    const tabId = await opened;
    expect(spawn.mock.calls[0][5]).toBe("proxy");
    expect(store.tabs.find((t) => t.id === tabId)?.launch).toMatchObject({ container: "proxy" });
  });

  it("shows the log of a container that has stopped", async () => {
    vi.spyOn(api, "listPodContainers").mockResolvedValue([container("app"), container("broken", false)]);
    const spawn = vi.spyOn(api, "spawnConnection").mockResolvedValue(session as never);
    render(ContainerPickerModal);
    const opened = store.openContainerLogs(POD);
    expect(await screen.findByText("Logs of pod: web-0")).toBeTruthy();
    await fireEvent.click(await screen.findByRole("option", { name: /broken/ }));
    await fireEvent.click(screen.getByRole("button", { name: "Show Logs" }));
    const tabId = await opened;
    expect(spawn.mock.calls[0].slice(5)).toEqual(["broken", true]);
    // The shell of the same container is another tab.
    const shell = store.openConnection(POD);
    await screen.findByRole("option", { name: /app/ });
    await fireEvent.click(await screen.findByRole("button", { name: "Connect" }));
    expect(await shell).not.toBe(tabId);
  });

  it("opens the container that has the focus", async () => {
    vi.spyOn(api, "listPodContainers").mockResolvedValue(
      [container("app"), container("broken", false), container("proxy")],
    );
    const spawn = vi.spyOn(api, "spawnConnection").mockResolvedValue(session as never);
    render(ContainerPickerModal);
    const opened = store.openConnection(POD);
    const proxy = await screen.findByRole("option", { name: "proxy" });
    // One that has stopped cannot be entered.
    await fireEvent.keyDown(window, { key: "ArrowDown" });
    expect(document.activeElement).toBe(proxy);
    screen.getByRole("option", { name: "app" }).focus();
    await fireEvent.keyDown(window, { key: "Enter" });
    await opened;
    expect(spawn.mock.calls[0][5]).toBe("app");
  });

  it("does not ask when there is one container, and can be cancelled", async () => {
    const list = vi.spyOn(api, "listPodContainers").mockResolvedValue([container("app")]);
    const spawn = vi.spyOn(api, "spawnConnection").mockResolvedValue(session as never);
    render(ContainerPickerModal);
    await store.openConnection(POD);
    expect(spawn).toHaveBeenCalledOnce();

    list.mockRejectedValue(new Error("The cluster does not answer"));
    const opened = store.openConnection(POD);
    expect(await screen.findByText("The cluster does not answer")).toBeTruthy();
    await fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    expect(await opened).toBeNull();
    expect(spawn).toHaveBeenCalledOnce();
  });
});
