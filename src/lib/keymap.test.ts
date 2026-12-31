import { describe, expect, it } from "vitest";
import {
  WheelNotches,
  domButtonToRdp,
  domButtonsToVncMask,
  domCodeToRdpScancode,
  domKeyToX11Keysym,
} from "./keymap";

function fakeKeyEvent(code: string, key: string): KeyboardEvent {
  return { code, key } as unknown as KeyboardEvent;
}

describe("keymap — RDP scancodes", () => {
  it("maps standard letters, digits, and control keys to AT Set 1 non-extended scancodes", () => {
    expect(domCodeToRdpScancode("Escape")).toEqual([0x01, false]);
    expect(domCodeToRdpScancode("Digit1")).toEqual([0x02, false]);
    expect(domCodeToRdpScancode("Digit0")).toEqual([0x0b, false]);
    expect(domCodeToRdpScancode("KeyA")).toEqual([0x1e, false]);
    expect(domCodeToRdpScancode("KeyZ")).toEqual([0x2c, false]);
    expect(domCodeToRdpScancode("Enter")).toEqual([0x1c, false]);
    expect(domCodeToRdpScancode("Space")).toEqual([0x39, false]);
    expect(domCodeToRdpScancode("ShiftLeft")).toEqual([0x2a, false]);
    expect(domCodeToRdpScancode("ControlLeft")).toEqual([0x1d, false]);
    expect(domCodeToRdpScancode("AltLeft")).toEqual([0x38, false]);
  });

  it("maps function keys F1..F12", () => {
    expect(domCodeToRdpScancode("F1")).toEqual([0x3b, false]);
    expect(domCodeToRdpScancode("F10")).toEqual([0x44, false]);
    expect(domCodeToRdpScancode("F11")).toEqual([0x57, false]);
    expect(domCodeToRdpScancode("F12")).toEqual([0x58, false]);
  });

  it("maps extended E0 keys (arrows, navigation, right modifiers, Meta/OS)", () => {
    expect(domCodeToRdpScancode("ArrowUp")).toEqual([0x48, true]);
    expect(domCodeToRdpScancode("ArrowDown")).toEqual([0x50, true]);
    expect(domCodeToRdpScancode("ArrowLeft")).toEqual([0x4b, true]);
    expect(domCodeToRdpScancode("ArrowRight")).toEqual([0x4d, true]);
    expect(domCodeToRdpScancode("Delete")).toEqual([0x53, true]);
    expect(domCodeToRdpScancode("Home")).toEqual([0x47, true]);
    expect(domCodeToRdpScancode("End")).toEqual([0x4f, true]);
    expect(domCodeToRdpScancode("ControlRight")).toEqual([0x1d, true]);
    expect(domCodeToRdpScancode("AltRight")).toEqual([0x38, true]);
    expect(domCodeToRdpScancode("MetaLeft")).toEqual([0x5b, true]);
    expect(domCodeToRdpScancode("OSRight")).toEqual([0x5c, true]);
    expect(domCodeToRdpScancode("NumpadEnter")).toEqual([0x1c, true]);
  });

  it("returns null for unmapped DOM codes", () => {
    expect(domCodeToRdpScancode("UnknownKey")).toBeNull();
    expect(domCodeToRdpScancode("")).toBeNull();
  });
});

describe("keymap — VNC X11 keysyms", () => {
  it("maps left and right modifier codes distinctly", () => {
    expect(domKeyToX11Keysym(fakeKeyEvent("ShiftLeft", "Shift"))).toBe(0xffe1);
    expect(domKeyToX11Keysym(fakeKeyEvent("ShiftRight", "Shift"))).toBe(0xffe2);
    expect(domKeyToX11Keysym(fakeKeyEvent("ControlLeft", "Control"))).toBe(0xffe3);
    expect(domKeyToX11Keysym(fakeKeyEvent("ControlRight", "Control"))).toBe(0xffe4);
    expect(domKeyToX11Keysym(fakeKeyEvent("MetaLeft", "Meta"))).toBe(0xffe7);
    expect(domKeyToX11Keysym(fakeKeyEvent("AltRight", "Alt"))).toBe(0xffea);
  });

  it("maps special navigation and function keys", () => {
    expect(domKeyToX11Keysym(fakeKeyEvent("Enter", "Enter"))).toBe(0xff0d);
    expect(domKeyToX11Keysym(fakeKeyEvent("Backspace", "Backspace"))).toBe(0xff08);
    expect(domKeyToX11Keysym(fakeKeyEvent("Escape", "Escape"))).toBe(0xff1b);
    expect(domKeyToX11Keysym(fakeKeyEvent("Delete", "Delete"))).toBe(0xffff);
    expect(domKeyToX11Keysym(fakeKeyEvent("ArrowLeft", "ArrowLeft"))).toBe(0xff51);
    expect(domKeyToX11Keysym(fakeKeyEvent("F1", "F1"))).toBe(0xffbe);
    expect(domKeyToX11Keysym(fakeKeyEvent("F12", "F12"))).toBe(0xffc9);
  });

  it("maps printable ASCII, Latin-1, and Unicode characters to X11 keysyms", () => {
    expect(domKeyToX11Keysym(fakeKeyEvent("KeyA", "a"))).toBe(0x61);
    expect(domKeyToX11Keysym(fakeKeyEvent("KeyA", "A"))).toBe(0x41);
    expect(domKeyToX11Keysym(fakeKeyEvent("Space", " "))).toBe(0x20);
    // Latin-1 accented character (e.g. 'é' U+00E9) passes directly
    expect(domKeyToX11Keysym(fakeKeyEvent("BracketLeft", "é"))).toBe(0x00e9);
    // Beyond Latin-1 (e.g. '€' U+20AC) uses 0x0100_0000 | codepoint
    expect(domKeyToX11Keysym(fakeKeyEvent("Digit5", "€"))).toBe(0x0100_20ac);
  });

  it("returns null for unmapped multi-character keys", () => {
    expect(domKeyToX11Keysym(fakeKeyEvent("Unidentified", "Dead"))).toBeNull();
  });
});

describe("keymap — mouse button mappings", () => {
  it("translates DOM MouseEvent.button to IronRDP button index", () => {
    expect(domButtonToRdp(0)).toBe(1); // Left
    expect(domButtonToRdp(2)).toBe(2); // Right
    expect(domButtonToRdp(1)).toBe(3); // Middle
    expect(domButtonToRdp(3)).toBe(4); // X1
    expect(domButtonToRdp(4)).toBe(5); // X2
    expect(domButtonToRdp(99)).toBe(1); // Fallback to Left
  });

  it("translates DOM MouseEvent.buttons bitmask to RFB/VNC bitmask", () => {
    expect(domButtonsToVncMask(0)).toBe(0);
    expect(domButtonsToVncMask(1)).toBe(1); // Left -> bit 0
    expect(domButtonsToVncMask(4)).toBe(2); // Middle -> bit 1
    expect(domButtonsToVncMask(2)).toBe(4); // Right -> bit 2
    expect(domButtonsToVncMask(1 | 2)).toBe(1 | 4); // Left + Right
    expect(domButtonsToVncMask(1 | 2 | 4)).toBe(7); // All three
  });
});

it("knows Tab also when it has no name, as with Shift on Linux", () => {
  const press = (code: string) => new KeyboardEvent("keydown", { key: "Unidentified", code, shiftKey: true });
  expect(domKeyToX11Keysym(press("Tab"))).toBe(0xff09);
  expect(domKeyToX11Keysym(press("KeyA"))).toBeNull();
});

describe("WheelNotches", () => {
  const scroll = (wheel: WheelNotches, timeStamp: number, deltaY: number, deltaX = 0) =>
    wheel.add({ deltaX, deltaY, deltaMode: 0, timeStamp });

  it("sends one notch for each click of a wheel, however few pixels it moves", () => {
    const wheel = new WheelNotches();
    expect([0, 100, 200].map((t) => scroll(wheel, t, 4).vertical)).toEqual([-120, -120, -120]);
    expect([210, 220].map((t) => scroll(wheel, t, -120).vertical)).toEqual([120, 120]);
  });

  it("adds up the small steps of a trackpad", () => {
    const wheel = new WheelNotches();
    const sent = Array.from({ length: 41 }, (_, i) => scroll(wheel, i * 10, 5, 1));
    expect(sent.filter((s) => s.vertical !== 0)).toHaveLength(5);
    expect(sent.every((s) => s.vertical <= 0 && s.horizontal === 0)).toBe(true);
  });
});
