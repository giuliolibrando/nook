import { beforeEach, expect, it, vi } from "vitest";

const calls: { command: string; args: Record<string, unknown> }[] = [];
let begin: (value: unknown) => void = () => {};

vi.mock("@tauri-apps/api/core", () => ({
  Channel: class {
    constructor(public onmessage: (message: unknown) => void) {}
  },
  invoke: (command: string, args: Record<string, unknown>) => {
    calls.push({ command, args });
    if (command !== "start_desktop_session") return Promise.resolve();
    return new Promise((resolve) => (begin = resolve));
  },
}));

import { startDesktopSession } from "./api";

type DesktopStartInput = Parameters<typeof startDesktopSession>[0];

function picture(width: number, height: number, kind = 1): ArrayBuffer {
  const buffer = new ArrayBuffer(12);
  const view = new DataView(buffer);
  view.setUint8(0, kind);
  view.setUint16(6, width, true);
  view.setUint16(8, height, true);
  return buffer;
}

const reported = () =>
  calls.filter((call) => call.command === "desktop_frames_shown").map((call) => call.args);

beforeEach(() => (calls.length = 0));

it("tells the backend which pictures are painted, also those before the start is confirmed", async () => {
  const started = startDesktopSession({} as DesktopStartInput, () => {}, () => {});
  const frames = calls[0].args.onFrame as { onmessage: (buffer: ArrayBuffer) => void };
  frames.onmessage(picture(1920, 1080));
  expect(reported()).toEqual([]);
  begin({ session_id: "one" });
  await started;
  const full = 1920 * 1080 * 4;
  expect(reported()).toEqual([{ sessionId: "one", bytes: full }]);

  // Sound has no pixels, and small pictures are reported together.
  frames.onmessage(picture(1920, 1080, 3));
  frames.onmessage(picture(1024, 512));
  expect(reported()).toHaveLength(1);
  frames.onmessage(picture(1024, 512));
  expect(reported()[1]).toEqual({ sessionId: "one", bytes: 4 * 1024 * 1024 });
});

it("counts a picture that could not be painted, or the desktop would stop", async () => {
  const started = startDesktopSession({} as DesktopStartInput, () => {
    throw new Error("no canvas");
  }, () => {});
  begin({ session_id: "two" });
  await started;
  const frames = calls[0].args.onFrame as { onmessage: (buffer: ArrayBuffer) => void };
  expect(() => frames.onmessage(picture(1920, 1080))).toThrow("no canvas");
  expect(reported()).toHaveLength(1);
});
