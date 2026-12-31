import { expect, it } from "vitest";
import { progressPercent } from "./transfer";

it("counts the bytes of a file, and the files too when there are many", () => {
  const at = (files_done: number, files_total: number, bytes_done: number, bytes_total: number): number =>
    progressPercent({ files_done, files_total, bytes_done, bytes_total, current: "", rate: "" });
  expect(at(0, 1, 50, 100)).toBe(50);
  expect([at(0, 1, 0, 0), at(1, 1, 0, 0), at(0, 0, 0, 0)]).toEqual([0, 100, 100]);
  expect(at(100, 10_000, 1, 1)).toBe(1);
  expect(at(10, 11, 0, 100_000_000)).toBe(0);
  expect(at(2, 2, 300, 200)).toBe(100);
});
