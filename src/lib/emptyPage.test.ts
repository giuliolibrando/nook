import { describe, expect, it, vi } from "vitest";
import { reloadEmpty } from "./emptyPage";

function page(empty: boolean) {
  const kept = new Map<string, string>();
  return {
    isEmpty: vi.fn(() => empty),
    reload: vi.fn(),
    storage: {
      getItem: (key: string) => kept.get(key) ?? null,
      setItem: (key: string, value: string) => void kept.set(key, value),
      removeItem: (key: string) => void kept.delete(key),
    },
  };
}

describe("a page that stays empty", () => {
  it("is loaded again once", () => {
    vi.spyOn(console, "error").mockImplementation(() => {});
    const empty = page(true);
    reloadEmpty(empty);
    reloadEmpty(empty);
    expect(empty.reload).toHaveBeenCalledTimes(1);
    // It worked: the next time it may be tried again.
    empty.isEmpty.mockReturnValueOnce(false);
    reloadEmpty(empty);
    reloadEmpty(empty);
    expect(empty.reload).toHaveBeenCalledTimes(2);
  });

  it("is left alone when something is drawn", () => {
    const full = page(false);
    reloadEmpty(full);
    expect(full.reload).not.toHaveBeenCalled();
  });
});
