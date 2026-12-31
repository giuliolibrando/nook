import { expect, it } from "vitest";
import { seenOn } from "./contrast";

it("keeps a color that can be seen and replaces one that cannot", () => {
  expect(seenOn("#ffffff", "#333333", "#e4e4e7")).toBe("#333333");
  expect(seenOn("#300000", "#333333", "#e4e4e7", "#18181b")).toBe("#e4e4e7");
  expect(seenOn("#111113", "#ff5200", "#e4e4e7")).toBe("#ff5200");
  expect(seenOn("#777777", "#808080", "#888888")).toBe("#888888");
  expect(seenOn("black", "#333333", "#ffffff")).toBe("#333333");
});
