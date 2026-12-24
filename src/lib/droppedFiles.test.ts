import { beforeEach, describe, expect, it, vi } from "vitest";

const api = vi.hoisted(() => ({
  beginDrop: vi.fn(),
  addDroppedFolder: vi.fn(),
  addDroppedPart: vi.fn(),
  endDrop: vi.fn(),
}));
vi.mock("./api", () => api);

import { copyDropped } from "./droppedFiles";

const file = (name: string, content: Uint8Array) =>
  ({
    name,
    isDirectory: false,
    file: (ok: (f: unknown) => void) =>
      ok({
        size: content.length,
        slice: (from: number, to: number) => ({
          arrayBuffer: () => Promise.resolve(content.slice(from, to).buffer),
        }),
      }),
  }) as unknown as FileSystemEntry;

/** Gives its children one at a time, as a browser may do. */
const folder = (name: string, children: FileSystemEntry[]) =>
  ({
    name,
    isDirectory: true,
    createReader: () => {
      const left = [...children];
      return { readEntries: (ok: (e: FileSystemEntry[]) => void) => ok(left.splice(0, 1)) };
    },
  }) as unknown as FileSystemEntry;

describe("files dropped from the file manager", () => {
  beforeEach(() => {
    vi.resetAllMocks();
    api.beginDrop.mockResolvedValue("/tmp/drop");
    api.endDrop.mockResolvedValue(undefined);
  });

  it("copies files of any size and whole folders", async () => {
    const big = new Uint8Array(4 * 1024 * 1024 + 3).fill(7);
    const copied = await copyDropped(
      [file("big.iso", big), folder("site", [file("a b.txt", new Uint8Array([1])), file("empty", new Uint8Array())])],
      () => undefined,
    );
    const parts = api.addDroppedPart.mock.calls.map(([, path, part]) => [path, part.length]);
    expect(parts).toEqual([
      ["big.iso", 4 * 1024 * 1024],
      ["big.iso", 3],
      ["site/a b.txt", 1],
      ["site/empty", 0],
    ]);
    expect(api.addDroppedFolder.mock.calls).toEqual([["/tmp/drop", "site"]]);
    expect(copied.entries.map(({ path, is_dir, size }) => ({ path, is_dir, size }))).toEqual([
      { path: "/tmp/drop/big.iso", is_dir: false, size: big.length },
      { path: "/tmp/drop/site", is_dir: true, size: 0 },
    ]);
    expect(api.endDrop).not.toHaveBeenCalled();
    await copied.release();
    expect(api.endDrop).toHaveBeenCalledWith("/tmp/drop");
  });

  it("removes the copy when a file cannot be read", async () => {
    api.addDroppedPart.mockRejectedValue(new Error("disk full"));
    await expect(copyDropped([file("a", new Uint8Array([1]))], () => undefined)).rejects.toThrow("disk full");
    expect(api.endDrop).toHaveBeenCalledWith("/tmp/drop");
  });
});
