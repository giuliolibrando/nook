import { expect, it } from "vitest";
import { isQuickHost, quickTarget } from "./quickTarget";

it("keeps the port apart from an IPv6 address", () => {
  expect(quickTarget("srv", 22, "root")).toBe("root@srv:22");
  expect(quickTarget("srv:2222", 22)).toBe("srv:2222");
  expect(quickTarget("srv", null)).toBe("srv");
  expect(quickTarget("2001:db8::1", 22, "root")).toBe("root@[2001:db8::1]:22");
  expect(quickTarget("2001:db8::1", null)).toBe("[2001:db8::1]");
  expect(quickTarget("[2001:db8::1]", 22)).toBe("[2001:db8::1]:22");
  expect(quickTarget("[2001:db8::1]:2222", 22)).toBe("[2001:db8::1]:2222");
});

it("finds a port that is not one", () => {
  for (const host of ["srv", "srv:22", "a@b@srv:65535", "2001:db8::1", "fe80::1%en0", "[::1]", "u@[::1]:22"]) {
    expect(isQuickHost(host), host).toBe(true);
  }
  for (const host of ["srv:99999", "srv:0", "srv:22x", "srv:", "[::1]:22x", "u@[::1]:", "a:b:c:x"]) {
    expect(isQuickHost(host), host).toBe(false);
  }
});
