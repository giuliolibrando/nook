import { Terminal } from "@xterm/xterm";
import { expect, it } from "vitest";
import { charWidth, useCharWidths } from "./charWidths";

it("knows how wide characters are", () => {
  const widths = (text: string): number[] => [...text].map((c) => charWidth(c.codePointAt(0) ?? 0));
  expect(widths("aè€─\u{e0b0}█")).toEqual([1, 1, 1, 1, 1, 1]);
  expect(widths("日本한ｆ、")).toEqual([2, 2, 2, 2, 2]);
  expect(widths("😀🚀✅⚡🫠")).toEqual([2, 2, 2, 2, 2]);
  expect(widths("\u0301\u200d\ufe0f\u200b")).toEqual([0, 0, 0, 0]);
  expect(widths("❤⚠✓")).toEqual([1, 1, 1]);
});

it("puts the cursor after an emoji where the shell thinks it is", async () => {
  const term = new Terminal({ cols: 40, rows: 5, allowProposedApi: true });
  useCharWidths(term);
  const columnAfter = (text: string): Promise<number> =>
    new Promise((done) => term.write(`\r${text}`, () => done(term.buffer.active.cursorX)));
  expect(await columnAfter("a😀b")).toBe(4);
  expect(await columnAfter("日本")).toBe(4);
  expect(await columnAfter("e\u0301x")).toBe(2);
  expect(term.buffer.active.getLine(0)?.getCell(0)?.getChars()).toBe("e\u0301");
});
