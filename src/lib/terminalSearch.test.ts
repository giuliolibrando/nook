import { Terminal } from "@xterm/xterm";
import { describe, expect, it } from "vitest";
import { findInTerminal, nextMatch } from "./terminalSearch";

async function terminal(text: string, cols = 20): Promise<Terminal> {
  const term = new Terminal({ cols, rows: 5, scrollback: 100 });
  await new Promise<void>((done) => term.write(text, done));
  return term;
}

describe("search in the terminal", () => {
  it("finds every match, also above the screen", async () => {
    const term = await terminal(`error one\r\n${"\r\n".repeat(20)}an Error, error`);
    expect(findInTerminal(term.buffer.active, "error", false)).toEqual([
      { row: 0, col: 0, length: 5 },
      { row: 21, col: 3, length: 5 },
      { row: 21, col: 10, length: 5 },
    ]);
    expect(findInTerminal(term.buffer.active, "Error", true)).toHaveLength(1);
    expect(findInTerminal(term.buffer.active, "", false)).toEqual([]);
  });

  it("finds a text that goes on in the next row", async () => {
    const term = await terminal("0123456789abcdef", 10);
    expect(findInTerminal(term.buffer.active, "89ab", false)).toEqual([
      { row: 0, col: 8, length: 4 },
    ]);
  });

  it("counts the cells of wide and combined characters", async () => {
    const term = await terminal("漢字 e\u0301 ok");
    expect(findInTerminal(term.buffer.active, "ok", false)).toEqual([
      { row: 0, col: 7, length: 2 },
    ]);
    expect(findInTerminal(term.buffer.active, "字", false)).toEqual([
      { row: 0, col: 2, length: 2 },
    ]);
  });

  it("goes round at both ends and starts from the newest", () => {
    const matches = [1, 5, 9].map((row) => ({ row, col: 0, length: 1 }));
    expect(nextMatch([], null, "next")).toBe(-1);
    expect(nextMatch(matches, null, "previous")).toBe(2);
    expect(nextMatch(matches, { row: 5, col: 0 }, "previous")).toBe(0);
    expect(nextMatch(matches, { row: 1, col: 0 }, "previous")).toBe(2);
    expect(nextMatch(matches, { row: 5, col: 0 }, "next")).toBe(2);
    expect(nextMatch(matches, { row: 9, col: 0 }, "next")).toBe(0);
  });
});
