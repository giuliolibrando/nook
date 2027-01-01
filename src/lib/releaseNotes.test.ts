import { expect, it } from "vitest";
import { notePieces, readNotes } from "./releaseNotes";

it("reads the headings, lists and paragraphs of release notes", () => {
  const blocks = readNotes(
    "## New in v1\r\n\r\nFirst line\r\ngoes on.\r\n\r\n### Fixed\r\n- **Import**: a file\r\n  goes on\r\n  - inside\r\n- two\r\n\r\n```sh\r\n- not a list\r\n```\r\n",
  );
  expect(blocks.map((b) => b.kind)).toEqual(["heading", "paragraph", "heading", "list", "code"]);
  expect(blocks[1]).toEqual({ kind: "paragraph", pieces: [{ kind: "text", text: "First line goes on." }] });
  const list = blocks[3];
  if (list.kind !== "list") throw new Error("a list");
  expect(list.items.map((i) => i.depth)).toEqual([0, 1, 0]);
  expect(list.items[0].pieces).toEqual([
    { kind: "bold", text: "Import" },
    { kind: "text", text: ": a file goes on" },
  ]);
  expect(blocks[4]).toEqual({ kind: "code", text: "- not a list" });
});

it("reads code, bold, italic and links in a line", () => {
  expect(notePieces("Run `xattr -cr **a**`, see [the *log*](https://a.b/c#d) or https://a.b/v1...v2.")).toEqual([
    { kind: "text", text: "Run " },
    { kind: "code", text: "xattr -cr **a**" },
    { kind: "text", text: ", see " },
    { kind: "link", text: "the log", url: "https://a.b/c#d" },
    { kind: "text", text: " or " },
    { kind: "link", text: "https://a.b/v1...v2", url: "https://a.b/v1...v2" },
    { kind: "text", text: "." },
  ]);
  expect(notePieces("**macOS (`arm`):** *now*").map((p) => [p.kind, p.text])).toEqual([
    ["bold", "macOS (arm):"],
    ["text", " "],
    ["italic", "now"],
  ]);
});

it("leaves what it does not know as it is written, and links only to web pages", () => {
  for (const text of ["2 * 3 * 4 and a*b*c", "[x](javascript:alert(1))", "[x](file:///etc/passwd)", "<img src=x onerror=alert(1)>", "**open"]) {
    expect(notePieces(text)).toEqual([{ kind: "text", text }]);
  }
});

it("does not take long on a strange text", () => {
  const started = performance.now();
  for (const piece of ["**", "*a ", "[", "`", "[a](https://", "**`"]) notePieces(piece.repeat(5000));
  expect(performance.now() - started).toBeLessThan(2000);
});
