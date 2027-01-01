/** A piece of a line. A `link` leads to a web page. */
export interface NotePiece {
  kind: "text" | "bold" | "italic" | "code" | "link";
  text: string;
  url?: string;
}

export type NoteBlock =
  | { kind: "heading"; level: number; pieces: NotePiece[] }
  | { kind: "paragraph"; pieces: NotePiece[] }
  | { kind: "list"; items: { depth: number; mark: string; pieces: NotePiece[] }[] }
  | { kind: "code"; text: string };

const INLINE = new RegExp(
  [
    "`(?<code>[^`]+)`",
    "\\[(?<label>[^\\]]+)\\]\\((?<target>https?://[^\\s()]+)\\)",
    "\\*\\*(?<bold>(?:`[^`]*`|[^*`])+)\\*\\*",
    "(?<![\\w*])\\*(?<italic>[^*\\s](?:[^*]*[^*\\s])?)\\*(?![\\w*])",
    "(?<bare>https?://[^\\s()<>]*[^\\s()<>.,;:!?])",
  ].join("|"),
  "g",
);

/** The pieces of one line. What is not understood stays as it is written. */
export function notePieces(line: string): NotePiece[] {
  const pieces: NotePiece[] = [];
  let end = 0;
  for (const match of line.matchAll(INLINE)) {
    if (match.index > end) pieces.push({ kind: "text", text: line.slice(end, match.index) });
    end = match.index + match[0].length;
    const { code, label, target, bold, italic, bare } = match.groups ?? {};
    if (code) pieces.push({ kind: "code", text: code });
    else if (label) pieces.push({ kind: "link", text: label.replace(/[`*]/g, ""), url: target });
    else if (bold) pieces.push({ kind: "bold", text: bold.replaceAll("`", "") });
    else if (italic) pieces.push({ kind: "italic", text: italic });
    else pieces.push({ kind: "link", text: bare, url: bare });
  }
  if (end < line.length) pieces.push({ kind: "text", text: line.slice(end) });
  return pieces;
}

/**
 * Reads the Markdown that release notes use: headings, paragraphs, lists, code, bold, italic and
 * links. It gives text and never HTML, as the notes come from the network.
 */
export function readNotes(markdown: string): NoteBlock[] {
  const blocks: NoteBlock[] = [];
  /** The lines of the paragraph or of the entry that is being read. */
  let open: { lines: string[]; into: { pieces: NotePiece[] } } | null = null;
  let fence: string[] | null = null;

  const begin = (into: { pieces: NotePiece[] }, text: string): void => {
    open = { lines: [text], into };
    into.pieces = notePieces(text);
  };

  for (const line of markdown.split(/\r?\n/)) {
    if (/^\s*```/.test(line)) {
      if (fence) blocks.push({ kind: "code", text: fence.join("\n") });
      fence = fence ? null : [];
      open = null;
      continue;
    }
    if (fence) {
      fence.push(line);
      continue;
    }
    const heading = /^(#{1,6})\s+(.*?)\s*#*$/.exec(line);
    const entry = /^(\s*)([-*+]|\d+[.)])\s+(.*)$/.exec(line);
    const last = blocks.at(-1);
    if (!line.trim()) {
      open = null;
    } else if (heading) {
      open = null;
      blocks.push({ kind: "heading", level: heading[1].length, pieces: notePieces(heading[2]) });
    } else if (entry) {
      const [, indent, mark, text] = entry;
      const item = { depth: Math.min(Math.floor(indent.length / 2), 3), mark: /\d/.test(mark) ? mark : "•", pieces: [] };
      if (last?.kind === "list") last.items.push(item);
      else blocks.push({ kind: "list", items: [item] });
      begin(item, text);
    } else if (open) {
      const { lines, into }: { lines: string[]; into: { pieces: NotePiece[] } } = open;
      lines.push(line.trim());
      into.pieces = notePieces(lines.join(" "));
    } else {
      const paragraph = { kind: "paragraph" as const, pieces: [] };
      blocks.push(paragraph);
      begin(paragraph, line.trim());
    }
  }
  if (fence) blocks.push({ kind: "code", text: fence.join("\n") });
  return blocks;
}
