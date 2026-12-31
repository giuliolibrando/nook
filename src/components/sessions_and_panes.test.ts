import { cleanup, fireEvent, render, screen } from "@testing-library/svelte";
import { afterEach, beforeEach, expect, it, vi } from "vitest";

const written = vi.hoisted(() => [] as unknown[]);

vi.mock("../lib/api", async (importOriginal) => {
  const actual = await importOriginal<typeof import("../lib/api")>();
  return {
    ...actual,
    attachPty: vi.fn().mockResolvedValue({ chunks_b64: [], next_seq: 0, ready: true, exited: false, exit_code: null, replay: false }),
    onPtyData: vi.fn().mockResolvedValue(() => {}),
    onPtyExit: vi.fn().mockResolvedValue(() => {}),
    onPtyReady: vi.fn().mockResolvedValue(() => {}),
    resolveTerminalTheme: vi.fn().mockResolvedValue(null),
    startDesktopSession: vi.fn(),
    closeDesktopSession: vi.fn().mockResolvedValue(undefined),
    desktopKey: vi.fn().mockResolvedValue(undefined),
    desktopRefresh: vi.fn().mockResolvedValue(undefined),
    getHistory: vi.fn().mockResolvedValue([]),
    getInventory: vi.fn().mockRejectedValue(new Error("not available")),
    checkConnectionSecret: vi.fn(),
    saveFolder: vi.fn(),
    saveSettings: vi.fn((s: unknown) => Promise.resolve(s)),
    resizePty: vi.fn().mockResolvedValue(undefined),
    writePty: vi.fn().mockResolvedValue(undefined),
    stopMonitoring: vi.fn().mockResolvedValue(undefined),
    closePty: vi.fn().mockResolvedValue(undefined),
  };
});

vi.mock("@xterm/xterm", () => ({
  Terminal: class {
    unicode = { register(): void {}, activeVersion: "6" };
    cols = 80;
    rows = 24;
    modes = {};
    options = {};
    buffer = { active: { type: "normal" } };
    loadAddon() {}
    open() {}
    attachCustomKeyEventHandler() {}
    onData() {}
    onSelectionChange() {}
    onTitleChange() {}
    parser = { registerOscHandler: () => ({ dispose() {} }) };
    write(data: unknown) {
      written.push(data);
    }
    writeln(data: unknown) {
      written.push(data);
    }
    focus() {}
    dispose() {}
  },
}));
vi.mock("@xterm/addon-fit", () => ({ FitAddon: class { fit() {} } }));
vi.mock("@xterm/addon-web-links", () => ({ WebLinksAddon: class {} }));

import * as api from "../lib/api";
import { paneRects } from "../lib/customLayout";
import { store } from "../lib/stores.svelte";
import type { AppTab, CustomLayoutNode, FolderDto } from "../lib/types";
import ConnectionActionModal from "./ConnectionActionModal.svelte";
import FolderModal from "./FolderModal.svelte";
import RemoteDesktopView from "./RemoteDesktopView.svelte";
import Sidebar from "./Sidebar.svelte";
import WelcomeView from "./WelcomeView.svelte";
import WorkspaceView from "./WorkspaceView.svelte";

const mocked = vi.mocked(api);
const settle = (ms = 20) => new Promise((resolve) => setTimeout(resolve, ms));
const initialTabs = store.tabs;
const initialPlatform = store.platform;

beforeEach(() => {
  vi.stubGlobal("ResizeObserver", class { observe() {} disconnect() {} });
  vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue(null);
});

afterEach(() => {
  cleanup();
  store.tabs = initialTabs;
  store.connections = [];
  store.groups = [];
  store.platform = initialPlatform;
  store.folderForm = null;
  store.connectionActionModal = null;
  store.hostKeyPrompt = null;
  written.length = 0;
  vi.restoreAllMocks();
  vi.clearAllMocks();
});

function desktopTab(id: string, protocol: "rdp" | "vnc" = "rdp"): AppTab {
  return {
    id,
    kind: "desktop",
    title: "PC",
    protocol,
    status: "connecting",
    desktopConfig: {
      connectionId: null,
      protocol,
      host: "192.0.2.5",
      port: 3389,
      username: "ops",
      domain: null,
      ignoreCertificate: true,
      nlaEnabled: true,
      viewOnly: false,
      scaleToFit: true,
    },
  };
}

type OnEvent = (ev: unknown) => void;

async function connectDesktop(id: string, protocol: "rdp" | "vnc" = "rdp"): Promise<OnEvent> {
  const tab = desktopTab(id, protocol);
  store.tabs = [...initialTabs, tab];
  mocked.startDesktopSession.mockResolvedValue({ session_id: "s1", title: "PC", protocol, target_preview: "" } as never);
  render(RemoteDesktopView, { props: { tab, visible: true, focused: true } });
  await fireEvent.click(screen.getByRole("button", { name: /Connect/i }));
  await settle();
  const onEvent = mocked.startDesktopSession.mock.calls[0][2] as OnEvent;
  onEvent({ type: "connected", width: 1280, height: 720, protocol });
  await settle();
  return onEvent;
}

const keysSent = () => mocked.desktopKey.mock.calls.map((c) => [c[1], c[5]]);
const canvas = () => document.querySelector<HTMLElement>("[data-remote-canvas]")!;

it("ignores a desktop session that was replaced or cancelled", async () => {
  const onEvent = await connectDesktop("d1");
  await fireEvent.click(screen.getByTitle("Disconnect session"));
  expect(api.closeDesktopSession).toHaveBeenCalledWith("s1");
  onEvent({ type: "connected", width: 1280, height: 720, protocol: "rdp" });
  expect(store.tabs.find((t) => t.id === "d1")?.status).toBe("exited");

  // One that ends before its start has been answered is not open.
  let answer: (value: never) => void = () => {};
  mocked.startDesktopSession.mockImplementationOnce(() => new Promise((resolve) => (answer = resolve)));
  await settle();
  await fireEvent.click(screen.getByRole("button", { name: /connect/i }));
  await settle();
  (mocked.startDesktopSession.mock.calls[1][2] as OnEvent)({ type: "disconnected", reason: "refused" });
  answer({ session_id: "s2", title: "PC", protocol: "rdp", target_preview: "" } as never);
  await settle();
  expect(store.tabs.find((t) => t.id === "d1")?.sessionId).toBeUndefined();
  expect(api.closeDesktopSession).toHaveBeenCalledWith("s2");
});

it("lets go of the keys that macOS does not report as released", async () => {
  store.platform = "macos";
  await connectDesktop("d2");
  await fireEvent.keyDown(canvas(), { code: "KeyX", key: "x" });
  await fireEvent.keyDown(canvas(), { code: "MetaLeft", key: "Meta", metaKey: true });
  await fireEvent.keyDown(canvas(), { code: "KeyC", key: "c", metaKey: true });
  await fireEvent.keyUp(canvas(), { code: "MetaLeft", key: "Meta" });
  const sent = keysSent();
  const lastState = new Map(sent.map(([scancode, pressed]) => [scancode, pressed]));
  expect(lastState.size).toBe(3);
  expect([...lastState.values()]).toEqual([false, false, false]);

  mocked.desktopKey.mockClear();
  await fireEvent.keyDown(canvas(), { code: "CapsLock", key: "CapsLock" });
  await fireEvent.keyUp(canvas(), { code: "CapsLock", key: "CapsLock" });
  expect(keysSent().map(([, pressed]) => pressed)).toEqual([true, false, true, false]);
});

it("leaves out the Ctrl that Windows adds to AltGr in an RDP session", async () => {
  store.platform = "windows";
  await connectDesktop("d4");
  mocked.desktopKey.mockClear();
  await fireEvent.keyDown(canvas(), { code: "ControlLeft", key: "Control", ctrlKey: true });
  await fireEvent.keyDown(canvas(), { code: "AltRight", key: "AltGraph", ctrlKey: true, altKey: true });
  expect(keysSent()).toEqual([[0x1d, true], [0x1d, false], [0x38, true]]);
});

it("types a character of AltGr or Option alone in a VNC session", async () => {
  const codes = { Control: 0xffe3, Alt: 0xffe9, Tab: 0xff09, at: 0x40 };
  const sent = (): unknown[] => {
    const calls = mocked.desktopKey.mock.calls.map((c) => [c[4], c[5]]);
    mocked.desktopKey.mockClear();
    return calls;
  };
  const down = (code: string, key: string, more = {}): Promise<unknown> =>
    fireEvent.keyDown(canvas(), { code, key, ...more });
  const up = (code: string, key: string, more = {}): Promise<unknown> =>
    fireEvent.keyUp(canvas(), { code, key, ...more });

  store.platform = "windows";
  await connectDesktop("d3", "vnc");
  sent();
  await down("ControlLeft", "Control", { ctrlKey: true });
  await down("AltRight", "AltGraph", { ctrlKey: true, altKey: true });
  await down("Semicolon", "@", { ctrlKey: true, altKey: true, modifierAltGraph: true });
  expect(sent()).toEqual([[codes.Control, true], [codes.Control, false], [codes.at, true]]);
  await up("Semicolon", "@");
  await up("AltRight", "AltGraph");
  expect(sent()).toEqual([[codes.at, false]]);

  await down("ControlLeft", "Control", { ctrlKey: true });
  await down("AltLeft", "Alt", { ctrlKey: true, altKey: true });
  sent();
  await down("Semicolon", "@", { ctrlKey: true, altKey: true, modifierAltGraph: true });
  expect(sent()).toEqual([[codes.Control, false], [codes.Alt, false], [codes.at, true]]);

  store.platform = "macos";
  await up("Semicolon", "@");
  sent();
  await down("AltLeft", "Alt", { altKey: true });
  await down("Semicolon", "@", { altKey: true });
  await up("Semicolon", "@", { altKey: true });
  await up("AltLeft", "Alt");
  expect(sent()).toEqual([[codes.at, true], [codes.at, false]]);
  await down("AltLeft", "Alt", { altKey: true });
  await down("Tab", "Tab", { altKey: true });
  await up("Tab", "Tab", { altKey: true });
  await up("AltLeft", "Alt");
  expect(sent()).toEqual([[codes.Alt, true], [codes.Tab, true], [codes.Tab, false], [codes.Alt, false]]);
});

const layout: CustomLayoutNode = {
  type: "split",
  id: "s",
  direction: "vertical",
  ratio: 40,
  first: { type: "pane", id: "l" },
  second: {
    type: "split",
    id: "t",
    direction: "horizontal",
    ratio: 25,
    first: { type: "pane", id: "rt" },
    second: { type: "pane", id: "rb" },
  },
};

it("places the panes of a custom layout", () => {
  expect(paneRects(layout)).toEqual([
    { left: 0, top: 0, width: 40, height: 100 },
    { left: 40, top: 0, width: 60, height: 25 },
    { left: 40, top: 25, width: 60, height: 75 },
  ]);
});

it("keeps the sessions of a custom layout when panes are swapped or closed", async () => {
  const pane = (id: string) => ({
    paneId: id,
    connectionId: id,
    tab: { id: `t-${id}`, kind: "terminal", title: id, protocol: "ssh", status: "connected", sessionId: `s-${id}` } as AppTab,
  });
  const ws = {
    id: "ws",
    kind: "workspace",
    title: "Lab",
    status: "connected",
    workspaceLayout: "custom",
    workspaceCustomLayout: layout,
    workspacePanes: [pane("a"), pane("b"), pane("c")],
  } as AppTab;
  store.tabs = [...initialTabs, ws];
  const current = () => store.tabs.find((t) => t.id === "ws")!;
  const view = render(WorkspaceView, { props: { tab: current(), visible: true } });
  await settle();
  const body = (id: string) => document.querySelector(`[data-ws-pane-id="${id}"] .ws-pane-body > *`);
  const before = [body("a"), body("b"), body("c")];
  expect(before.every(Boolean)).toBe(true);
  expect(api.attachPty).toHaveBeenCalledTimes(3);

  store.swapWorkspacePanes("ws", "a", "c");
  await view.rerender({ tab: current() });
  await store.closeTab("t-b", true);
  await view.rerender({ tab: current() });
  await settle();
  expect(body("a")).toBe(before[0]);
  expect(body("c")).toBe(before[2]);
  expect(api.attachPty).toHaveBeenCalledTimes(3);
  expect(written.join("")).not.toContain("Reconnected");
});

it("shows a character that arrives in two parts next to a highlighted word", async () => {
  store.settings = { ...store.settings, highlight_builtin_enabled: true };
  const tab = { id: "term", kind: "terminal", title: "t", protocol: "local", status: "connected", sessionId: "s-term" } as AppTab;
  const { default: TerminalView } = await import("./TerminalView.svelte");
  render(TerminalView, { props: { tab, visible: true } });
  await settle();
  const onData = mocked.onPtyData.mock.calls[0][0];
  const bytes = new TextEncoder().encode("ERROR perché no");
  const cut = bytes.indexOf(0xc3) + 1;
  const base64 = (part: Uint8Array) => btoa(String.fromCharCode(...part));
  written.length = 0;
  onData({ session_id: "s-term", data_b64: base64(bytes.slice(0, cut)), seq: 0 });
  onData({ session_id: "s-term", data_b64: base64(bytes.slice(cut)), seq: 1 });
  const shown = written.map((w) => new TextDecoder().decode(w as Uint8Array)).join("");
  expect(shown).toContain("\x1b[");
  expect(shown).toContain("perché no");
});

it("keeps the form of a folder whose password could not be saved", async () => {
  const inventory = { config_dir: "", platform: "macos", groups: [], connections: [], warnings: [] };
  const answer = (password_refused: string | null) =>
    ({ group_id: "g1", password_refused, inventory }) as never;
  mocked.saveFolder.mockResolvedValue(answer("Bitwarden is locked"));
  mocked.checkConnectionSecret.mockResolvedValue({ needs_unlock: true, backend_id: "bitwarden", backend_label: "Bitwarden" } as never);
  render(FolderModal);
  store.folderForm = {
    id: null, name: "Lab", kind: "proxmox", host: "pve", port: 22, auth: "password", script: "",
  } as unknown as FolderDto;
  await settle();
  const form = document.querySelector("form")!;
  await fireEvent.submit(form);
  await vi.waitFor(() => expect(store.vaultUnlockPrompt).not.toBeNull());
  store.resolveVaultUnlockPrompt(false);
  await settle();
  expect(store.folderForm).not.toBeNull();
  expect(store.toast?.kind).toBe("error");

  // The second time it changes the folder that is there, once the vault is open.
  await fireEvent.submit(form);
  await vi.waitFor(() => expect(store.vaultUnlockPrompt).not.toBeNull());
  expect(mocked.saveFolder.mock.calls[1][0].id).toBe("g1");
  mocked.saveFolder.mockResolvedValue(answer(null));
  store.resolveVaultUnlockPrompt(true);
  await vi.waitFor(() => expect(store.folderForm).toBeNull());
  expect(mocked.saveFolder).toHaveBeenCalledTimes(3);
});

it("runs a playbook on the host of the focused pane, with its login and jump host", async () => {
  store.connections = [
    { id: "web", name: "web", host: "192.0.2.9", port: 22, username: null, group_id: "g", protocol: "ssh", tags: [], ssh_key_path: null, ssh_proxy_jump: "bastion" } as never,
  ];
  store.groups = [{ id: "g", name: "g", parent_id: null, username: "deploy" } as never];
  vi.spyOn(store, "inheritedLogin").mockReturnValue({
    username: "deploy", domain: null, has_password: false, ssh_key_path: "/k", ssh_jump_host_id: null,
  });
  const local = { id: "loc", kind: "terminal", title: "Local", protocol: "local", status: "connected", sessionId: "s-loc" } as AppTab;
  const web = { id: "t-web", kind: "terminal", title: "web", protocol: "ssh", connectionId: "web", status: "connected", sessionId: "s-web" } as AppTab;
  const ws = {
    id: "ws", kind: "workspace", title: "Lab", status: "connected", workspaceLayout: "dual_horizontal",
    workspacePanes: [{ paneId: "p", connectionId: "web", tab: web }],
  } as AppTab;
  store.tabs = [local, ws];
  store.activeTabId = "ws";
  await store.runScriptInActiveTerminal({ id: "x", kind: "ansible", path: "/x.yml" } as never);
  expect(mocked.writePty).toHaveBeenCalledWith(
    "s-loc",
    "ansible-playbook '/x.yml' -i '192.0.2.9,' -u 'deploy' --private-key '/k' '--ssh-common-args=-J bastion'\r",
  );
});

it("leaves Escape to a question in front of the dialog", async () => {
  const conn = { id: "c", name: "srv", host: "h", port: 22, protocol: "ssh", tags: [] } as never;
  store.connections = [conn];
  render(ConnectionActionModal);
  store.openConnectionActionModal("rename", conn);
  await settle();
  store.hostKeyPrompt = { status: "unknown" } as never;
  await fireEvent.keyDown(window, { key: "Escape" });
  expect(store.connectionActionModal).not.toBeNull();
  store.hostKeyPrompt = null;
  await fireEvent.keyDown(window, { key: "Escape" });
  expect(store.connectionActionModal).toBeNull();
});

it("remembers the width given to the sidebar", async () => {
  store.sidebarOpen = true;
  store.settingsError = null;
  const width = store.sidebarWidth;
  render(Sidebar);
  const handle = document.querySelector<HTMLElement>("[class*=resize]")!;
  await fireEvent.mouseDown(handle, { clientX: 100 });
  await fireEvent.mouseMove(window, { clientX: 130 });
  await fireEvent.mouseUp(window);
  await vi.waitFor(() => expect(mocked.saveSettings).toHaveBeenCalledTimes(1));
  expect(mocked.saveSettings.mock.calls[0][0].ui_sidebar_width).toBe(width + 30);
});

it("does not take a server on this computer for a local shell", async () => {
  store.connections = [{ id: "vm", name: "vm", host: "localhost", port: 2222, protocol: "ssh", tags: [] } as never];
  mocked.getHistory.mockResolvedValueOnce([
    { connection_id: "vm", connection_name: "vm", host: "localhost", port: 2222, protocol: "ssh", started_at: new Date().toISOString() } as never,
  ]);
  render(WelcomeView);
  await settle();
  expect(document.body.textContent).toContain("localhost · SSH");
});
