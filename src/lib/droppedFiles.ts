import { addDroppedFolder, addDroppedPart, beginDrop, endDrop } from "./api";
import type { FileEntryDto } from "./types";

const PART_SIZE = 4 * 1024 * 1024;

export interface DroppedFiles {
  /** The files and folders at the top of what was dropped, as entries of a temporary folder. */
  entries: FileEntryDto[];
  release(): Promise<void>;
}

/** Whether something is dragged from outside the app. */
export function hasFiles(e: DragEvent): boolean {
  return Array.from(e.dataTransfer?.types ?? []).includes("Files");
}

/** What a drop holds. To call before the drop event ends: after it the browser forgets the files. */
export function entriesOfDrop(e: DragEvent): FileSystemEntry[] {
  return Array.from(e.dataTransfer?.items ?? [])
    .filter((item) => item.kind === "file")
    .map((item) => item.webkitGetAsEntry())
    .filter((entry): entry is FileSystemEntry => entry !== null);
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

/** Copies what was dropped to a temporary folder, from which it can be uploaded. */
export async function copyDropped(
  dropped: FileSystemEntry[],
  onProgress: (name: string) => void,
): Promise<DroppedFiles> {
  const folder = await beginDrop();
  const separator = folder.includes("\\") ? "\\" : "/";

  async function copy(entry: FileSystemEntry, path: string): Promise<number> {
    onProgress(entry.name);
    if (entry.isDirectory) {
      await addDroppedFolder(folder, path);
      for (const child of await childrenOf(entry as FileSystemDirectoryEntry)) {
        await copy(child, `${path}/${child.name}`);
      }
      return 0;
    }
    const file = await new Promise<File>((ok, failed) => (entry as FileSystemFileEntry).file(ok, failed));
    let sent = 0;
    // An empty file is sent too, to be made.
    do {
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
        is_dir: entry.isDirectory,
        is_symlink: false,
        size,
        modified: "",
        permissions: "",
      });
    }
    return { entries, release: () => endDrop(folder) };
  } catch (err) {
    await endDrop(folder).catch(() => undefined);
    throw err;
  }
}
