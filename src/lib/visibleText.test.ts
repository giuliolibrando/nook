import { describe, expect, it } from "vitest";
import { visibleText } from "./visibleText";

describe("visibleText", () => {
  it("shows each command on its line and each Enter", () => {
    expect(visibleText("ls\rrm x\r", true)).toBe("ls⏎\nrm x⏎");
    expect(visibleText("ls\r\nrm x\n")).toBe("ls\nrm x");
    expect(visibleText("ls", true)).toBe("ls");
  });

  it("shows what has no width, turns the text around or controls the terminal", () => {
    expect(visibleText("a\u202eb\u200bc\u001b[2K\td")).toBe("a<U+202E>b<U+200B>c<U+001B>[2K\td");
  });
});
