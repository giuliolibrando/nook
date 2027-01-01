import { cleanup, fireEvent, render, screen } from "@testing-library/svelte";
import { tick } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import * as api from "../lib/api";
import { dialogs } from "../lib/dialogs.svelte";
import { sessionShares } from "../lib/sessionShares.svelte";
import { store } from "../lib/stores.svelte";
import type { AppTab, SessionShare } from "../lib/types";
import ConnectionContextMenu from "./ConnectionContextMenu.svelte";
import ScreenshotPreviewModal from "./ScreenshotPreviewModal.svelte";
import SessionShareModal from "./SessionShareModal.svelte";
import SettingsView from "./SettingsView.svelte";
import TabContextMenu from "./TabContextMenu.svelte";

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
    expect(await screen.findByText(`Zoë (${viewer.address}) asks to watch "web"`)).toBeTruthy();
    await fireEvent.click(screen.getByRole("button", { name: "Let In" }));
    expect(access).toHaveBeenLastCalledWith("s-1", 7, "watch");

    sessionShares.take({ ...share, viewers: [{ ...viewer, allowed: true }] });
    await vi.waitFor(() => expect(screen.queryByText(/asks to watch/)).toBeNull());
    sessionShares.dialogTabId = "t-1";
    await fireEvent.click(await screen.findByLabelText("Zoë can type"));
    expect(access).toHaveBeenLastCalledWith("s-1", 7, "type");
    sessionShares.take({ ...share, viewers: [{ ...viewer, allowed: true, can_type: true }] });
    expect(await screen.findByText(/as if you had typed it/)).toBeTruthy();
    const canType = () => screen.getByLabelText("Zoë can type").getAttribute("aria-checked");
    expect(canType()).toBe("true");
    await fireEvent.click(screen.getByLabelText("Zoë can type"));
    expect(access).toHaveBeenLastCalledWith("s-1", 7, "watch");
    // It shows what is allowed, also while the change is not made yet.
    expect(canType()).toBe("true");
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

describe("The sharing switches of the settings", () => {
  const before = store.settings;

  afterEach(() => {
    cleanup();
    store.tabContextMenu = null;
    store.settings = before;
  });

  it.each([
    [true, true, true, ["With a Person…", "With AI"]],
    [true, true, false, ["With a Person…"]],
    [true, false, true, ["With AI"]],
    [true, false, false, null],
    [false, true, true, null],
  ])("all %s, people %s, AI %s", async (all, people, ai, shown) => {
    store.settings = { ...before, sharing_enabled: all, person_sharing_enabled: people, ai_sharing_enabled: ai };
    render(TabContextMenu);
    store.tabContextMenu = { x: 0, y: 0, tab };
    expect(await screen.findByText(/Duplicate/)).toBeTruthy();
    if (!shown) {
      expect(screen.queryByText("Share Session")).toBeNull();
      return;
    }
    await fireEvent.click(screen.getByText("Share Session"));
    for (const label of ["With a Person…", "With AI"]) {
      expect(Boolean(screen.queryByText(label)), label).toBe(shown.includes(label));
    }
  });
});

describe("Access to all connections for the assistant", () => {
  const before = store.settings;

  afterEach(() => {
    cleanup();
    vi.restoreAllMocks();
    store.settings = before;
  });

  it("is given only after a warning, and turns the other switches on and grey", async () => {
    const save = vi.spyOn(api, "saveSettings").mockImplementation(async (s) => s);
    const give = vi.spyOn(api, "setAiAllConnections").mockImplementation(async (on) => ({ ...store.settings, ai_all_connections: on }));
    const confirm = vi.spyOn(dialogs, "confirm").mockResolvedValueOnce(false).mockResolvedValue(true);
    store.settings = { ...before, sharing_enabled: true, ai_sharing_enabled: false };
    render(SettingsView);
    const button = (name: string) => screen.getByRole<HTMLButtonElement>("switch", { name });
    const state = (name: string) => [button(name).getAttribute("aria-checked"), button(name).disabled];
    const all = "Give AI access to all connections";

    await fireEvent.click(button(all));
    expect(confirm.mock.lastCall?.[0]).toMatchObject({ danger: true });
    await tick();
    expect(give).not.toHaveBeenCalled();
    expect(state(all)).toEqual(["false", false]);

    await fireEvent.click(button(all));
    await vi.waitFor(() => expect(state(all)).toEqual(["true", false]));
    expect(state("Allow sharing")).toEqual(["true", true]);
    expect(state("Share with AI (MCP)")).toEqual(["true", true]);
    // What they were is kept, and comes back.
    expect(store.settings.ai_sharing_enabled).toBe(false);
    expect(save).not.toHaveBeenCalled();

    await fireEvent.click(button(all));
    await vi.waitFor(() => expect(state("Share with AI (MCP)")).toEqual(["false", false]));
    expect(confirm).toHaveBeenCalledTimes(2);

    // It ends also when that cannot be saved, and the switch says so.
    await fireEvent.click(button(all));
    await vi.waitFor(() => expect(state(all)).toEqual(["true", false]));
    give.mockRejectedValue(new Error("disk full"));
    await fireEvent.click(button(all));
    await vi.waitFor(() => expect(state(all)).toEqual(["false", false]));
    expect(store.toast?.message).toMatch(/could not be saved.*disk full/);
  });
});

describe("Sharing with people while assistants have access to everything", () => {
  const before = store.settings;

  it("stays off until the user turns it on", async () => {
    const save = vi.spyOn(api, "saveSettings").mockImplementation(async (s) => s);
    store.settings = { ...before, sharing_enabled: false, person_sharing_enabled: true, ai_all_connections: true };
    expect(store.sharesWithPeople).toBe(false);
    render(SettingsView);
    const people = screen.getByRole("switch", { name: "Share with people" });
    expect(people.getAttribute("aria-checked")).toBe("false");
    await fireEvent.click(people);
    await vi.waitFor(() => expect(store.sharesWithPeople).toBe(true));
    expect(save).toHaveBeenCalledTimes(1);
    cleanup();
    vi.restoreAllMocks();
    store.settings = before;
  });
});

describe("The menu of a connection", () => {
  it("shares its terminal with the same entries as the menu of the tab", async () => {
    const conn = { id: "c-1", name: "web", host: "192.0.2.9", port: 22, protocol: "ssh", tags: [] } as never;
    const own = { ...tab, connectionId: "c-1" };
    const before = store.settings;
    store.settings = { ...before, sharing_enabled: true, person_sharing_enabled: true, ai_sharing_enabled: true };
    store.tabs = [own];
    const entries = async (Menu: typeof TabContextMenu, open: () => void): Promise<string> => {
      render(Menu);
      open();
      await fireEvent.click(await screen.findByText("Share Session"));
      const text = document.querySelector(".ctx-submenu")?.textContent ?? "";
      cleanup();
      return text;
    };
    const ofTab = await entries(TabContextMenu, () => (store.tabContextMenu = { x: 0, y: 0, tab: own }));
    store.tabContextMenu = null;
    const ofConnection = await entries(ConnectionContextMenu, () => (store.contextMenu = { x: 0, y: 0, connection: conn }));
    expect(ofTab).toContain("With AI");
    expect(ofConnection).toBe(ofTab);
    store.contextMenu = null;
    store.settings = before;
    store.tabs = [];
  });
});

describe("The rules of an administrator", () => {
  const before = store.settings;

  afterEach(() => {
    cleanup();
    store.tabContextMenu = null;
    store.settings = before;
  });

  it("lock what they decide in the settings", () => {
    const { container, unmount } = render(SettingsView);
    expect(container.textContent).not.toContain("Managed by your organization");
    unmount();
    store.settings = { ...before, sharing_enabled: false, policy: { ...before.policy, managed: ["sharing_enabled"] } };
    render(SettingsView);
    expect(screen.getAllByText("Managed by your organization")).toHaveLength(1);
    expect(screen.getByRole<HTMLButtonElement>("switch", { name: "Allow sharing" }).disabled).toBe(true);
    expect(screen.getByRole<HTMLButtonElement>("switch", { name: "Compact interface" }).disabled).toBe(false);
  });

  it("take the recording out of the menu, but let one end", async () => {
    store.settings = { ...before, policy: { ...before.policy, recording: false } };
    render(TabContextMenu);
    store.tabContextMenu = { x: 0, y: 0, tab };
    expect(await screen.findByText(/Duplicate/)).toBeTruthy();
    await fireEvent.click(screen.getByText("Session & Output"));
    expect(screen.queryByText("Start Recording")).toBeNull();
    expect(screen.queryByText("Add Exit Codes to Recordings")).toBeNull();
    store.tabContextMenu = { x: 0, y: 0, tab: { ...tab, recording: true } };
    await tick();
    if (!screen.queryByText("Stop Recording")) await fireEvent.click(screen.getByText("Session & Output"));
    expect(await screen.findByText("Stop Recording")).toBeTruthy();
    expect(screen.getByText("Add Exit Codes to Recordings")).toBeTruthy();
  });
});

describe("The preview of a screenshot", () => {
  afterEach(() => {
    cleanup();
    store.screenshotPreview = null;
    vi.restoreAllMocks();
  });

  it("copies the picture and stays, or deletes it and closes", async () => {
    const copy = vi.spyOn(api, "copyScreenshot").mockResolvedValue();
    const remove = vi.spyOn(api, "deleteScreenshot").mockResolvedValue();
    store.screenshotPreview = { path: "/tmp/a.png", dataUrl: "data:image/png;base64,AA==" };
    render(ScreenshotPreviewModal);
    await fireEvent.click(screen.getByRole("button", { name: "Copy to Clipboard" }));
    await vi.waitFor(() => expect(store.toast?.message).toBe("Screenshot copied"));
    expect(copy).toHaveBeenCalledWith("/tmp/a.png");
    await fireEvent.click(screen.getByRole("button", { name: "Delete" }));
    await vi.waitFor(() => expect(store.screenshotPreview).toBeNull());
    expect(remove).toHaveBeenCalledWith("/tmp/a.png");
  });

  it("keeps the picture and closes with Save", async () => {
    const remove = vi.spyOn(api, "deleteScreenshot").mockResolvedValue();
    store.screenshotPreview = { path: "/tmp/a.png", dataUrl: "data:image/png;base64,AA==" };
    render(ScreenshotPreviewModal);
    await fireEvent.click(screen.getByRole("button", { name: "Save" }));
    expect(store.screenshotPreview).toBeNull();
    expect(remove).not.toHaveBeenCalled();
  });
});
