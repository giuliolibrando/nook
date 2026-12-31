import type { Terminal } from "@xterm/xterm";

export function charWidth(code: number): 0 | 1 | 2;

/** Needs a terminal made with `allowProposedApi`. */
export function useCharWidths(term: Terminal): void;
