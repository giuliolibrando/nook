import { addDroppedFolder, addDroppedPart, beginDrop, endDrop } from "./api";
import type { FileEntryDto } from "./types";

const PART_SIZE = 4 * 1024 * 1024;

export interface DroppedFiles {
  /** The files and folders at the top of what was dropped, as entries of a temporary folder. */
  entries: FileEntryDto[];
  folder: string;
  release(): Promise<void>;
}

/** Whether something is dragged from outside the app. */
export function hasFiles(e: DragEvent): boolean {
  return Array.from(e.dataTransfer?.types ?? []).includes("Files");
}

/** A file, or a folder whose files are still to be listed. */
export type Dropped = File | FileSystemEntry;

/** What a drop holds. To call before the drop event ends: after it the browser forgets the files. */
export function entriesOfDrop(e: DragEvent): Dropped[] {
  return Array.from(e.dataTransfer?.items ?? [])
    .filter((item) => item.kind === "file")
    .map((item) => {
      const entry = item.webkitGetAsEntry();
      return entry?.isDirectory ? entry : item.getAsFile();
    })
    .filter((entry): entry is Dropped => entry !== null);
}

function isFolder(entry: Dropped): entry is FileSystemDirectoryEntry {
  return "isDirectory" in entry && entry.isDirectory;
}

function fileOf(entry: Dropped): Promise<File> | File {
  if (!("isDirectory" in entry)) return entry;
  return new Promise((ok, failed) => (entry as FileSystemFileEntry).file(ok, failed));
}

async function childrenOf(folder: FileSystemDirectoryEntry): Promise<FileSystemEntry[]> {
  const reader = folder.createReader();
  const all: FileSystemEntry[] = [];
  // It gives the children in groups, until an empty one.
  for (;;) {
    const some = await new Promise<FileSystemEntry[]>((ok, failed) => reader.readEntries(ok, failed));
    if (some.length === 0) return all;
    all.push(...some);
  }
}

/**
 * Copies what was dropped to a temporary folder, from which it can be uploaded. `onProgress` is
 * called again and again, and stops the copy by throwing.
 */
export async function copyDropped(
  dropped: Dropped[],
  onProgress: (name: string) => void,
): Promise<DroppedFiles> {
  const folder = await beginDrop();
  const separator = folder.includes("\\") ? "\\" : "/";

  async function copy(entry: Dropped, path: string): Promise<number> {
    onProgress(entry.name);
    if (isFolder(entry)) {
      await addDroppedFolder(folder, path);
      for (const child of await childrenOf(entry)) {
        await copy(child, `${path}/${child.name}`);
      }
      return 0;
    }
    const file = await fileOf(entry);
    let sent = 0;
    // An empty file is sent too, to be made.
    do {
      onProgress(entry.name);
      const part = new Uint8Array(await file.slice(sent, sent + PART_SIZE).arrayBuffer());
      await addDroppedPart(folder, path, part);
      sent += PART_SIZE;
    } while (sent < file.size);
    return file.size;
  }

  try {
    const entries: FileEntryDto[] = [];
    for (const entry of dropped) {
      const size = await copy(entry, entry.name);
      entries.push({
        name: entry.name,
        path: `${folder}${separator}${entry.name}`,
        is_dir: isFolder(entry),
        is_symlink: false,
        size,
        modified: "",
        permissions: "",
      });
    }
    return { entries, folder, release: () => endDrop(folder) };
  } catch (err) {
    await endDrop(folder).catch(() => undefined);
    throw err;
  }
}
