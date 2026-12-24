import { describe, expect, it } from "vitest";
import { NO_SELECTION, selectionAfterClick } from "./sftpSelection";

const shown = ["a", "b", "c", "d", "e"];
const plain = { toggle: false, range: false };
const toggle = { toggle: true, range: false };
const range = { toggle: false, range: true };

describe("selectionAfterClick", () => {
  it("selects one row with a plain click", () => {
    const many = { paths: ["a", "b"], anchor: "b" };
    expect(selectionAfterClick(many, shown, "d", plain)).toEqual({ paths: ["d"], anchor: "d" });
  });

  it("adds and removes rows with the toggle key", () => {
    const one = selectionAfterClick(NO_SELECTION, shown, "b", toggle);
    const two = selectionAfterClick(one, shown, "d", toggle);
    expect(two.paths).toEqual(["b", "d"]);
    expect(selectionAfterClick(two, shown, "b", toggle).paths).toEqual(["d"]);
  });

  it("extends from the anchor in both directions", () => {
    const start = selectionAfterClick(NO_SELECTION, shown, "c", plain);
    const down = selectionAfterClick(start, shown, "e", range);
    expect(down.paths).toEqual(["c", "d", "e"]);
    expect(selectionAfterClick(down, shown, "a", range).paths).toEqual(["a", "b", "c"]);
  });

  it("starts anew when the anchor is not shown any more", () => {
    const gone = { paths: ["x"], anchor: "x" };
    expect(selectionAfterClick(gone, shown, "c", range)).toEqual({ paths: ["c"], anchor: "c" });
  });
});
