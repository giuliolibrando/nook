import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { ConnectionDto, ConnectionSecretInfoDto, SpiceEvent } from "../lib/types";

vi.mock("../lib/api", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../lib/api")>()),
  startSpiceSession: vi.fn(),
  closeDesktopSession: vi.fn().mockResolvedValue(undefined),
  checkConnectionSecret: vi.fn(),
  getHistory: vi.fn().mockResolvedValue([]),
  getConnectionDetail: vi.fn(),
  saveConnectionDetail: vi.fn().mockRejectedValue(new Error("stop here")),
  pickImportFile: vi.fn().mockResolvedValue("/certs/ca.pem"),
}));

import * as api from "../lib/api";
import { store } from "../lib/stores.svelte";
import ConnectionModal from "./ConnectionModal.svelte";
import NewConnectionPickerModal from "./NewConnectionPickerModal.svelte";
import QuickConnectModal from "./QuickConnectModal.svelte";
import SpiceView from "./SpiceView.svelte";

const mocked = vi.mocked(api);
const conn = {
  id: "c-1",
  name: "vm",
  host: "vm.example.com",
  port: 5901,
  protocol: "spice",
  tags: [] as string[],
  password_source: "prompt",
} as ConnectionDto;

const secret = (has_password: boolean, password_source = "prompt") =>
  mocked.checkConnectionSecret.mockResolvedValue({
    has_password,
    password_source,
    backend_label: "Vault",
  } as ConnectionSecretInfoDto);

/** Opens the connection and shows its tab. */
async function show() {
  const id = await store.openConnection(conn);
  const tab = store.tabs.find((t) => t.id === id);
  if (!tab) throw new Error("no tab");
  return { ...render(SpiceView, { props: { tab, visible: true } }), id: tab.id };
}

const statusOf = (id: string) => store.tabs.find((t) => t.id === id)?.status;
const viewerEnds = (error: string | null, call = 0): void => {
  const report = mocked.startSpiceSession.mock.calls[call][1] as (event: SpiceEvent) => void;
  report({ type: "ended", error });
};

beforeEach(() => {
  vi.clearAllMocks();
  localStorage.clear();
  store.toast = null;
  store.connections = [conn];
  store.tabs = [{ id: "welcome", kind: "welcome", title: "Welcome", status: "connected" }];
  store.activeTabId = "welcome";
  mocked.startSpiceSession.mockResolvedValue({
    session_id: "s-1",
    title: "vm",
    protocol: "spice",
    target_preview: "spice://vm.example.com:5901",
  });
});

afterEach(() => {
  cleanup();
  store.quickConnectOpen = false;
  store.newConnectionPickerOpen = false;
  store.connectionModalOpen = false;
});

describe("SPICE", () => {
  it("opens the viewer with the saved password, closes it and opens it again", async () => {
    secret(true, "vault");
    const { id } = await show();
    await screen.findByText('"vm" is open in its own window');
    expect(mocked.startSpiceSession.mock.calls[0][0]).toMatchObject({
      connection_id: "c-1",
      password: null,
      use_vault_credentials: true,
    });
    expect(statusOf(id)).toBe("connected");
    expect(store.activeSessionCount()).toBe(1);

    await fireEvent.click(screen.getByRole("button", { name: "Close Viewer" }));
    expect(mocked.closeDesktopSession).toHaveBeenCalledWith("s-1");
    viewerEnds(null);
    await screen.findByText("The viewer was closed");
    expect(statusOf(id)).toBe("exited");

    await fireEvent.click(screen.getByRole("button", { name: "Reconnect" }));
    await screen.findByText('"vm" is open in its own window');
    expect(mocked.startSpiceSession).toHaveBeenCalledTimes(2);
    // What the first viewer still says is not about this one.
    viewerEnds("late");
    expect(statusOf(id)).toBe("connected");
  });

  it("asks for a password that is not saved, and keeps it for another try", async () => {
    secret(false);
    await show();
    await fireEvent.input(await screen.findByLabelText("Password (leave empty if none)"), {
      target: { value: "typed" },
    });
    mocked.startSpiceSession.mockRejectedValueOnce(new Error("remote-viewer is not installed"));
    await fireEvent.click(screen.getByRole("button", { name: "Connect" }));
    await screen.findByText("remote-viewer is not installed");
    await fireEvent.click(screen.getByRole("button", { name: "Reconnect" }));
    await screen.findByText('"vm" is open in its own window');
    for (const [input] of mocked.startSpiceSession.mock.calls) {
      expect(input).toMatchObject({ password: "typed", use_vault_credentials: false });
    }
    viewerEnds("The SPICE viewer ended with an error: Unable to connect", 1);
    await screen.findByText(/Unable to connect/);
  });

  it("asks nothing when the connection has no password, and closes with its tab", async () => {
    secret(false, "none");
    const view = await show();
    await screen.findByText('"vm" is open in its own window');
    view.unmount();
    expect(mocked.closeDesktopSession).toHaveBeenCalledWith("s-1");
  });

  it("is in the picker and in Quick Connect", async () => {
    render(NewConnectionPickerModal);
    store.newConnectionPickerOpen = true;
    await fireEvent.click(await screen.findByRole("button", { name: /SPICE/ }));
    expect(store.connectionModalOpen).toBe(true);
    expect(store.newConnectionInitialProtocol).toEqual({ id: "spice", port: 5900 });
    store.connectionModalOpen = false;

    render(QuickConnectModal);
    store.quickConnectOpen = true;
    await fireEvent.change(await screen.findByLabelText("Protocol"), { target: { value: "spice" } });
    await fireEvent.input(screen.getByLabelText("Host"), { target: { value: "192.0.2.9" } });
    await fireEvent.click(screen.getByRole("button", { name: "Connect" }));
    expect(store.tabs.at(-1)).toMatchObject({
      kind: "desktop",
      desktopConfig: { protocol: "spice", host: "192.0.2.9", port: 5900 },
    });
  });

  it("edits the settings of a connection", async () => {
    const detail = api.createEmptyConnectionDetail("spice", 5901);
    Object.assign(detail, { id: "c-1", name: "vm", host: "vm.example.com" });
    detail.spice.through_ssh = true;
    secret(false);
    mocked.getConnectionDetail.mockResolvedValue(detail);
    render(ConnectionModal);
    store.openEditConnectionModal(conn);
    await fireEvent.click(await screen.findByRole("button", { name: /Protocol \(SPICE\)/ }));
    expect(screen.queryByLabelText("CA Certificate")).toBeNull();
    await fireEvent.click(screen.getByRole("switch", { name: "Use TLS" }));
    await fireEvent.click(screen.getAllByRole("button", { name: "Browse…" })[0]);
    await waitFor(() =>
      expect((screen.getByLabelText("CA Certificate") as HTMLInputElement).value).toBe("/certs/ca.pem"),
    );
    await fireEvent.change(screen.getByLabelText("Image Compression"), { target: { value: "quic" } });
    await fireEvent.click(screen.getByRole("switch", { name: "Go Through an SSH Server" }));
    await fireEvent.click(screen.getByRole("button", { name: /^Save/ }));
    await waitFor(() => expect(mocked.saveConnectionDetail).toHaveBeenCalled());
    expect(mocked.saveConnectionDetail.mock.calls[0][0].spice).toMatchObject({
      tls: true,
      skip_cert_verify: false,
      ca_cert: "/certs/ca.pem",
      compression: "quic",
      through_ssh: false,
    });
  });
});
