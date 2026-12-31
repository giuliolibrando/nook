import { expect, it } from "vitest";
import { typedAddress } from "./typedAddress";

it("takes apart what says more than a host", () => {
  expect(typedAddress(" root@web.lan:2222 ")).toEqual({ host: "web.lan", port: 2222, user: "root" });
  expect(typedAddress("web:2222")).toEqual({ host: "web", port: 2222 });
  expect(typedAddress("ada@corp.lan@web")).toEqual({ host: "web", user: "ada@corp.lan" });
  expect(typedAddress("rdp://10.0.0.5/")).toEqual({ host: "10.0.0.5", protocol: "rdp" });
  expect(typedAddress("[fe80::1]:22")).toEqual({ host: "fe80::1", port: 22 });
  expect(typedAddress("root@fe80::1")).toEqual({ host: "fe80::1", user: "root" });
  const wanted = { host: "web", port: 2222, user: "root", protocol: "ssh" };
  expect(typedAddress("ssh -p 2222 root@web")).toEqual(wanted);
  expect(typedAddress("ssh -p2222 -l root web")).toEqual(wanted);
});

it("leaves alone a host, and what it does not know", () => {
  for (const text of [
    "",
    "web.lan",
    "fe80::1",
    "10.0.0.5",
    "web:99999",
    "web:port",
    "https://web/x",
    "ssh://root:secret@web",
    "ssh -J bastion web",
    "ssh web uptime",
    "ssh",
    "@web:",
  ]) {
    expect(typedAddress(text), text).toBeNull();
  }
});
