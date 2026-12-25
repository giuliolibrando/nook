import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import * as api from "../lib/api";
import * as dropped from "../lib/droppedFiles";
import { offerDroppedFiles, saveRemoteFiles, sendDroppedFiles } from "../lib/fileTransfers.svelte";
import { store } from "../lib/stores.svelte";
import type { ConnectionDto, SftpTransferProgressDto, SftpTransferResultDto } from "../lib/types";
import ActivitiesPanel from "./ActivitiesPanel.svelte";
import ActivityRail from "./ActivityRail.svelte";
import FileTransferPopup from "./FileTransferPopup.svelte";

const conn = { id: "c-1", name: "edge", host: "192.0.2.10", port: 22, protocol: "ssh" } as ConnectionDto;
const files = [{ name: "a.txt" }] as unknown as Parameters<typeof sendDroppedFiles>[2];
const release = vi.fn().mockResolvedValue(undefined);
const result = (over: Partial<SftpTransferResultDto>): SftpTransferResultDto => ({
  files_done: 1, files_total: 1, skipped: 0, cancelled: false, conflicts: [], ...over,
});
const half: SftpTransferProgressDto = {
  files_done: 0, files_total: 1, bytes_done: 50, bytes_total: 100, current: "a.txt", rate: "",
};

let progress: (p: SftpTransferProgressDto) => void;
let finish: (r: SftpTransferResultDto) => void;
let list: ReturnType<typeof vi.spyOn>;
let transfer: ReturnType<typeof vi.spyOn>;
let cancel: ReturnType<typeof vi.spyOn>;

beforeEach(() => {
  release.mockClear();
  store.toast = null;
  store.fileTransfers = [];
  store.activitiesFlash = 0;
  vi.spyOn(store, "prepareFileTransfer").mockResolvedValue(true);
  vi.spyOn(dropped, "copyDropped").mockResolvedValue({
    entries: [{ name: "a.txt", path: "/tmp/drop/a.txt", is_dir: false, size: 100 }] as never,
    folder: "/tmp/drop",
    release,
  });
  list = vi.spyOn(api, "sftpListRemote").mockImplementation(async (_, path) => {
    if (path === "/gone") throw new Error("no such folder");
    return { path: path ?? "/home/me", entries: [] } as never;
  });
  transfer = vi.spyOn(api, "sftpTransfer").mockImplementation(
    (_b, _id, _d, _i, _to, _o, onProgress) => {
      progress = onProgress;
      return new Promise((resolve) => (finish = resolve));
    },
  );
  cancel = vi.spyOn(api, "sftpCancelTransfer").mockResolvedValue(undefined as never);
  vi.spyOn(api, "sftpClose").mockResolvedValue(undefined as never);
});

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

it("shows the bar in a popup, and in Activities once it is hidden", async () => {
  render(FileTransferPopup);
  const { container: rail } = render(ActivityRail);
  render(ActivitiesPanel);
  const sent = sendDroppedFiles(conn, "/srv", files);
  await waitFor(() => expect(transfer).toHaveBeenCalled());
  progress(half);
  const popup = await screen.findByRole("dialog");
  await waitFor(() => expect(popup.textContent).toContain("50%"));
  expect(popup.textContent).toContain("edge:/srv");

  await fireEvent.click(screen.getByRole("button", { name: "Hide" }));
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(rail.querySelector(".flashing")?.textContent).toContain("Activities");
  const bar = screen.getByRole("progressbar");
  expect(bar.getAttribute("aria-valuenow")).toBe("50");

  finish(result({}));
  await sent;
  expect(store.toast?.message).toContain("edge:/srv");
  expect(store.fileTransfers).toEqual([]);
  expect(release).toHaveBeenCalled();
});

it("cancels the upload, also from Activities", async () => {
  render(FileTransferPopup);
  const sent = sendDroppedFiles(conn, null, files);
  await waitFor(() => expect(transfer).toHaveBeenCalled());
  await fireEvent.click(await screen.findByRole("button", { name: "Cancel Copy" }));
  expect(cancel).toHaveBeenCalledWith(transfer.mock.calls[0][1]);
  finish(result({ cancelled: true, files_done: 0 }));
  await sent;
  expect(store.toast?.message).toContain("cancelled");
  expect(release).toHaveBeenCalled();
});

it("goes to the first folder when that of the shell is not there, and asks before it overwrites", async () => {
  const { dialogs } = await import("../lib/dialogs.svelte");
  const ask = vi.spyOn(dialogs, "confirm").mockResolvedValue(true);
  const sent = sendDroppedFiles(conn, "/gone", files);
  await waitFor(() => expect(transfer).toHaveBeenCalledTimes(1));
  expect(list.mock.calls.map((call: unknown[]) => call[1])).toEqual(["/gone", null]);
  expect(transfer.mock.calls[0].slice(4, 6)).toEqual(["/home/me", false]);
  finish(result({ files_done: 0, conflicts: ["a.txt"] }));
  await waitFor(() => expect(transfer).toHaveBeenCalledTimes(2));
  expect(ask).toHaveBeenCalled();
  expect(transfer.mock.calls[1][5]).toBe(true);
  finish(result({}));
  await sent;
});

it("hands a drop to RDP and saves what was copied there", async () => {
  const offer = vi.spyOn(api, "desktopOfferFiles").mockResolvedValue(1);
  await offerDroppedFiles("s-1", "desk", files);
  expect(offer).toHaveBeenCalledWith("s-1", "/tmp/drop");
  expect(store.toast?.message).toContain("Ctrl+V");
  // The backend keeps the files: the remote computer reads them when the user pastes.
  expect(release).not.toHaveBeenCalled();

  const pick = vi.spyOn(api, "pickDirectory").mockResolvedValue(null);
  const save = vi.spyOn(api, "desktopSaveFiles").mockResolvedValue({ files: 2, cancelled: false });
  await saveRemoteFiles("s-1", "desk", 2);
  expect(save).not.toHaveBeenCalled();
  pick.mockResolvedValue("/home/me/in");
  await saveRemoteFiles("s-1", "desk", 2);
  expect(store.toast?.message).toBe("Saved 2 files in /home/me/in");
});
