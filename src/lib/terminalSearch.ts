import type { IBufferCell, IBufferLine } from "@xterm/xterm";

/** The part of the buffer of xterm that a search reads. */
export interface SearchBuffer {
  length: number;
  getLine(row: number): Pick<IBufferLine, "isWrapped" | "length" | "translateToString" | "getCell"> | undefined;
}

/** Where a found text is, in cells, as `Terminal.select` wants it. */
export interface TerminalMatch {
  row: number;
  col: number;
  length: number;
}

/** The cell where each character of a row starts; wide characters take two cells. */
function charCells(line: NonNullable<ReturnType<SearchBuffer["getLine"]>>): number[] {
  const cells: number[] = [];
  let cell: IBufferCell | undefined;
  for (let col = 0; col < line.length; col += 1) {
    cell = line.getCell(col);
    if (!cell || cell.getWidth() === 0) continue;
    const chars = cell.getChars() || " ";
    for (let i = 0; i < chars.length; i += 1) cells.push(col);
  }
  return cells;
}

/** Finds a text in the whole buffer, also where a long line goes on in the next row. */
export function findInTerminal(
  buffer: SearchBuffer,
  query: string,
  caseSensitive: boolean,
): TerminalMatch[] {
  if (!query) return [];
  const wanted = caseSensitive ? query : query.toLowerCase();
  const matches: TerminalMatch[] = [];
  let row = 0;
  while (row < buffer.length) {
    const first = row;
    let text = "";
    const rows: NonNullable<ReturnType<SearchBuffer["getLine"]>>[] = [];
    do {
      const line = buffer.getLine(row);
      if (!line) break;
      rows.push(line);
      text += line.translateToString(false);
      row += 1;
    } while (buffer.getLine(row)?.isWrapped);
    if (rows.length === 0) {
      row += 1;
      continue;
    }

    // Lower case can be longer than the text, and then the positions would be wrong.
    const lower = text.toLowerCase();
    const haystack = caseSensitive || lower.length !== text.length ? text : lower;
    let at = haystack.indexOf(wanted);
    if (at < 0) continue;

    const width = rows[0].length;
    // Plain text has one character in each cell.
    const isPlain = text.length === rows.length * width && /^[\x20-\x7e]*$/.test(text);
    const cells = isPlain ? [] : rows.flatMap((line, i) => charCells(line).map((col) => ({ row: i, col })));
    const offset = (index: number): number => {
      if (isPlain) return index;
      const cell = cells[index];
      return cell ? cell.row * width + cell.col : rows.length * width;
    };
    while (at >= 0) {
      const start = offset(at);
      matches.push({
        row: first + Math.floor(start / width),
        col: start % width,
        length: offset(at + wanted.length) - start,
      });
      at = haystack.indexOf(wanted, at + wanted.length);
    }
  }
  return matches;
}

/** The match to show next to a position, going round at the ends; -1 when there is none. */
export function nextMatch(
  matches: TerminalMatch[],
  from: { row: number; col: number } | null,
  direction: "next" | "previous",
): number {
  if (matches.length === 0) return -1;
  if (!from) return matches.length - 1;
  const after = (m: TerminalMatch): boolean =>
    m.row > from.row || (m.row === from.row && m.col > from.col);
  const before = (m: TerminalMatch): boolean =>
    m.row < from.row || (m.row === from.row && m.col < from.col);
  if (direction === "next") {
    const index = matches.findIndex(after);
    return index < 0 ? 0 : index;
  }
  const count = matches.filter(before).length;
  return count === 0 ? matches.length - 1 : count - 1;
}
