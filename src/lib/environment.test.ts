import { expect, it } from "vitest";
import { ENVIRONMENTS, environmentColor, environmentLetter } from "./environment";

it("gives each environment a color, that of the user first", () => {
  expect(new Set(ENVIRONMENTS.map((e) => environmentColor(e))).size).toBe(3);
  expect(environmentColor("QA Lab")).toBe(environmentColor("qa lab"));
  expect(environmentColor("QA Lab", { "qa lab": "#123456" })).toBe("#123456");
  expect(environmentColor("constructor")).toMatch(/^#[0-9a-f]{6}$/);
});

it("takes a whole letter", () => {
  expect(environmentLetter("été")).toBe("É");
  expect(environmentLetter("🧪 lab")).toBe("🧪");
});
