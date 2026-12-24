import { Terminal } from "@xterm/xterm";
import { expect, it } from "vitest";
import { isTerminalReply, pasted, textOfPaste } from "./terminalInput";

it("marks a paste for the programs that ask for it", () => {
  expect(pasted("a\r\nb\nc", false)).toBe("a\rb\rc");
  expect(pasted("a\nb\x1b[201~c", true)).toBe("\x1b[200~a\rb\u241b[201~c\x1b[201~");
  expect(textOfPaste(pasted("a\nb", true))).toBe("a\rb");
  expect(textOfPaste("ls\r")).toBeNull();
});

it("tells what a terminal answers by itself from what is typed", async () => {
  const term = new Terminal();
  const sent: string[] = [];
  term.onData((data) => sent.push(data));
  const questions = "\x1b[c\x1b[>c\x1b[5n\x1b[6n\x1b[?6n\x1b[?2004$p\x1bP$qm\x1b\\";
  await new Promise<void>((done) => term.write(`hello${questions}`, done));
  expect(sent.length).toBeGreaterThanOrEqual(5);
  expect(sent.filter((data) => !isTerminalReply(data))).toEqual([]);

  const typed = ["a", "è", "ls\r", "\x03", "\x1b", "\x1b[A", "\x1bOP", "\x1b[3~", "\x1b[1;5C", "\x1b[Z", "\x1bb"];
  expect(typed.filter(isTerminalReply)).toEqual([]);
});
