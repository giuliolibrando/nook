import { expect, it } from "vitest";
import { sshFailure } from "./sshFailure";

it("tells why ssh could not open a session", () => {
  expect(sshFailure("Permission denied, please try again.\r\nada@web.lan: Permission denied (publickey,password).\r\n")).toEqual({
    kind: "login", user: "ada", host: "web.lan", takesPassword: true,
  });
  expect(sshFailure("ada@web.lan: Permission denied (publickey).\r\n")).toMatchObject({ takesPassword: false });
  expect(sshFailure("ssh: connect to host ::1 port 2201: Connection refused\r\n")).toEqual({ kind: "refused", host: "::1", port: "2201" });
  expect(sshFailure("ssh: connect to host web.lan port 22: Operation timed out\r\n")).toMatchObject({ kind: "unreachable" });
  expect(sshFailure("ssh: Could not resolve hostname nowhere: nodename nor servname provided\r\n")).toEqual({ kind: "name", host: "nowhere" });
  expect(sshFailure("kex_exchange_identification: read: Connection reset by peer\r\n")).toBeNull();
});
