import { describe, expect, it } from "vitest";
import { remoteDesktopSize } from "./remoteSize";

describe("the size asked of a remote desktop", () => {
  it("is the size of the pane, even and within the limits", () => {
    expect(remoteDesktopSize(1365.6, 769)).toEqual({ width: 1364, height: 768 });
    expect(remoteDesktopSize(640, 480)).toEqual({ width: 640, height: 480 });
    expect(remoteDesktopSize(9000, 5000)).toEqual({ width: 4096, height: 2160 });
  });

  it("keeps the shape of a pane smaller than the minimum", () => {
    expect(remoteDesktopSize(173, 920)).toEqual({ width: 640, height: 3404 });
    expect(remoteDesktopSize(584, 942)).toEqual({ width: 640, height: 1034 });
    expect(remoteDesktopSize(1200, 300)).toEqual({ width: 1920, height: 480 });
  });

  it("stops at the limit in a very long pane", () => {
    expect(remoteDesktopSize(20, 2000)).toEqual({ width: 640, height: 4096 });
    expect(remoteDesktopSize(2000, 20)).toEqual({ width: 4096, height: 480 });
  });
});
