import { expect, it } from "vitest";
import { applyTerminalHighlights } from "./highlight";

it("leaves the colours of an earlier rule alone", () => {
  const rule = (regex: RegExp, code: string) => ({ regex, prefix: `\x1b[${code}m`, suffix: "\x1b[39m" });
  const rules = [rule(/ERROR/g, "38;2;241;92;92"), rule(/\d+/g, "32")];
  expect(applyTerminalHighlights("ERROR 42", rules)).toBe(
    "\x1b[38;2;241;92;92mERROR\x1b[39m \x1b[32m42\x1b[39m",
  );
});
