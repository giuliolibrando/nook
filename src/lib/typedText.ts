/**
 * Puts together the characters that a terminal hands over in two halves, as it can with an emoji
 * typed with one key. The backend takes only whole ones: a half with nothing to go with is dropped.
 */
export function wholeCharacters(): (data: string) => string {
  let half = "";
  return (data) => {
    let text = half + data;
    half = "";
    if (/[\ud800-\udbff]$/.test(text)) {
      half = text.slice(-1);
      text = text.slice(0, -1);
    }
    return text.replace(/\p{Surrogate}/gu, "");
  };
}
