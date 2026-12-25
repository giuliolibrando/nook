import {
  desktopCancelSave,
  desktopOfferFiles,
  desktopSaveFiles,
  pickDirectory,
  sftpCancelTransfer,
  sftpClose,
  sftpListRemote,
  sftpTransfer,
} from "./api";
import { copyDropped, type Dropped, type DroppedFiles } from "./droppedFiles";
import { tr, trn } from "./i18n.svelte";
import { store } from "./stores.svelte";
import { confirmOverwrite, describeNames, progressPercent, progressStatus, skippedNote } from "./transfer";
import type { ConnectionDto, SftpTransferResultDto } from "./types";

/** A copy of files that goes on outside a file browser: in its popup, then in Activities. */
export interface FileTransfer {
  id: string;
  title: string;
  /** Where the files go. */
  destination: string;
  status: string;
  /** `null` until it is known. */
  percent: number | null;
  /** The user sent the popup away. */
  hidden: boolean;
  cancelling: boolean;
}

class Cancelled extends Error {}

const cancels = new Map<string, () => void>();

/** Shows a copy while `run` makes it. `onCancel` stops the part of it that is running. */
export async function withTransfer(
  title: string,
  destination: string,
  run: (transfer: FileTransfer, stopIfCancelled: () => void) => Promise<void>,
  onCancel: (transfer: FileTransfer) => void,
): Promise<void> {
  const id = crypto.randomUUID();
  store.fileTransfers.push({
    id,
    title,
    destination,
    status: tr("Preparing…"),
    percent: null,
    hidden: false,
    cancelling: false,
  });
  const transfer = store.fileTransfers[store.fileTransfers.length - 1];
  cancels.set(id, () => onCancel(transfer));
  try {
    await run(transfer, () => {
      if (transfer.cancelling) throw new Cancelled();
    });
  } catch (err) {
    if (err instanceof Cancelled) store.showToast(tr("Copy cancelled: {title}", { title }));
    else store.showToast(err instanceof Error ? err.message : String(err), "error");
  } finally {
    cancels.delete(id);
    store.fileTransfers = store.fileTransfers.filter((t) => t.id !== id);
  }
}

export function cancelFileTransfer(transfer: FileTransfer): void {
  transfer.cancelling = true;
  transfer.status = tr("Cancelling…");
  cancels.get(transfer.id)?.();
}

/** Leaves the copy to Activities, and shows where that is. */
export function hideFileTransfer(transfer: FileTransfer): void {
  transfer.hidden = true;
  store.activitiesFlash += 1;
}

async function readDropped(
  dropped: Dropped[],
  transfer: FileTransfer,
  stopIfCancelled: () => void,
): Promise<DroppedFiles> {
  try {
    return await copyDropped(dropped, (name) => {
      stopIfCancelled();
      transfer.status = tr("Reading {name}…", { name });
    });
  } catch (err) {
    if (err instanceof Cancelled) throw err;
    const error = err instanceof Error ? err.message : String(err);
    throw new Error(tr("Could not read the dropped files: {error}", { error }));
  }
}

/**
 * Puts files that were dropped on an RDP session on the clipboard of its computer, where the user
 * pastes them: RDP cannot drop them at a place.
 */
export function offerDroppedFiles(sessionId: string, computer: string, dropped: Dropped[]): Promise<void> {
  const what = describeNames(dropped.map((entry) => entry.name));
  return withTransfer(
    tr("Sending {what}", { what }),
    computer,
    async (transfer, stopIfCancelled) => {
      const copied = await readDropped(dropped, transfer, stopIfCancelled);
      if (transfer.cancelling) {
        await copied.release().catch(() => undefined);
        stopIfCancelled();
      }
      await desktopOfferFiles(sessionId, copied.folder);
      store.showToast(tr("{what} ready: open a folder on the remote computer and paste with Ctrl+V", { what }));
    },
    () => undefined,
  );
}

/** Saves the files that were copied on the computer of an RDP session into a folder of this one. */
export async function saveRemoteFiles(sessionId: string, computer: string, count: number): Promise<void> {
  let folder: string | null;
  try {
    folder = await pickDirectory(tr("Choose where to save the files"));
  } catch (err) {
    store.showToast(err instanceof Error ? err.message : String(err), "error");
    return;
  }
  if (!folder) return;
  const destination = folder;
  await withTransfer(
    trn(count, "Saving {n} file from {computer}", "Saving {n} files from {computer}", { computer }),
    destination,
    async (transfer) => {
      const saved = await desktopSaveFiles(sessionId, destination, (progress) => {
        if (transfer.cancelling) return void desktopCancelSave(sessionId);
        transfer.percent = progressPercent(progress);
        transfer.status = progressStatus(progress);
      });
      store.showToast(
        saved.cancelled
          ? tr("Download cancelled. {done} of {total} files copied.", { done: saved.files, total: count })
          : trn(saved.files, "Saved {n} file in {folder}", "Saved {n} files in {folder}", { folder: destination }),
      );
    },
    () => void desktopCancelSave(sessionId).catch(() => undefined),
  );
}

/**
 * Sends files that were dropped on the terminal of a connection to its server, over SFTP: into
 * `folder`, where the shell seems to be, or the first folder of the connection.
 */
export function sendDroppedFiles(conn: ConnectionDto, folder: string | null, dropped: Dropped[]): Promise<void> {
  const what = describeNames(dropped.map((entry) => entry.name));
  const browser = { browserId: crypto.randomUUID(), connectionId: conn.id };
  let running: string | null = null;

  return withTransfer(
    tr("Sending {what}", { what }),
    conn.name,
    async (transfer, stopIfCancelled) => {
      if (!(await store.prepareFileTransfer(conn))) return;
      stopIfCancelled();
      const copied = await readDropped(dropped, transfer, stopIfCancelled);
      try {
        stopIfCancelled();
        transfer.status = tr("Connecting…");
        // What the shell shows may not be a folder that SFTP finds.
        const shown = folder ? await sftpListRemote(browser, folder).catch(() => null) : null;
        stopIfCancelled();
        const { path } = shown ?? (await sftpListRemote(browser, null));
        stopIfCancelled();
        transfer.destination = `${conn.name}:${path}`;

        const items = copied.entries.map(({ path, is_dir, size }) => ({ path, is_dir, size }));
        const send = async (overwrite: boolean): Promise<SftpTransferResultDto> => {
          const id = crypto.randomUUID();
          running = id;
          try {
            return await sftpTransfer(browser, id, "upload", items, path, overwrite, (progress) => {
              if (running !== id) return;
              // It may have been cancelled before it started.
              if (transfer.cancelling) return void sftpCancelTransfer(id);
              transfer.percent = progressPercent(progress);
              transfer.status = progressStatus(progress);
            });
          } finally {
            running = null;
          }
        };
        let result = await send(false);
        if (result.conflicts.length > 0) {
          stopIfCancelled();
          if (!(await confirmOverwrite(result.conflicts, tr("on the remote server")))) return;
          stopIfCancelled();
          result = await send(true);
        }
        store.showToast(
          result.cancelled
            ? tr("Upload cancelled. {done} of {total} files copied.", { done: result.files_done, total: result.files_total })
            : tr("Uploaded {what} to {destDir}.", { what, destDir: transfer.destination }) + skippedNote(result.skipped),
        );
      } finally {
        await copied.release().catch(() => undefined);
        void sftpClose(browser.browserId).catch(() => undefined);
      }
    },
    () => {
      if (running) void sftpCancelTransfer(running);
    },
  );
}
