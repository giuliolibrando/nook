const PASTE_START = "\x1b[200~";
const PASTE_END = "\x1b[201~";

/**
 * Text as a terminal sends it when the user pastes it. `bracketed` is whether the program in it asked
 * to know what is pasted: a shell then waits for Enter instead of running each line.
 */
export function pasted(text: string, bracketed: boolean): string {
  const lines = text.replace(/\r?\n/g, "\r");
  // An escape in the text could end the paste early, and what follows would run.
  return bracketed ? PASTE_START + lines.replaceAll("\x1b", "\u241b") + PASTE_END : lines;
}

/** The text of a paste that a terminal has already marked as one, or `null`. */
export function textOfPaste(data: string): string | null {
  return data.startsWith(PASTE_START) && data.endsWith(PASTE_END)
    ? data.slice(PASTE_START.length, -PASTE_END.length)
    : null;
}

const REPLIES = [
  // Which terminal it is, its state and its modes.
  /^\x1b\[[?>=]?[\d;]*c$/,
  /^\x1b\[\??\d*n$/,
  /^\x1b\[\??[\d;]+\$y$/,
  /^\x1b\[[\d;]+t$/,
  // Where the cursor is. F3 with Shift, Alt or Ctrl looks the same as a place in the first line, and
  // is left out with it: a key that does nothing is better than text nobody typed.
  /^\x1b\[\??\d+;\d+(;\d+)?R$/,
  // Colors and settings.
  /^\x1b[\]P]/,
  // The focus and the mouse, which are those of one terminal.
  /^\x1b\[[IO]$/,
  /^\x1b\[<[\d;]+[Mm]$/,
  /^\x1b\[M/,
];

/** Whether a terminal sends `data` by itself, as an answer to its program, and not for a key. */
export function isTerminalReply(data: string): boolean {
  return REPLIES.some((reply) => reply.test(data));
}
