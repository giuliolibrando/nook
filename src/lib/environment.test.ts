import { expect, it } from "vitest";
import { ENVIRONMENTS, environmentColor, environmentLetter, environmentTag, freeEnvironmentColor, suggestedShortName } from "./environment";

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

it("gives a new environment a color that no other has", () => {
  const list = [...ENVIRONMENTS].map((name) => ({ name: name as string, color: null as string | null }));
  for (let n = 0; n < 10; n += 1) list.push({ name: `own ${n}`, color: freeEnvironmentColor(list) });
  const colors = list.map((entry) => environmentColor(entry.name, list));
  expect(new Set(colors).size).toBe(13);
  // Then one of those that there are.
  expect(colors).toContain(freeEnvironmentColor(list));
  expect(freeEnvironmentColor([{ name: "x", color: "#2f6df6" }])).toBe("#7c3aed");
});

it("suggests a short name", () => {
  expect(["Testing", "QA Lab", "été-2", "production", "DR"].map(suggestedShortName)).toEqual(["TEST", "QA", "ÉTÉ", "PROD", "DR"]);
});
