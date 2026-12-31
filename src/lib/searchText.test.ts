import { expect, it } from "vitest";
import { searchable } from "./searchText";

it("ignores capitals and accents", () => {
  expect(searchable("Città Alta")).toBe("citta alta");
  expect(searchable("ÜBER Señal")).toBe("uber senal");
  // Marks that change the letter in other scripts stay.
  expect(searchable("ガ")).toBe("ガ");
});
