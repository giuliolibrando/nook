import { describe, expect, it } from "vitest";
import { bestMatches, searchable } from "./searchText";

it("ignores capitals and accents", () => {
  expect(searchable("Città Alta")).toBe("citta alta");
  expect(searchable("ÜBER Señal")).toBe("uber senal");
  // Marks that change the letter in other scripts stay.
  expect(searchable("ガ")).toBe("ガ");
});

describe("bestMatches", () => {
  const find = (query: string, limit = 9) =>
    bestMatches(["my-web", "awebb", "web", "web-1", "db (web)", "città x"], query, (name) => [name], limit);

  it("puts the closest names first and stops at the limit", () => {
    expect(find("web")).toEqual(["web", "web-1", "my-web", "db (web)", "awebb"]);
    expect(find("web", 2)).toEqual(["web", "web-1"]);
  });

  it("finds words in any order, without accents", () => {
    expect(find("x citta")).toEqual(["città x"]);
    expect(find("x web")).toEqual([]);
  });
});
