/**
 * Cross-platform browser input translators for embedded RDP (AT Set 1 scancodes)
 * and VNC (X11/RFB keysyms + pointer masks).
 */

/** W3C `KeyboardEvent.code` -> `[atSet1Scancode, isExtended]` for IronRDP. */
const DOM_CODE_TO_RDP_SCANCODE: Readonly<Record<string, readonly [number, boolean]>> = {
  Escape: [0x01, false],
  Digit1: [0x02, false],
  Digit2: [0x03, false],
  Digit3: [0x04, false],
  Digit4: [0x05, false],
  Digit5: [0x06, false],
  Digit6: [0x07, false],
  Digit7: [0x08, false],
  Digit8: [0x09, false],
  Digit9: [0x0a, false],
  Digit0: [0x0b, false],
  Minus: [0x0c, false],
  Equal: [0x0d, false],
  Backspace: [0x0e, false],
  Tab: [0x0f, false],

  KeyQ: [0x10, false],
  KeyW: [0x11, false],
  KeyE: [0x12, false],
  KeyR: [0x13, false],
  KeyT: [0x14, false],
  KeyY: [0x15, false],
  KeyU: [0x16, false],
  KeyI: [0x17, false],
  KeyO: [0x18, false],
  KeyP: [0x19, false],
  BracketLeft: [0x1a, false],
  BracketRight: [0x1b, false],
  Enter: [0x1c, false],
  ControlLeft: [0x1d, false],

  KeyA: [0x1e, false],
  KeyS: [0x1f, false],
  KeyD: [0x20, false],
  KeyF: [0x21, false],
  KeyG: [0x22, false],
  KeyH: [0x23, false],
  KeyJ: [0x24, false],
  KeyK: [0x25, false],
  KeyL: [0x26, false],
  Semicolon: [0x27, false],
  Quote: [0x28, false],
  Backquote: [0x29, false],
  ShiftLeft: [0x2a, false],
  Backslash: [0x2b, false],

  KeyZ: [0x2c, false],
  KeyX: [0x2d, false],
  KeyC: [0x2e, false],
  KeyV: [0x2f, false],
  KeyB: [0x30, false],
  KeyN: [0x31, false],
  KeyM: [0x32, false],
  Comma: [0x33, false],
  Period: [0x34, false],
  Slash: [0x35, false],
  ShiftRight: [0x36, false],
  NumpadMultiply: [0x37, false],
  AltLeft: [0x38, false],
  Space: [0x39, false],
  CapsLock: [0x3a, false],

  F1: [0x3b, false],
  F2: [0x3c, false],
  F3: [0x3d, false],
  F4: [0x3e, false],
  F5: [0x3f, false],
  F6: [0x40, false],
  F7: [0x41, false],
  F8: [0x42, false],
  F9: [0x43, false],
  F10: [0x44, false],
  NumLock: [0x45, false],
  ScrollLock: [0x46, false],

  Numpad7: [0x47, false],
  Numpad8: [0x48, false],
  Numpad9: [0x49, false],
  NumpadSubtract: [0x4a, false],
  Numpad4: [0x4b, false],
  Numpad5: [0x4c, false],
  Numpad6: [0x4d, false],
  NumpadAdd: [0x4e, false],
  Numpad1: [0x4f, false],
  Numpad2: [0x50, false],
  Numpad3: [0x51, false],
  Numpad0: [0x52, false],
  NumpadDecimal: [0x53, false],

  IntlBackslash: [0x56, false],
  F11: [0x57, false],
  F12: [0x58, false],

  // Extended keys (E0 prefix)
  NumpadEnter: [0x1c, true],
  ControlRight: [0x1d, true],
  NumpadDivide: [0x35, true],
  PrintScreen: [0x37, true],
  AltRight: [0x38, true],
  Home: [0x47, true],
  ArrowUp: [0x48, true],
  PageUp: [0x49, true],
  ArrowLeft: [0x4b, true],
  ArrowRight: [0x4d, true],
  End: [0x4f, true],
  ArrowDown: [0x50, true],
  PageDown: [0x51, true],
  Insert: [0x52, true],
  Delete: [0x53, true],
  MetaLeft: [0x5b, true],
  OSLeft: [0x5b, true],
  MetaRight: [0x5c, true],
  OSRight: [0x5c, true],
  ContextMenu: [0x5d, true],
};

/** Maps a W3C `KeyboardEvent.code` to an AT Set 1 RDP scancode tuple. */
export function domCodeToRdpScancode(code: string): readonly [number, boolean] | null {
  return DOM_CODE_TO_RDP_SCANCODE[code] ?? null;
}

const SPECIAL_KEY_TO_X11: Readonly<Record<string, number>> = {
  Backspace: 0xff08,
  Tab: 0xff09,
  Enter: 0xff0d,
  Pause: 0xff13,
  ScrollLock: 0xff14,
  Escape: 0xff1b,
  Delete: 0xffff,
  Home: 0xff50,
  ArrowLeft: 0xff51,
  ArrowUp: 0xff52,
  ArrowRight: 0xff53,
  ArrowDown: 0xff54,
  PageUp: 0xff55,
  PageDown: 0xff56,
  End: 0xff57,
  PrintScreen: 0xff61,
  Insert: 0xff63,
  ContextMenu: 0xff67,
  NumLock: 0xff7f,
  F1: 0xffbe,
  F2: 0xffbf,
  F3: 0xffc0,
  F4: 0xffc1,
  F5: 0xffc2,
  F6: 0xffc3,
  F7: 0xffc4,
  F8: 0xffc5,
  F9: 0xffc6,
  F10: 0xffc7,
  F11: 0xffc8,
  F12: 0xffc9,
  CapsLock: 0xffe5,
};

const MODIFIER_CODE_TO_X11: Readonly<Record<string, number>> = {
  ShiftLeft: 0xffe1,
  ShiftRight: 0xffe2,
  ControlLeft: 0xffe3,
  ControlRight: 0xffe4,
  MetaLeft: 0xffe7,
  OSLeft: 0xffe7,
  MetaRight: 0xffe8,
  OSRight: 0xffe8,
  AltLeft: 0xffe9,
  AltRight: 0xffea,
};

/** The name of the key pressed. With Shift, WebKit on Linux has none for Tab. */
export function keyName(e: KeyboardEvent): string {
  return e.key === "Unidentified" && e.code === "Tab" ? "Tab" : e.key;
}

/** Maps a DOM `KeyboardEvent` to an X11/RFB keysym for VNC. */
export function domKeyToX11Keysym(e: KeyboardEvent): number | null {
  const modSym = MODIFIER_CODE_TO_X11[e.code];
  if (modSym !== undefined) return modSym;

  const specialSym = SPECIAL_KEY_TO_X11[keyName(e)];
  if (specialSym !== undefined) return specialSym;

  if (e.key.length === 1) {
    const cp = e.key.codePointAt(0);
    if (cp === undefined) return null;
    if ((cp >= 0x20 && cp <= 0x7e) || (cp >= 0xa0 && cp <= 0xff)) {
      return cp;
    }
    return 0x0100_0000 | cp;
  }

  return null;
}

/**
 * Converts DOM `MouseEvent.button` (0=left, 1=middle, 2=right, 3=x1, 4=x2)
 * to RustConn's IronRDP button index (1=left, 2=right, 3=middle, 4=x1, 5=x2).
 */
export function domButtonToRdp(button: number): number {
  switch (button) {
    case 0:
      return 1;
    case 2:
      return 2;
    case 1:
      return 3;
    case 3:
      return 4;
    case 4:
      return 5;
    default:
      return 1;
  }
}

/**
 * Converts DOM `MouseEvent.buttons` bitmask (1=left, 2=right, 4=middle)
 * to RFB/VNC button bitmask (1=left, 2=middle, 4=right).
 */
export function domButtonsToVncMask(buttons: number): number {
  let mask = 0;
  if (buttons & 1) mask |= 1; // Left
  if (buttons & 4) mask |= 2; // Middle
  if (buttons & 2) mask |= 4; // Right
  return mask;
}

/** One notch of a mouse wheel, as RDP counts it. */
const WHEEL_NOTCH = 120;
/** How far a trackpad scrolls for one notch, in pixels. */
const PIXELS_PER_NOTCH = 50;
/** A trackpad reports more often than this while it scrolls; the clicks of a wheel are further apart. */
const WHEEL_GAP_MS = 50;

/**
 * Turns scrolling into notches of a wheel, at most one per event: a trackpad sends many small
 * events, and one notch for each would scroll much too fast.
 */
export class WheelNotches {
  private last = -Infinity;
  private sum = { x: 0, y: 0 };

  add(e: Pick<WheelEvent, "deltaX" | "deltaY" | "deltaMode" | "timeStamp">): { horizontal: number; vertical: number } {
    const starts = e.timeStamp - this.last > WHEEL_GAP_MS;
    this.last = e.timeStamp;
    if (starts) this.sum = { x: 0, y: 0 };
    const sideways = Math.abs(e.deltaX) > Math.abs(e.deltaY);
    // The first event always counts: a slow click of a wheel moves by few pixels.
    const x = this.notch("x", e.deltaX, e.deltaMode !== 0 || (starts && sideways));
    const y = this.notch("y", e.deltaY, e.deltaMode !== 0 || (starts && !sideways));
    // DOM deltaY > 0 is scroll down; RDP positive vertical is scroll up.
    return { horizontal: x * WHEEL_NOTCH, vertical: y === 0 ? 0 : -y * WHEEL_NOTCH };
  }

  private notch(axis: "x" | "y", delta: number, atOnce: boolean): number {
    if (delta === 0) return 0;
    if (this.sum[axis] * delta < 0) this.sum[axis] = 0;
    this.sum[axis] += delta;
    if (!atOnce && Math.abs(this.sum[axis]) < PIXELS_PER_NOTCH) return 0;
    this.sum[axis] = 0;
    return Math.sign(delta);
  }
}
