import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

vi.mock("../lib/api", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../lib/api")>()),
  getConnectionDetail: vi.fn(),
  saveConnectionDetail: vi.fn().mockRejectedValue(new Error("stop here")),
  testHostPort: vi.fn().mockResolvedValue({ online: true, latency_ms: 1, host: "h", port: 22, message: "" }),
}));

import * as api from "../lib/api";
import { isKnockSequence } from "../lib/protocol";
import { store } from "../lib/stores.svelte";
import type { ConnectionDetailDto, ConnectionDto } from "../lib/types";
import ConnectionModal from "./ConnectionModal.svelte";

const mocked = vi.mocked(api);
const conn = { id: "c-1", name: "web", host: "h", port: 22, protocol: "ssh", tags: [] as string[] } as ConnectionDto;

async function openForm(change: Partial<ConnectionDetailDto> = {}): Promise<void> {
  mocked.getConnectionDetail.mockResolvedValue({
    ...api.createEmptyConnectionDetail(),
    id: "c-1",
    name: "web",
    host: "h",
    port: 22,
    protocol: "ssh",
    ...change,
  });
  store.connections = [conn];
  render(ConnectionModal);
  store.openEditConnectionModal(conn);
  await fireEvent.click(await screen.findByRole("button", { name: /Protocol \((SSH|MOSH)\)/ }));
}

beforeEach(() => vi.clearAllMocks());
afterEach(() => {
  cleanup();
  store.connectionModalOpen = false;
});

describe("port knocking in the connection form", () => {
  it("saves the ports and the pauses, and knocks before the test", async () => {
    await openForm();
    expect(screen.queryByText("Pause Between Knocks")).toBeNull();
    const field = screen.getByLabelText("Port Knocking");
    await fireEvent.input(field, { target: { value: "7000, 8000/udp" } });
    expect(screen.getByText("Pause Between Knocks")).toBeTruthy();
    expect(screen.queryByRole("alert")).toBeNull();

    await fireEvent.click(screen.getByRole("button", { name: /^Test/ }));
    await waitFor(() => expect(mocked.testHostPort).toHaveBeenCalled());
    const knock = { sequence: "7000, 8000/udp", delay_ms: 100, settle_ms: 200 };
    expect(mocked.testHostPort).toHaveBeenCalledWith("h", 22, knock);

    await fireEvent.click(screen.getByRole("button", { name: /^Save/ }));
    await waitFor(() => expect(mocked.saveConnectionDetail).toHaveBeenCalled());
    expect(mocked.saveConnectionDetail.mock.calls[0][0]).toMatchObject({
      port_knock_sequence: "7000, 8000/udp",
      port_knock_delay_ms: 100,
      port_knock_settle_ms: 200,
    });
  });

  it("points out what is not a port, and a jump host", async () => {
    await openForm({ port_knock_sequence: "7000, door" });
    expect(screen.getByRole("alert")).toBeTruthy();
    cleanup();
    await openForm({ port_knock_sequence: "7000", ssh_proxy_jump: "bastion" });
    expect(screen.getByText(/Not used with a jump host/)).toBeTruthy();
  });

  it("is there for Mosh too", async () => {
    await openForm({ protocol: "mosh" });
    expect(screen.getByLabelText("Port Knocking")).toBeTruthy();
  });
});

it("knows a knock sequence", () => {
  for (const good of ["7000", "7000 8000/udp,9000/tcp", " 1 ,65535 "]) expect(isKnockSequence(good)).toBe(true);
  for (const bad of ["", " , ", "0", "65536", "7000/sctp", "7000;8000", "-1"]) expect(isKnockSequence(bad)).toBe(false);
});
