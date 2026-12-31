import { describe, expect, it } from "vitest";
import { installedFirst } from "./fonts";

/** The width of the first installed family, as the browser would measure it. */
const widthWith = (installed: Record<string, number>) => (family: string) => {
  const known: Record<string, number> = { "sans-serif": 10, monospace: 20, ...installed };
  return known[family.split(", ").find((name) => name in known) ?? "sans-serif"];
};

describe("fonts", () => {
  const sans = '-apple-system, "Inter", "Segoe UI",\n    sans-serif';
  const mono = '"SF Mono", Menlo, monospace';

  it("starts from the first family that is installed", () => {
    expect(installedFirst(sans, widthWith({ '"Inter"': 11 }))).toBe('"Inter", "Segoe UI", sans-serif');
    expect(installedFirst(mono, widthWith({ Menlo: 21 }))).toBe("Menlo, monospace");
  });

  it("keeps only the general family when no other is installed", () => {
    expect(installedFirst(sans, widthWith({}))).toBe("sans-serif");
    expect(installedFirst(mono, widthWith({}))).toBe("monospace");
  });

  it("leaves a list as it is when its first family is installed", () => {
    expect(installedFirst(mono, widthWith({ '"SF Mono"': 21 }))).toBe(mono);
  });
});
