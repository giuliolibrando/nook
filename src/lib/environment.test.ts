import { expect, it } from "vitest";
import { ENVIRONMENTS, environmentColor, environmentLetter, environmentTag } from "./environment";

it("gives each environment a color, that of the user first", () => {
  expect(new Set(ENVIRONMENTS.map((e) => environmentColor(e))).size).toBe(3);
  expect(environmentColor("QA Lab")).toBe(environmentColor("qa lab"));
  const list = [{ name: "QA Lab", color: "#123456", short: "QA" }];
  expect(environmentColor("qa lab", list)).toBe("#123456");
  expect(environmentTag("qa lab", list)).toBe("QA");
  expect(environmentTag("staging", list)).toBe("STAGE");
  expect(environmentColor("constructor")).toMatch(/^#[0-9a-f]{6}$/);
});

it("takes a whole letter", () => {
  expect(environmentLetter("été")).toBe("É");
  expect(environmentLetter("🧪 lab")).toBe("🧪");
});
