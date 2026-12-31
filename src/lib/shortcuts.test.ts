import { describe, expect, it } from "vitest";
import { DEFAULT_KEYBINDINGS, accelProblem, formatAccel, matchAction, neverForTerminal, recordAccel } from "./shortcuts";
import type { KeybindingGroupDto } from "./types";

const press = (key: string, init: KeyboardEventInit = {}): KeyboardEvent =>
  new KeyboardEvent("keydown", { key, ...init });

function withOverride(action: string, accel: string): KeybindingGroupDto[] {
  return DEFAULT_KEYBINDINGS.map((g) => ({
    ...g,
    items: g.items.map((i) =>
      i.action === action ? { ...i, current_accel: accel, is_overridden: true } : i,
    ),
  }));
}

describe("shortcuts", () => {
  it("match exactly, with Ctrl or Cmd", () => {
    const action = (e: KeyboardEvent) => matchAction(DEFAULT_KEYBINDINGS, e, false);
    expect(action(press("n", { ctrlKey: true }))).toBe("win.new-connection");
    expect(action(press("n", { metaKey: true }))).toBe("win.new-connection");
    expect(action(press("Q", { ctrlKey: true, shiftKey: true }))).toBe("win.quick-connect");
    expect(action(press("q", { ctrlKey: true, altKey: true }))).toBe("win.quick-connect");
    expect(action(press(",", { ctrlKey: true }))).toBe("win.settings");
    expect(action(press("F9"))).toBe("win.toggle-sidebar");
    expect(action(press("n"))).toBeNull();
    expect(action(press("n", { ctrlKey: true, altKey: true }))).toBeNull();
    expect(action(press("Control", { ctrlKey: true }))).toBeNull();
  });

  it("replace the default, and win over the default of another action", () => {
    const moved = withOverride("win.new-connection", "<Control><Alt>k");
    expect(matchAction(moved, press("n", { ctrlKey: true }), false)).toBeNull();
    expect(matchAction(moved, press("k", { ctrlKey: true, altKey: true }), false)).toBe(
      "win.new-connection",
    );
    const taken = withOverride("win.split-horizontal", "<Control>n");
    expect(matchAction(taken, press("n", { ctrlKey: true }), false)).toBe("win.split-horizontal");
  });

  it("are recorded by the letter on the key when Option changes it on macOS", () => {
    const e = press("˚", { code: "KeyK", metaKey: true, altKey: true });
    expect(recordAccel(e, true)).toBe("<Control><Alt>k");
    expect(recordAccel(press("Shift", { shiftKey: true }), true)).toBeNull();
    expect(recordAccel(press("?", { ctrlKey: true, shiftKey: true }), false)).toBe(
      "<Control><Shift>question",
    );
    expect(recordAccel(press("F6"), false)).toBe("F6");
  });

  it("leave a few keys to the window also from a terminal", () => {
    const left = (e: KeyboardEvent, platform: string): boolean =>
      neverForTerminal(e, matchAction(DEFAULT_KEYBINDINGS, e, false), platform);
    expect(left(press("F4", { altKey: true }), "windows")).toBe(true);
    expect(left(press("F4", { altKey: true, ctrlKey: true }), "windows")).toBe(false);
    expect(left(press("F4", { altKey: true }), "linux")).toBe(false);
    expect(left(press("Tab", { ctrlKey: true }), "linux")).toBe(true);
    expect(left(press("Tab"), "linux")).toBe(false);
    expect(left(press("w", { ctrlKey: true }), "linux")).toBe(false);
  });

  it("know the Tab key also when it has no name", () => {
    const tab = press("Unidentified", { code: "Tab", ctrlKey: true, shiftKey: true });
    expect(matchAction(DEFAULT_KEYBINDINGS, tab, false)).toBe("win.prev-tab");
    expect(recordAccel(tab, false)).toBe("<Control><Shift>Tab");
  });

  it("ignore the characters typed with AltGr", () => {
    const at = press("@", { code: "KeyQ", ctrlKey: true, altKey: true, modifierAltGraph: true });
    expect(matchAction(DEFAULT_KEYBINDINGS, at, false)).toBeNull();
  });

  it("are refused when they are taken, reserved or would block typing", () => {
    const problem = (accel: string) =>
      accelProblem(DEFAULT_KEYBINDINGS, "win.import", accel, false);
    expect(problem("<Control>i")).toBeNull();
    expect(problem("F6")).toBeNull();
    expect(problem("<Control>n")).toContain("New Connection");
    expect(problem("<Control><Alt>t")).toContain("Local Shell");
    expect(problem("<Control>c")).toContain("reserved");
    expect(problem("k")).toContain("function key");
    expect(accelProblem(DEFAULT_KEYBINDINGS, "win.new-connection", "<Control>n", false)).toBeNull();
  });

  it("are shown as the platform writes them", () => {
    expect(formatAccel("<Control><Shift>q|<Control><Alt>q", true)).toBe("⇧⌘Q");
    expect(formatAccel("<Control><Shift>q", false)).toBe("Ctrl+Shift+Q");
    expect(formatAccel("<Control>Tab", true)).toBe("⌃Tab");
    expect(formatAccel("", false)).toBe("");
  });
});
