import { cleanup, fireEvent, render, screen } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import * as api from "../lib/api";
import { sessionShares } from "../lib/sessionShares.svelte";
import { store } from "../lib/stores.svelte";
import type { AppTab, SessionShare } from "../lib/types";
import SessionShareModal from "./SessionShareModal.svelte";

const tab: AppTab = { id: "t-1", kind: "terminal", title: "web", status: "connected", sessionId: "s-1" };
const share: SessionShare = {
  session_id: "s-1",
  title: "web",
  url: "https://10.0.0.5:8123/#secret",
  fingerprint: "AB:CD",
  viewers: [],
  ended: false,
};
const viewer = { id: 7, name: "Zoë", address: "10.0.0.9", allowed: false, can_type: false };

describe("Sharing a terminal with a person", () => {
  beforeEach(() => {
    store.tabs = [{ ...tab }];
    vi.spyOn(api, "shareAddresses").mockResolvedValue([
      { address: "10.0.0.5", interface: "en0" },
      { address: "10.8.0.2", interface: "utun3" },
    ]);
  });

  afterEach(() => {
    cleanup();
    sessionShares.take({ ...share, ended: true });
    sessionShares.dialogTabId = null;
    store.tabs = [];
    vi.restoreAllMocks();
  });

  it("creates an encrypted link without the earlier output, unless asked otherwise", async () => {
    const start = vi.spyOn(api, "startSessionShare").mockResolvedValue(share);
    vi.spyOn(store, "terminalScreen").mockReturnValue("now");
    sessionShares.dialogTabId = "t-1";
    render(SessionShareModal);
    await vi.waitFor(() => expect(screen.getByRole("combobox")).toHaveProperty("value", "10.0.0.5"));
    await fireEvent.click(screen.getByRole("button", { name: "Create Link" }));
    expect(start).toHaveBeenLastCalledWith("s-1", { title: "web", address: "10.0.0.5", encrypted: true, screen: "now" });

    await fireEvent.click(screen.getByLabelText("Encrypt the connection"));
    await fireEvent.click(screen.getByLabelText("Show earlier output too"));
    await fireEvent.click(screen.getByRole("button", { name: "Create Link" }));
    expect(start).toHaveBeenLastCalledWith("s-1", { title: "web", address: "10.0.0.5", encrypted: false, screen: null });

    sessionShares.take(share);
    expect(await screen.findByDisplayValue(share.url)).toBeTruthy();
    expect(screen.getByText("AB:CD")).toBeTruthy();
  });

  it("asks about each viewer, only in the window that has the terminal", async () => {
    const access = vi.spyOn(api, "setViewerAccess").mockResolvedValue(undefined);
    render(SessionShareModal);
    sessionShares.take({ ...share, viewers: [viewer] });
    expect(await screen.findByText('Zoë asks to watch "web"')).toBeTruthy();
    await fireEvent.click(screen.getByRole("button", { name: "Let In" }));
    expect(access).toHaveBeenLastCalledWith("s-1", 7, "watch");

    sessionShares.take({ ...share, viewers: [{ ...viewer, allowed: true }] });
    await vi.waitFor(() => expect(screen.queryByText(/asks to watch/)).toBeNull());
    sessionShares.dialogTabId = "t-1";
    await fireEvent.click(await screen.findByLabelText("Zoë can type"));
    expect(access).toHaveBeenLastCalledWith("s-1", 7, "type");
    sessionShares.take({ ...share, viewers: [{ ...viewer, allowed: true, can_type: true }] });
    expect(await screen.findByText(/as if you had typed it/)).toBeTruthy();
    await fireEvent.click(screen.getByLabelText("Zoë can type"));
    expect(access).toHaveBeenLastCalledWith("s-1", 7, "watch");
    await fireEvent.click(screen.getByRole("button", { name: "Remove" }));
    expect(access).toHaveBeenLastCalledWith("s-1", 7, "none");

    store.tabs = [];
    sessionShares.take({ ...share, viewers: [viewer] });
    expect(sessionShares.requests).toEqual([]);
  });

  it("is over when the session ends", () => {
    sessionShares.take(share);
    expect(sessionShares.of(tab)).toBeTruthy();
    sessionShares.take({ ...share, ended: true });
    expect(sessionShares.of(tab)).toBeUndefined();
  });
});
