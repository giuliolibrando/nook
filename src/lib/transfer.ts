import { dialogs } from "./dialogs.svelte";
import { tr, trn } from "./i18n.svelte";
import type { FileEntryDto, SftpTransferProgressDto } from "./types";

const MAX_LISTED_CONFLICTS = 12;

export function formatSize(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  if (bytes < 1024 * 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
  return `${(bytes / (1024 * 1024 * 1024)).toFixed(2)} GB`;
}

/** What opening and closing a file costs, as bytes: many small ones take time too. */
const FILE_COST = 32 * 1024;

export function progressPercent(p: SftpTransferProgressDto): number {
  const fileCost = p.files_total > 1 || p.bytes_total === 0 ? FILE_COST : 0;
  const total = p.bytes_total + p.files_total * fileCost;
  if (total === 0) return 100;
  return Math.min(100, Math.floor(((p.bytes_done + p.files_done * fileCost) / total) * 100));
}

/** Such as “File 2 of 5 · 1.0 MB of 8.0 MB · 2.1MB/s”. */
export function progressStatus(p: SftpTransferProgressDto): string {
  const parts = [
    tr("{done} of {total}", { done: formatSize(Math.min(p.bytes_done, p.bytes_total)), total: formatSize(p.bytes_total) }),
  ];
  if (p.files_total > 1) {
    parts.unshift(tr("File {done} of {files_total}", { done: Math.min(p.files_done + 1, p.files_total), files_total: p.files_total }));
  }
  if (p.rate) parts.push(p.rate);
  return parts.join(" · ");
}

export function confirmOverwrite(paths: string[], where: string): Promise<boolean> {
  const one = paths.length === 1;
  const listed = paths.slice(0, MAX_LISTED_CONFLICTS);
  if (paths.length > listed.length) listed.push(tr("and {count} more", { count: paths.length - listed.length }));
  return dialogs.confirm({
    title: one ? tr("Overwrite the existing item?") : tr("Overwrite {count} existing items?", { count: paths.length }),
    message: one
      ? tr("This is already {where}. Files are replaced; folders keep what else they hold.", { where })
      : tr("These are already {where}. Files are replaced; folders keep what else they hold.", { where }),
    detail: listed.join("\n"),
    confirmLabel: tr("Overwrite"),
    danger: true,
  });
}

/** What a finished upload says. */
export function skippedNote(skipped: number): string {
  return skipped
    ? ` ${trn(skipped, "Skipped {n} link or special file.", "Skipped {n} links or special files.")}`
    : "";
}

export function describeNames(names: string[]): string {
  return names.length === 1 ? `"${names[0]}"` : trn(names.length, "{n} item", "{n} items");
}

/** Whether an entry is opened and copied as a folder. Only deleting tells a link from its folder. */
export function actsAsFolder(entry: FileEntryDto): boolean {
  return entry.is_dir || entry.links_to_folder === true;
}
