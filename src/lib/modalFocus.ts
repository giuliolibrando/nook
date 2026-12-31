import { tick } from "svelte";
import { keyName } from "./keymap";

interface OpenModal {
  node: HTMLElement;
  /** It covers its own pane only: the rest of the window can still be used. */
  local: boolean;
}

/** The dialogs on screen, in the order in which they opened. */
let open: OpenModal[] = [];

const FOCUSABLE =
  "a[href], button, input:not([type='hidden']), select, textarea, [tabindex], [contenteditable='true']";

/** Older web views and jsdom cannot tell. */
function isShown(el: HTMLElement): boolean {
  return !el.closest("[inert]") && (el.checkVisibility?.({ visibilityProperty: true }) ?? true);
}

function layer(modal: OpenModal): number {
  return Number.parseInt(getComputedStyle(modal.node).zIndex, 10) || 0;
}

/** The dialog in front of the others: the highest, and of those the last that opened. */
function topmost(): OpenModal | null {
  let top: OpenModal | null = null;
  for (const modal of open) {
    if (isShown(modal.node) && (!top || layer(modal) >= layer(top))) top = modal;
  }
  return top;
}

function focusableIn(node: HTMLElement): HTMLElement[] {
  return Array.from(node.querySelectorAll<HTMLElement>(FOCUSABLE)).filter((el) => {
    if (el.tabIndex < 0 || el.matches(":disabled") || !isShown(el)) return false;
    // Tab stops once in a group of radio buttons; the arrows move inside it.
    if (!(el instanceof HTMLInputElement) || el.type !== "radio" || el.checked || !el.name) return true;
    return !node.querySelector(`input[type="radio"][name="${CSS.escape(el.name)}"]:checked`);
  });
}

/** Moves the focus by itself, because WebKit on macOS skips the buttons and then leaves the page. */
function handleTab(e: KeyboardEvent): void {
  if (keyName(e) !== "Tab" || e.ctrlKey || e.altKey || e.metaKey || e.isComposing) return;
  const top = topmost();
  if (!top) return;
  const from = document.activeElement;
  const inside = from !== null && top.node.contains(from);
  if (!inside && top.local) return;
  e.preventDefault();
  const items = focusableIn(top.node);
  if (e.shiftKey) items.reverse();
  const wanted = e.shiftKey ? Node.DOCUMENT_POSITION_PRECEDING : Node.DOCUMENT_POSITION_FOLLOWING;
  const next =
    (inside && items.find((el) => (from.compareDocumentPosition(el) & wanted) !== 0 && !el.contains(from))) ||
    items[0];
  next?.focus();
  if (next instanceof HTMLInputElement) next.select();
}

const DIALOG = "[role$='dialog']";
let headings = 0;

/** Tells screen readers that a dialog opened and what it is called, unless it does so by itself. */
function announce(node: HTMLElement, local: boolean): void {
  if (node.matches(DIALOG) || node.querySelector(DIALOG)) return;
  node.setAttribute("role", "dialog");
  if (!local) node.setAttribute("aria-modal", "true");
  const heading = node.querySelector("h1, h2, h3");
  if (!heading) return;
  heading.id ||= `dialog-title-${(headings += 1)}`;
  node.setAttribute("aria-labelledby", heading.id);
}

function holdFocus(node: HTMLElement, local: boolean): () => void {
  announce(node, local);
  const before = document.activeElement;
  const modal: OpenModal = { node, local };
  if (open.length === 0) window.addEventListener("keydown", handleTab, true);
  open.push(modal);

  // After the field that the dialog itself wants to focus, which waits for one frame.
  let frame = requestAnimationFrame(() => {
    frame = requestAnimationFrame(() => {
      if (topmost() !== modal || node.contains(document.activeElement)) return;
      const target = node.matches(DIALOG) ? node : (node.querySelector<HTMLElement>(DIALOG) ?? node);
      if (!target.hasAttribute("tabindex")) target.tabIndex = -1;
      target.style.outline = "none";
      target.focus({ preventScroll: true });
    });
  });

  return () => {
    cancelAnimationFrame(frame);
    open = open.filter((m) => m !== modal);
    if (open.length === 0) window.removeEventListener("keydown", handleTab, true);
    // The page behind is inert until the dialog is gone.
    void tick().then(() => {
      const now = document.activeElement;
      if (now && now !== document.body) return;
      if (!(before instanceof HTMLElement) || !before.isConnected) return;
      const top = topmost();
      if (!top || top.node.contains(before)) before.focus({ preventScroll: true });
    });
  };
}

/**
 * Puts the cursor in the first field of a dialog that opens. On a slow computer that is a moment
 * later, and by then it stays in the field where the user is already typing.
 */
export function focusFirstField(field: () => HTMLElement | null | undefined): void {
  const before = document.activeElement;
  requestAnimationFrame(() => {
    const now = document.activeElement;
    const typing = now !== before && now?.matches("input, textarea, select");
    if (!typing) field()?.focus();
  });
}

/**
 * Keeps the keyboard in a dialog while it is open, and gives the focus back when it closes.
 * The dialog itself takes the focus, unless one of its fields does: a key typed for something
 * else must not press one of its buttons.
 */
export const modalFocus = (node: HTMLElement): (() => void) => holdFocus(node, false);

/** The same for a dialog that covers one pane, next to others that can still be used. */
export const paneModalFocus = (node: HTMLElement): (() => void) => holdFocus(node, true);
