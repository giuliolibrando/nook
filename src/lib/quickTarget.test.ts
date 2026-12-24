import { expect, it } from "vitest";
import { quickTarget } from "./quickTarget";

it("keeps the port apart from an IPv6 address", () => {
  expect(quickTarget("srv", 22, "root")).toBe("root@srv:22");
  expect(quickTarget("srv:2222", 22)).toBe("srv:2222");
  expect(quickTarget("srv", null)).toBe("srv");
  expect(quickTarget("2001:db8::1", 22, "root")).toBe("root@[2001:db8::1]:22");
  expect(quickTarget("2001:db8::1", null)).toBe("[2001:db8::1]");
  expect(quickTarget("[2001:db8::1]", 22)).toBe("[2001:db8::1]:22");
  expect(quickTarget("[2001:db8::1]:2222", 22)).toBe("[2001:db8::1]:2222");
});
