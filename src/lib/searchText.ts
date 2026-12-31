/** Text as a search compares it: without capitals and accents, so `citta` finds `Città`. */
export function searchable(text: string): string {
  return text.normalize("NFD").replace(/[\u0300-\u036f\u00ad]/g, "").normalize("NFC").toLowerCase();
}
