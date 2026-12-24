import { describe, expect, it } from "vitest";
import { nextStart, splitChannels } from "./remoteAudio";

describe("the sound of a remote desktop", () => {
  it("keeps left and right apart", () => {
    const [left, right] = splitChannels(new Int16Array([16384, -32768, 0, 8192]), 2);
    expect([...left]).toEqual([0.5, 0]);
    expect([...right]).toEqual([-1, 0.25]);
  });

  it("plays the pieces one after the other, and drops what would be late", () => {
    expect(nextStart(10, 0)).toBeCloseTo(10.08);
    expect(nextStart(10, 10.2)).toBe(10.2);
    expect(nextStart(10, 11)).toBeNull();
  });
});
