// Control characters, and those that have no width or turn the text around.
const HIDDEN = /[\u0000-\u0008\u000b-\u001f\u007f-\u009f\u00ad\u061c\u180e\u200b-\u200f\u2028-\u202e\u2060-\u206f\ufeff]/g;

/**
 * A command as the user is asked about it: each line on its own, and what would not be seen as
 * its code. With `marksEnter`, each Enter that is pressed is shown.
 */
export function visibleText(text: string, marksEnter = false): string {
  return text
    .replace(/\r\n?/g, "\n")
    .replace(HIDDEN, (c) => `<U+${c.charCodeAt(0).toString(16).toUpperCase().padStart(4, "0")}>`)
    .replace(/\n/g, marksEnter ? "⏎\n" : "\n")
    .replace(/\n+$/, "");
}
