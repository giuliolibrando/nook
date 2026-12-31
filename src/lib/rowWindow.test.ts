import { expect, it } from "vitest";
import { rowWindow } from "./rowWindow";

it("draws a short list whole", () => {
  expect(rowWindow(200, 30, 900, 300)).toEqual({ from: 0, to: 200, above: 0, total: 0 });
});

it("draws of a long list the rows in view, and keeps its height", () => {
  for (const scrollTop of [0, 5, 3000, 150_015, 299_700, 400_000]) {
    const { from, to, above, total } = rowWindow(10_000, 30, scrollTop, 300);
    expect([above, total]).toEqual([from * 30, 300_000]);
    const top = Math.min(scrollTop, 300_000 - 300) / 30;
    expect(from).toBeLessThanOrEqual(top);
    expect(to).toBeGreaterThanOrEqual(top + 10);
    expect(to - from).toBeLessThanOrEqual(90);
  }
});
