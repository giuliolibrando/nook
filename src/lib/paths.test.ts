import { describe, expect, it } from "vitest";
import { joinLocalPath, joinRemotePath } from "./paths";

describe("paths", () => {
  it("joins a name to a folder of a server", () => {
    expect(joinRemotePath("/", "etc")).toBe("/etc");
    expect(joinRemotePath("/srv/", "a b")).toBe("/srv/a b");
  });

  it("joins a name to a folder of this computer", () => {
    expect(joinLocalPath("/home/ops", "x")).toBe("/home/ops/x");
    expect(joinLocalPath("C:\\", "x")).toBe("C:\\x");
    expect(joinLocalPath("C:\\Users\\Ops", "x")).toBe("C:\\Users\\Ops\\x");
    expect(joinLocalPath("\\\\nas\\share", "x")).toBe("\\\\nas\\share\\x");
  });
});
