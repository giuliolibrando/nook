import { expect, it } from "vitest";
import { FA_BRAND_CATALOG, FA_SOLID_CATALOG } from "./iconCatalog";
import { resolveFaClass } from "./iconClass";

it("a row knows the icons that the picker offers", () => {
  for (const { name, faClass } of FA_BRAND_CATALOG) expect(resolveFaClass(name)).toBe(faClass);
  const brands = new Set(FA_BRAND_CATALOG.map((entry) => entry.name));
  for (const { name, faClass } of FA_SOLID_CATALOG) {
    if (!brands.has(name)) expect(resolveFaClass(name)).toBe(faClass);
  }
  expect(resolveFaClass("computer-symbolic")).toBeNull();
  expect(resolveFaClass("no such icon")).toBeNull();
  expect(resolveFaClass("fa-docker")).toBe("fa-brands fa-docker");
});
